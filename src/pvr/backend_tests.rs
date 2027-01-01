// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Unit tests of the PowerVR backend's recording logic (frames, arenas,
//! per-frame tables, draw splitting, the kick descriptor, the C-ABI
//! validation), driven through its C entry points.
//!
//! # The generators are fakes
//!
//! The backend calls the driver's C command generators (ffi.rs). They live in
//! the driver repository, which a `cargo test` of this crate does not have
//! (the crate has no build.rs; the C parts are linked by CMake / baremetal.mk
//! / the host harness). This module therefore defines those symbols itself:
//! small recording fakes that emit words of the documented lengths (so the
//! backend's room checks see realistic sizes) and remember their inputs (the
//! PPP state, the vertex streams, the index lists). The tests check what the
//! backend decides and hands over, not the encodings; the real generators'
//! output is covered bit for bit by the host harness (tools/hostharness),
//! which links them. A build.rs compiling the driver sources only for tests
//! would make `cargo test` depend on a checkout outside this repository.
//!
//! # The platform is a small OSAL of its own
//!
//! testutil's mock OSAL has no submit/wait/query (its mock backend never
//! kicks). [`Rig`] installs a table with those, while holding a
//! [`TestGl`](crate::testutil::TestGl) guard: that serialises the tests with
//! every other test that touches the process-global OSAL pointer, and routes
//! log lines to its recorder. The rig puts testutil's table back before the
//! guard is dropped.

use super::*;
use crate::osal::OsalOps;
use crate::shaderc::ShcUniform;
use crate::testutil::TestGl;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::vec::Vec;
use std::{boxed::Box, format, string::String, vec};

/* ---- fake command generators ------------------------------------------------ */

#[derive(Default)]
struct GenLog {
    ppp: Vec<PvrPppState>,
    /// Each PPP block's pass type, in the same order as `ppp`.
    passtypes: Vec<u32>,
    /// Each PPP block's kick-USC and coefficient program offsets, in the
    /// same order.
    frag_pds: Vec<(u32, u32)>,
    streams: Vec<Vec<PvrPdsVertexStream>>,
    /// Each vertex program's instance id register and base instance, in the
    /// same order as `streams`.
    vbases: Vec<(u32, u32)>,
    /// topology, index address, count, instances
    index_lists: Vec<(u32, u64, u32, u32)>,
    /// Bytes per index of each index list, in `index_lists`' order.
    index_sizes: Vec<u32>,
    /// Each index list's vertex streams: the index in `streams` of the
    /// vertex program built last before it (a draw that failed after
    /// building its program, and was retried, left one more there).
    list_streams: Vec<usize>,
    /// Each VDM state block's vertex-fetch program (data, code) offsets:
    /// what a draw points at.
    vtx_pds: Vec<(u32, u32)>,
    /// Per common-store DMA program: (source address, dwords, dest_offset).
    dma_kicks: Vec<Vec<(u64, u32, u32)>>,
    /// Per common-store DMA program, per kick: the dwords at its source
    /// address when the program was built (the arena they sit in is reused
    /// by a later frame set, so a read at the end of a run sees the last
    /// writer's).
    dma_words: Vec<Vec<Vec<u32>>>,
    /// uses_pntc of each coefficient program built.
    coeff_pntc: Vec<i32>,
    /// uses_z of each coefficient program built.
    coeff_z: Vec<i32>,
    /// Per end-of-tile program: the emit words it was given (two per
    /// colour-attachment state, `num_rt` pairs).
    eot_emits: Vec<Vec<u32>>,
    /// The DOUTU each end-of-tile program was given.
    eot_doutus: Vec<u64>,
    /// The VDM state emitter refuses (as the real one does for a size that
    /// does not fit its field) while this is set.
    refuse_vdm_state: bool,
    /// The PPP block builder refuses the same way while this is set.
    refuse_ppp_block: bool,
    /// The index-list emitters refuse (a misaligned index address) while
    /// this is set.
    refuse_index_list: bool,
    /// The terminate-block builder refuses (a target past 16384 px) while
    /// this is set.
    refuse_terminate: bool,
    /// The ISP scissor word builder refuses (a coordinate past 16 bits)
    /// while this is set.
    refuse_scissor: bool,
    /// The fake vertex-fetch generator names each stream's address word
    /// (`PvrPdsRenderVertexInfo::stream_addr_dw`) while this is set, so the
    /// back end keeps its programs by layout; without it a draw generates
    /// its own, and `streams` holds each draw's streams.
    patchable_vertex: bool,
    /// The same for the fake common-store DMA generator
    /// (`PvrPdsRenderDmaInfo::addr_dw`); without it `dma_kicks` holds each
    /// draw's kicks.
    patchable_dma: bool,
    /// The same for the three state blocks that carry a PDS data offset
    /// (`PvrOffsetWord`): the back end keeps the last draw's words, and the
    /// fakes' words then cover every input ([`digest`]). Without it each
    /// draw builds its own, and `ppp` holds each draw's state.
    patchable_state: bool,
    /// State blocks built: PPP, terminate, PDS state, VDM state.
    state_builds: [u32; 4],
    /// Each PDS state block's vertex common-store DMA program (data, code)
    /// offsets, and each PPP block's fragment one.
    vs_dma_pds: Vec<(u32, u32)>,
    fs_dma_pds: Vec<(u32, u32)>,
}

static GEN: Mutex<Option<GenLog>> = Mutex::new(None);

fn with_gen<R>(f: impl FnOnce(&mut GenLog) -> R) -> R {
    let mut g = GEN.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(GenLog::default))
}

/// The one word a fake packs a block's inputs into while
/// `GenLog::patchable_state` is set (FNV-1a over `words`), and the place of
/// its data offset word named to the back end.
fn digest(words: &[u32], data_word: Option<NonNull<PvrOffsetWord>>, dw: u32) -> u32 {
    if let Some(mut p) = data_word {
        // SAFETY: the backend's own record, alive for the call.
        *unsafe { p.as_mut() } = PvrOffsetWord { dw, mask: !15 };
    }
    words.iter().fold(0x811c_9dc5, |h, w| (h ^ w).wrapping_mul(0x0100_0193))
}

const PPP_WORDS: u32 = 12;
const W_PPP_STATE: u32 = 0xA000_0000;
const W_PDS_STATE: u32 = 0xB000_0000;
const W_VDM_STATE: u32 = 0xB100_0000;
const W_INDEX: u32 = 0xC000_0000;
const W_TERM: u32 = 0xE000_0000;

#[no_mangle]
unsafe extern "C" fn pvr_ppp_build_block(
    input: *const PvrPppFragInputs,
    st: *const PvrPppState,
    out: *mut u32,
    out_count: *mut u32,
    why: *mut PvrVdmFieldRefusal,
) -> i32 {
    if with_gen(|g| g.refuse_ppp_block) {
        // SAFETY: the backend passes its own refusal record and count.
        unsafe {
            *out_count = 0;
            *why = PvrVdmFieldRefusal {
                field: c"TA_STATE_PDS_SIZEINFO2.usc_sharedsize".as_ptr(),
                value: 512,
                max: 511,
                unit_bytes: 64,
            };
        }
        return PVR_VDM_FIELD_REFUSED;
    }
    let (fi, st) = unsafe { (*input, *st) };
    let mut w = [
        0x5050_5000,
        st.objtype,
        st.depth_cmp,
        st.dbias_enable as u32,
        st.dbias_index,
        st.scissor_enable as u32,
        st.scissor_index,
        st.color_write_disable as u32,
        fi.passtype as u32,
        fi.shared_reg_count,
        fi.pixel_program_code_offset,
        0,
    ];
    if with_gen(|g| {
        g.state_builds[0] += 1;
        g.patchable_state
    }) {
        // SAFETY: PvrPppState is 4-byte integers without padding.
        let words = unsafe { &*(&st as *const PvrPppState).cast::<[u32; PPP_STATE_DWORDS]>() };
        let frag = [
            fi.pixel_program_code_offset,
            fi.texture_program_code_offset,
            fi.texture_program_data_size_bytes,
            fi.texture_program_temps,
            fi.shared_reg_count,
            fi.isp_userpass,
            fi.passtype as u32,
            fi.varying_program_code_offset,
        ];
        w[0] = digest(&[words, &frag[..]].concat(), fi.data_word, 11);
        w[11] = fi.texture_program_data_offset;
    }
    unsafe {
        core::ptr::copy_nonoverlapping(w.as_ptr(), out, w.len());
        *out_count = PPP_WORDS;
    }
    with_gen(|g| {
        g.fs_dma_pds.push((fi.texture_program_data_offset, fi.texture_program_code_offset));
        g.ppp.push(st);
        g.passtypes.push(fi.passtype as u32);
        g.frag_pds.push((fi.pixel_program_code_offset, fi.varying_program_code_offset));
    });
    PPP_WORDS as i32
}

#[no_mangle]
unsafe extern "C" fn pvr_ppp_build_terminate_block(
    width: u32,
    height: u32,
    out: *mut u32,
    why: *mut PvrVdmFieldRefusal,
) -> i32 {
    if with_gen(|g| g.refuse_terminate) {
        // SAFETY: the backend passes its own refusal record.
        unsafe {
            *why = PvrVdmFieldRefusal {
                field: c"TA_STATE_TERMINATE0.clip_right".as_ptr(),
                value: 512,
                max: 511,
                unit_bytes: 0,
            };
        }
        return PVR_VDM_FIELD_REFUSED;
    }
    with_gen(|g| g.state_builds[1] += 1);
    unsafe { core::ptr::copy_nonoverlapping([0x7E7E_0000, width, height].as_ptr(), out, 3) };
    3
}

#[no_mangle]
unsafe extern "C" fn pvr_isp_build_scissor_word(
    xmin: u32,
    xmax: u32,
    ymin: u32,
    ymax: u32,
    out: *mut u32,
    why: *mut PvrVdmFieldRefusal,
) -> i32 {
    if with_gen(|g| g.refuse_scissor) {
        // SAFETY: the backend passes its own refusal record.
        unsafe {
            *why = PvrVdmFieldRefusal {
                field: c"IPF_SCISSOR_WORD_0.scw0_xmax".as_ptr(),
                value: 0x1_0000,
                max: 0xffff,
                unit_bytes: 0,
            };
        }
        return PVR_VDM_FIELD_REFUSED;
    }
    // Same packing as the real builder (csbgen rogue/ipf.xml:150-166).
    unsafe { core::ptr::copy_nonoverlapping([(xmin << 16) | xmax, (ymin << 16) | ymax].as_ptr(), out, 2) };
    2
}

#[no_mangle]
unsafe extern "C" fn pvr_vdm_emit_ppp_state(
    dw: *mut u32,
    ppp_dev_addr: u64,
    word_count: u32,
    _why: *mut PvrVdmFieldRefusal,
) -> i32 {
    unsafe { core::ptr::copy_nonoverlapping([W_PPP_STATE | word_count, ppp_dev_addr as u32].as_ptr(), dw, 2) };
    2
}

#[no_mangle]
unsafe extern "C" fn pvr_vdm_emit_pds_state(
    dw: *mut u32,
    ps: *const PvrVdmPdsState,
    _why: *mut PvrVdmFieldRefusal,
) -> i32 {
    let ps = unsafe { *ps };
    with_gen(|g| {
        g.state_builds[2] += 1;
        g.vs_dma_pds.push((ps.pds_data_offset, ps.pds_code_offset));
    });
    let mut w = [W_PDS_STATE, ps.pds_data_offset, ps.pds_code_offset];
    if with_gen(|g| g.patchable_state) {
        w[2] = digest(
            &[ps.pds_code_offset, ps.pds_data_size_bytes, ps.pds_temps, ps.usc_common_size_bytes],
            ps.data_word,
            1,
        );
    }
    unsafe { core::ptr::copy_nonoverlapping(w.as_ptr(), dw, 3) };
    3
}

#[no_mangle]
unsafe extern "C" fn pvr_vdm_emit_vdm_state(
    dw: *mut u32,
    vs: *const PvrVdmVsState,
    why: *mut PvrVdmFieldRefusal,
) -> i32 {
    if with_gen(|g| g.refuse_vdm_state) {
        // SAFETY: the backend passes its own refusal record.
        unsafe {
            *why = PvrVdmFieldRefusal {
                field: c"VDM_STATE5.vs_pds_data_size".as_ptr(),
                value: 64,
                max: 63,
                unit_bytes: 16,
            };
        }
        return PVR_VDM_FIELD_REFUSED;
    }
    let v = unsafe { *vs };
    with_gen(|g| {
        g.state_builds[3] += 1;
        g.vtx_pds.push((v.vs_pds_data_offset, v.vs_pds_code_offset));
    });
    let mut w =
        [W_VDM_STATE, v.vs_pds_data_offset, v.vs_pds_code_offset, v.vs_output_size_bytes, v.vs_input_size_bytes];
    if with_gen(|g| g.patchable_state) {
        w[2] = digest(
            &[
                v.vs_pds_code_offset,
                v.vs_pds_data_size_bytes,
                v.vs_pds_temps,
                v.vs_output_size_bytes,
                v.vs_input_size_bytes,
                v.flatshade_control,
            ],
            v.data_word,
            1,
        );
    }
    unsafe { core::ptr::copy_nonoverlapping(w.as_ptr(), dw, 5) };
    5
}

#[no_mangle]
unsafe extern "C" fn pvr_vdm_emit_index_list(
    dw: *mut u32,
    topology: u32,
    addr: u64,
    count: u32,
    why: *mut PvrVdmFieldRefusal,
) -> i32 {
    unsafe { pvr_vdm_emit_index_list_instanced(dw, topology, addr, count, 0, 2, why) }
}

#[no_mangle]
unsafe extern "C" fn pvr_vdm_emit_index_list_instanced(
    dw: *mut u32,
    topology: u32,
    addr: u64,
    count: u32,
    instance_count: u32,
    index_size: u32,
    why: *mut PvrVdmFieldRefusal,
) -> i32 {
    /* as the real emitter: the index address is a whole number of indices
     * (a piece of a sequential draw from an odd byte was refused so on the
     * host's csbgen while this fake took it) */
    let low = addr & (u64::from(index_size.max(1)) - 1);
    if with_gen(|g| g.refuse_index_list) || low != 0 {
        // SAFETY: the backend passes its own refusal record.
        unsafe {
            *why = PvrVdmFieldRefusal {
                field: c"VDMCTRL_INDEX_LIST1.index_base_addrlsb (address bits below the index size)".as_ptr(),
                value: if low != 0 { low } else { 2 },
                max: 0,
                unit_bytes: 0,
            };
        }
        return PVR_VDM_FIELD_REFUSED;
    }
    with_gen(|g| {
        g.index_lists.push((topology, addr, count, instance_count));
        g.index_sizes.push(index_size);
        g.list_streams.push(g.streams.len().wrapping_sub(1));
    });
    let mut w = vec![W_INDEX | topology];
    if addr != 0 {
        w.push(addr as u32);
    }
    w.push(count);
    if instance_count > 1 {
        w.push(instance_count - 1);
    }
    unsafe { core::ptr::copy_nonoverlapping(w.as_ptr(), dw, w.len()) };
    w.len() as i32
}

#[no_mangle]
unsafe extern "C" fn pvr_vdm_emit_terminate(dw: *mut u32) -> u32 {
    unsafe { *dw = W_TERM };
    1
}

#[no_mangle]
unsafe extern "C" fn pvr_pds_render_kick_usc_program(
    fs_usc_exec_offset: u64,
    fs_temps: u32,
    sample_rate: u32,
    data_out: *mut u32,
    code_out: *mut u32,
    info: *mut PvrPdsRenderKickUscInfo,
) -> i32 {
    with_platform(|p| p.kick_usc_rates.push((fs_usc_exec_offset, sample_rate)));
    with_platform(|p| p.kick_usc_temps.push((fs_usc_exec_offset, fs_temps)));
    /* the generator's own refusal (driver/src/pvr_pds_render_gen.c) */
    if fs_temps > PVR_PDS_DOUTU_MAX_TEMPS {
        return -1;
    }
    unsafe {
        for i in 0..8 {
            *data_out.add(i) = 0x4B00_0000 | i as u32;
        }
        *data_out = fs_usc_exec_offset as u32;
        *data_out.add(1) |= sample_rate << 8;
        *code_out = fs_temps;
        *info = PvrPdsRenderKickUscInfo { data_size_dw: 8, code_size_dw: 1, doutu_offset: 0 };
    }
    0
}

#[no_mangle]
unsafe extern "C" fn pvr_pds_render_color_upload_program(
    color_buf_addr: u64,
    dma_dword_count: u32,
    _dest_offset: u32,
    _has_slc_mcu_cache_controls: i32,
    data_out: *mut u32,
    code_out: *mut u32,
    info: *mut PvrPdsRenderColorUploadInfo,
) -> i32 {
    unsafe {
        core::ptr::copy_nonoverlapping([color_buf_addr as u32, dma_dword_count, 0].as_ptr(), data_out, 3);
        core::ptr::copy_nonoverlapping([0x0C0C_0000, 0].as_ptr(), code_out, 2);
        *info = PvrPdsRenderColorUploadInfo { data_size_dw: 3, code_size_dw: 2, temps_used: 1 };
    }
    0
}

#[no_mangle]
unsafe extern "C" fn pvr_pds_render_vertex_program_ids_base(
    _vs_usc_exec_offset: u64,
    vs_temps: u32,
    streams: *const PvrPdsVertexStream,
    num_streams: u32,
    _has_slc_mcu_cache_controls: i32,
    _vertex_id_reg: u32,
    instance_id_reg: u32,
    instance_id_base: u32,
    data_out: *mut u32,
    code_out: *mut u32,
    info: *mut PvrPdsRenderVertexInfo,
) -> i32 {
    /* the generator's own refusals (driver/src/pvr_pds_render_gen.c) */
    if vs_temps > PVR_PDS_DOUTU_MAX_TEMPS || num_streams > PVR_PDS_VERTEX_MAX_STREAMS {
        return -1;
    }
    let st = unsafe { core::slice::from_raw_parts(streams, num_streams as usize) }.to_vec();
    let n = num_streams as usize;
    unsafe {
        for (i, s) in st.iter().enumerate() {
            let w = [s.address as u32, (s.address >> 32) as u32, s.stride, s.dma_size, s.dst_reg, s.per_instance, 0, 0];
            core::ptr::copy_nonoverlapping(w.as_ptr(), data_out.add(8 * i), 8);
        }
        /* a test of kept programs tells the layouts' code apart by the
         * first stream's stride (the others' words stay as recorded) */
        let patchable = with_gen(|g| g.patchable_vertex);
        let stride0 = if patchable { st.first().map_or(0, |s| s.stride) } else { 0 };
        for i in 0..n + 2 {
            *code_out.add(i) = 0x7C00_0000 | stride0 << 8 | i as u32;
        }
        *info = PvrPdsRenderVertexInfo {
            data_size_dw: 8 * n as u32,
            code_size_dw: n as u32 + 2,
            temps_used: 1,
            ..Default::default()
        };
        /* each stream's address is its first two words: patchable, when a
         * test asks (the others count one program a draw) */
        if patchable {
            (*info).stream_addr_count = n as u32;
            for i in 0..n {
                (*info).stream_addr_dw[i] = 8 * i as u16;
            }
        }
    }
    with_gen(|g| {
        g.streams.push(st);
        g.vbases.push((instance_id_reg, instance_id_base));
    });
    0
}

#[no_mangle]
unsafe extern "C" fn pvr_pds_render_coeff_program(
    _uses_w: i32,
    uses_z: i32,
    uses_pntc: i32,
    _varyings: *const PvrPdsCoeffVarying,
    num_varyings: u32,
    data_out: *mut u32,
    code_out: *mut u32,
    info: *mut PvrPdsCoeffInfo,
) -> i32 {
    with_gen(|g| {
        g.coeff_pntc.push(uses_pntc);
        g.coeff_z.push(uses_z);
    });
    let (nd, nc) = (2 * (num_varyings + 2) + 2, num_varyings + 2);
    unsafe {
        for i in 0..nd as usize {
            *data_out.add(i) = 0xC0EF_0000 | i as u32;
        }
        for i in 0..nc as usize {
            *code_out.add(i) = 0xC0DE_0000 | i as u32;
        }
        *info = PvrPdsCoeffInfo { data_size_dw: nd, code_size_dw: nc, ..Default::default() };
    }
    0
}

#[no_mangle]
unsafe extern "C" fn pvr_pds_render_dma_program(
    kicks: *const PvrPdsDmaKick,
    num_kicks: u32,
    _has_slc_mcu_cache_controls: i32,
    data_out: *mut u32,
    code_out: *mut u32,
    info: *mut PvrPdsRenderDmaInfo,
) -> i32 {
    unsafe {
        let mut seen = Vec::new();
        let mut words = Vec::new();

        for i in 0..num_kicks as usize {
            let k = *kicks.add(i);
            seen.push((k.address, k.dwords, k.dest_offset));
            words.push(platform_words(k.address, k.dwords));
            core::ptr::copy_nonoverlapping(
                [k.address as u32, k.dwords, k.dest_offset].as_ptr(),
                data_out.add(3 * i),
                3,
            );
            *code_out.add(i) = 0xD0A0_0000 | i as u32;
        }
        with_gen(|g| {
            g.dma_kicks.push(seen);
            g.dma_words.push(words);
        });
        *code_out.add(num_kicks as usize) = 0;
        *info = PvrPdsRenderDmaInfo {
            data_size_dw: 3 * num_kicks,
            code_size_dw: num_kicks + 1,
            temps_used: 1,
            ..Default::default()
        };
        /* a test of kept programs: whole addresses, each place named, and
         * code that tells the shapes apart by the last kick's dwords */
        if with_gen(|g| g.patchable_dma) {
            for i in 0..num_kicks as usize {
                let k = *kicks.add(i);
                let w = [k.dest_offset << 16 | k.dwords, k.address as u32, (k.address >> 32) as u32];
                core::ptr::copy_nonoverlapping(w.as_ptr(), data_out.add(3 * i), 3);
                (*info).addr_dw[i] = 3 * i as u16 + 1;
                *code_out.add(num_kicks as usize) = 0xD0AF_0000 | k.dwords;
            }
            (*info).addr_count = num_kicks;
        }
    }
    0
}

#[no_mangle]
unsafe extern "C" fn pvr_pds_generate_pixel_event_tq(
    doutu_src0: u64,
    emit_words: *const u32,
    num_rt: u32,
    _has_slc_mcu_cache_controls: i32,
    data_out: *mut u32,
    code_out: *mut u32,
    data_size_dw: *mut u32,
    code_size_dw: *mut u32,
) -> i32 {
    unsafe {
        let words = core::slice::from_raw_parts(emit_words, 2 * num_rt as usize).to_vec();
        with_gen(|g| {
            g.eot_emits.push(words);
            g.eot_doutus.push(doutu_src0);
        });
        core::ptr::copy_nonoverlapping([*emit_words, *emit_words.add(1), 0, 0].as_ptr(), data_out, 4);
        core::ptr::copy_nonoverlapping([0x0E0E_0000, 0].as_ptr(), code_out, 2);
        *data_size_dw = 4;
        *code_size_dw = 2;
    }
    0
}

/* ---- the platform ----------------------------------------------------------- */

const BORDER_GPU: u64 = HEAP_GENERAL_BASE + 0x3F00_0000;
const TILE_BUFFER_GPU: u64 = HEAP_GENERAL_BASE + 0x3E00_0000;

struct Alloc {
    /// u64 backing: every u16/u32 view of the mapping is aligned.
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    bump: [u64; 3],
    allocs: BTreeMap<u64, Alloc>,
    allocations: u32,
    /// Fail the n-th allocation from now (1 = the next).
    fail_alloc_in: u32,
    /// Submits so far (the fences).
    fence: i64,
    fail_submit: bool,
    /// Every kick: the descriptor and the VDM stream words it points at.
    kicks: Vec<(PvrRenderKick, Vec<u32>)>,
    flushed_bytes: usize,
    /// Every cache invalidation: (address, bytes).
    invalidated: Vec<(usize, usize)>,
    /// Allocations handed back (`gpu_free`), oldest first.
    frees: Vec<u64>,
    /// What the platform found wrong (a callback cannot panic: it is an
    /// `extern "C"` function); the rig fails the test with them.
    faults: Vec<String>,
    /// Every fragment kick-USC program built: (USC offset, sample rate).
    kick_usc_rates: Vec<(u64, u32)>,
    /// The temporaries every fragment kick program declared, in order.
    kick_usc_temps: Vec<(u64, u32)>,
    /// false: every kick completes at its submit (`completed` = the last
    /// fence). true: a kick completes only when a wait names it or a later
    /// one, so the waits the backend makes are seen.
    hold_completion: bool,
    completed_to: i64,
    /// Every fence the backend waited for, in order.
    waits: Vec<i64>,
    /// The OSAL clock: (the next read, its step). `None` answers -EINVAL,
    /// as before the draw steps were timed here.
    clock: Option<(u64, u64)>,
    /// Every OSAL_QUERY_DRAW_STATS report, in order.
    draw_stats: Vec<crate::draw_steps::OsalDrawStats>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

/// The `n` dwords the platform holds at GPU address `gpu` now (empty when
/// no allocation holds them).
fn platform_words(gpu: u64, n: u32) -> Vec<u32> {
    with_platform(|p| {
        let Some((base, a)) = p.allocs.range(..=gpu).next_back() else { return Vec::new() };
        let off = (gpu - base) as usize;
        if off + 4 * n as usize > a.size {
            return Vec::new();
        }
        (0..n as usize)
            .map(|i| {
                // SAFETY: the backing is u64-aligned and holds `off + 4 * n` bytes.
                unsafe { (a.mem.as_ptr() as *const u8).add(off + 4 * i).cast::<u32>().read_unaligned() }
            })
            .collect()
    })
}

fn heap_slot(base: u64) -> Option<usize> {
    match base {
        HEAP_GENERAL_BASE => Some(0),
        HEAP_PDS_BASE => Some(1),
        HEAP_USC_BASE => Some(2),
        _ => None,
    }
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let Some(h) = heap_slot(heap_base) else { return -EINVAL };
    with_platform(|p| {
        if p.fail_alloc_in > 0 {
            p.fail_alloc_in -= 1;
            if p.fail_alloc_in == 0 {
                return -ENOMEM;
            }
        }
        if size == 0 || size > 1 << 30 {
            return -ENOMEM;
        }
        let mut mem = vec![0xA5A5_A5A5_A5A5_A5A5u64; size.div_ceil(8)].into_boxed_slice();
        let gpu = heap_base + 0x1000 + p.bump[h];
        p.bump[h] += (size as u64).div_ceil(4096) * 4096;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, Alloc { mem, size });
        p.allocations += 1;
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    let m = unsafe { *mem };

    with_platform(|p| {
        if m.impl_.is_null() {
            return;
        }
        if p.allocs.remove(&m.gpu).is_none() {
            p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu));
        }
        p.frees.push(m.gpu);
    });
    0
}

unsafe extern "C" fn p_gpu_write(mem: *mut OsalGpuMem, off: usize, src: *const c_void, n: usize) -> i32 {
    let m = unsafe { *mem };
    if m.cpu.is_null() || off.checked_add(n).is_none_or(|e| e > m.size) {
        with_platform(|p| p.faults.push(format!("gpu_write of {n} bytes at {off} outside {m:?}")));
        return -EINVAL;
    }
    unsafe { core::ptr::copy_nonoverlapping(src as *const u8, (m.cpu as *mut u8).add(off), n) };
    0
}

unsafe extern "C" fn p_cache_flush(cpu: *mut c_void, n: usize) {
    with_platform(|p| {
        let inside = p.allocs.values().any(|a| {
            let base = a.mem.as_ptr() as usize;
            (cpu as usize) >= base && cpu as usize + n <= base + a.size
        });
        if !inside {
            p.faults.push(format!("cache_flush of {n} bytes at {cpu:p} outside every allocation"));
        }
        p.flushed_bytes += n;
    });
}

unsafe extern "C" fn p_cache_invd(cpu: *mut c_void, n: usize) {
    with_platform(|p| p.invalidated.push((cpu as usize, n)));
}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != size_of::<PvrRenderKick>() {
        with_platform(|p| p.faults.push(format!("submit of a {len}-byte descriptor")));
        return -(EINVAL as i64);
    }
    let k = unsafe { *(kick as *const PvrRenderKick) };
    with_platform(|p| {
        if p.fail_submit {
            return -(EIO as i64);
        }
        let Some(a) = p.allocs.get(&k.geom.vdm_ctrl_stream_base) else {
            p.faults.push(format!("the kick's VDM stream 0x{:x} is no allocation", k.geom.vdm_ctrl_stream_base));
            return -(EINVAL as i64);
        };
        let words: &[u32] = unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, a.size / 4) };
        let Some(end) = words.iter().position(|&w| w == W_TERM) else {
            p.faults.push(String::from("an unterminated VDM stream"));
            return -(EINVAL as i64);
        };
        let vdm = words[..=end].to_vec();
        p.kicks.push((k, vdm));
        p.fence += 1;
        p.fence
    })
}

unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        p.waits.push(fence);
        p.completed_to = p.completed_to.max(fence);
    });
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| if p.hold_completion { p.completed_to } else { p.fence })
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    if what == crate::osal::OSAL_QUERY_CLOCK_NS && !out.is_null() && out_sz == 8 {
        return match with_platform(|p| p.clock.as_mut().map(|c| (c.0, c.0 += c.1).0)) {
            Some(ns) => {
                // SAFETY: a u64 out-parameter of the size given.
                unsafe { *(out as *mut u64) = ns };
                0
            }
            None => -EINVAL,
        };
    }
    if what == crate::osal::OSAL_QUERY_DRAW_STATS {
        if out.is_null() || out_sz != size_of::<crate::draw_steps::OsalDrawStats>() {
            with_platform(|p| p.faults.push(format!("a {out_sz}-byte draw stats report")));
            return -EINVAL;
        }
        // SAFETY: the library's report of the size checked above.
        let d = unsafe { *(out as *const crate::draw_steps::OsalDrawStats) };
        with_platform(|p| p.draw_stats.push(d));
        return 0;
    }
    if what != OSAL_QUERY_RENDER_STATIC || out_sz != size_of::<PvrRenderStatic>() {
        return -EINVAL;
    }
    let st = PvrRenderStatic {
        eot_doutu_src0: 0x1234,
        event_pixel_pds_info: 0x55,
        /* one end-of-tile program per attachment count, and a second set for
         * a render whose last attachment comes back from a tile buffer */
        eot_doutu_src0_n: [0, 0x1001, 0x1002, 0x1003, 0x1004],
        event_pixel_pds_info_n: [0, 0x61, 0x62, 0x63, 0x64],
        eot_doutu_src0_tb_n: [0, 0x2001, 0x2002, 0x2003, 0x2004],
        event_pixel_pds_info_tb_n: [0, 0x71, 0x72, 0x73, 0x74],
        eot_doutu_src0_tb4_k: [0, 0x2004, 0x3002, 0x3003],
        tile_buffer_gpu: [TILE_BUFFER_GPU, TILE_BUFFER_GPU + 0x8000, TILE_BUFFER_GPU + 0x1_0000],
        border_gpu: BORDER_GPU,
        heap_base: [HEAP_GENERAL_BASE, HEAP_PDS_BASE, HEAP_USC_BASE],
    };
    unsafe { *(out as *mut PvrRenderStatic) = st };
    0
}

#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
extern "C" {
    /// testutil's log trampoline (a variadic function to Rust): the lines
    /// land in the TestGl recorder.
    fn yakogl_test_log(fmt: *const c_char, ...);
}
#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
const RIG_LOG: Option<unsafe extern "C" fn(*const c_char, ...)> = Some(yakogl_test_log);
#[cfg(not(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))))]
const RIG_LOG: Option<unsafe extern "C" fn(*const c_char, ...)> = None;

static RIG_OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(p_gpu_alloc),
    gpu_free: Some(p_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: Some(p_gpu_write),
    gpu_read: None,
    cache_flush: Some(p_cache_flush),
    cache_invd: Some(p_cache_invd),
    submit: Some(p_submit),
    wait: Some(p_wait),
    completed: Some(p_completed),
    reg_read: None,
    reg_write: None,
    query: Some(p_query),
    log: RIG_LOG,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// One recorded index list: topology, index address, count, instances.
type IndexList = (u32, u64, u32, u32);

/// An initialised backend on [`RIG_OSAL`] with the fake generators.
struct Rig {
    prev_osal: *const OsalOps,
    gl: TestGl,
    /// The in-process compiler's test lock, for the rig's whole life: the
    /// rig puts every option back to 0, `PVR_BACKEND_OPT_IF_LOWERING`
    /// included, and that option is the compiler's `if` lowering switch
    /// (`shaderc::set_if_lowering`), which a compile test sets and reads
    /// across a sequence of compiles under this lock. A rig without it reset
    /// the switch in the middle of such a sequence
    /// (`a_rig_waits_for_a_compile_sequence_that_set_the_if_lowering_switch`).
    /// Taken after TestGl, the order every other test uses (the V3D rig
    /// holds it the same way).
    #[cfg(feature = "shaderc-online")]
    _compiler: crate::shaderc::online::store::Serial,
    fvs: Box<ShcShader>,
    ffs: Box<ShcShader>,
}

impl Rig {
    fn new() -> Rig {
        let gl = TestGl::new(4, 4);
        #[cfg(feature = "shaderc-online")]
        let compiler = crate::shaderc::online::store::test_lock();
        *PLATFORM.lock().unwrap_or_else(|e| e.into_inner()) = Some(Platform::default());
        *GEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(GenLog::default());
        // SAFETY: tests are serialised by the TestGl guard.
        let prev_osal = unsafe {
            let prev = crate::osal::g_osal;
            crate::osal::osal_set_ops(&RIG_OSAL);
            prev
        };
        pvr_backend_shutdown();
        /* the product's frame sets: a test that asked for others restores them */
        assert_eq!(pvr_backend_set_frame_arenas(4, 1024, 768), 0);
        for o in 0..PVR_BACKEND_OPT_COUNT as u32 {
            pvr_backend_set_option(o, 0);
        }
        /* the product's defaults: the rig runs as the product does */
        #[cfg(feature = "test-knobs")]
        {
            pvr_debug_set_split_zs(true);
            pvr_debug_set_narrow_la(1);
        }
        assert_eq!(pvr_backend_init(), 0);
        let mut vs = ShcShader::ZERO;
        vs.meta_off = SHC_NO_META;
        vs.vs_psize_off = SHC_NO_PSIZE;
        vs.vs_output_size = 4;
        vs.temps = 2;
        let mut fs = ShcShader::ZERO;
        fs.meta_off = SHC_NO_META;
        fs.num_outputs = 1;
        fs.temps = 3;
        let rig = Rig {
            prev_osal,
            gl,
            #[cfg(feature = "shaderc-online")]
            _compiler: compiler,
            fvs: Box::new(vs),
            ffs: Box::new(fs),
        };
        rig.reset_records();
        /* what the last frame load bound outlives a shutdown: a test that
         * checks a frame loads nothing must not see another test's loads */
        rig.fbload().loads = [AttachmentLoad::ZERO; PVR_BACKEND_MAX_RT as usize];
        rig
    }

    fn b(&self) -> &'static mut Backend {
        // SAFETY: serialised; no entry point is running.
        unsafe { &mut PVR.get().b }
    }

    fn fbload(&self) -> &'static mut FbLoad {
        // SAFETY: as `b`.
        unsafe { &mut PVR.get().fbload }
    }

    fn reset_records(&self) {
        with_gen(|g| *g = GenLog::default());
        with_platform(|p| p.kicks.clear());
    }

    /// A 64x64 target, one vec4 attribute from a buffer, `count` sequential
    /// vertices as a triangle list.
    fn draw(&self, count: u32) -> GlesDraw {
        let mut d = GlesDraw::ZERO;
        d.target_gpu = HEAP_GENERAL_BASE + 0x2000_0000;
        d.target_w = 64;
        d.target_h = 64;
        d.do_clear = true;
        d.prim = GLES_PRIM_TRIANGLES;
        d.index_count = count;
        d.vs = &*self.fvs;
        d.fs = &*self.ffs;
        d.vs_usc_gpu = HEAP_USC_BASE + 0x10_0000;
        d.fs_usc_gpu = HEAP_USC_BASE + 0x20_0000;
        d.attribs[0] = GlesAttrib {
            components: 4,
            stride: 16,
            offset: 8,
            buffer_gpu: HEAP_GENERAL_BASE + 0x1000_0000,
            ..GlesAttrib::ZERO
        };
        d.num_attribs = 1;
        d.viewport = [0, 0, 64, 64];
        d.depth_range = [0.0, 1.0];
        d.color_write = true;
        /* every channel written, as the GL core sends a draw (and a clear)
         * with glColorMask all on */
        d.color_mask = 0xf;
        d.clear_color_mask = 0xf;
        d.line_width = 1.0;
        d
    }

    fn kicks(&self) -> Vec<(PvrRenderKick, Vec<u32>)> {
        with_platform(|p| p.kicks.clone())
    }

    fn index_lists(&self) -> Vec<(u32, u64, u32, u32)> {
        with_gen(|g| g.index_lists.clone())
    }

    fn index_sizes(&self) -> Vec<u32> {
        with_gen(|g| g.index_sizes.clone())
    }

    /// Each index list with the vertex streams its draw fetched.
    fn lists_with_streams(&self) -> Vec<(IndexList, Vec<PvrPdsVertexStream>)> {
        with_gen(|g| g.index_lists.iter().zip(&g.list_streams).map(|(l, &k)| (*l, g.streams[k].clone())).collect())
    }

    fn streams(&self) -> Vec<Vec<PvrPdsVertexStream>> {
        with_gen(|g| g.streams.clone())
    }

    /// Each vertex program's (instance id register, base instance).
    fn vbases(&self) -> Vec<(u32, u32)> {
        with_gen(|g| g.vbases.clone())
    }

    fn ppp(&self) -> Vec<PvrPppState> {
        with_gen(|g| g.ppp.clone())
    }

    /// The common-store DMA kicks of every draw recorded so far.
    fn dma_kicks(&self) -> Vec<Vec<(u64, u32, u32)>> {
        with_gen(|g| g.dma_kicks.clone())
    }

    /// The emit words of every end-of-tile program built, in order.
    fn eot_emits(&self) -> Vec<Vec<u32>> {
        with_gen(|g| g.eot_emits.clone())
    }

    /// The DOUTU of every end-of-tile program built, in order.
    fn eot_doutus(&self) -> Vec<u64> {
        with_gen(|g| g.eot_doutus.clone())
    }

    /// The dword the platform holds at GPU address `gpu`.
    fn gpu_u32(&self, gpu: u64) -> u32 {
        with_platform(|p| {
            let (base, a) = p.allocs.range(..=gpu).next_back().expect("an allocation at or below the address");
            let off = (gpu - base) as usize;
            assert!(off + 4 <= a.size, "0x{gpu:x} is past the allocation at 0x{base:x}");
            // SAFETY: the backing is u64-aligned and `off + 4` bytes long.
            unsafe { (a.mem.as_ptr() as *const u8).add(off).cast::<u32>().read_unaligned() }
        })
    }

    fn logs(&self) -> Vec<String> {
        self.gl.logs()
    }

    fn frees(&self) -> Vec<u64> {
        with_platform(|p| p.frees.clone())
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        pvr_backend_shutdown();
        // SAFETY: serialised; testutil's table goes back before its guard drops.
        unsafe { crate::osal::osal_set_ops(self.prev_osal) };
        let faults = with_platform(|p| core::mem::take(&mut p.faults));
        if !faults.is_empty() && !std::thread::panicking() {
            panic!("platform faults:\n  {}", faults.join("\n  "));
        }
    }
}

fn draw(d: &GlesDraw) -> i32 {
    // SAFETY: a valid draw for the call.
    unsafe { pvr_backend_draw(d) }
}

/* ---- tests ------------------------------------------------------------------ */

/// The lines a run logged, and whether any repeats: the per-draw log rule
/// (osal `glog_once!`): at most one line per cause, however many draws.
fn repeated_lines(lines: &[String]) -> Vec<(String, usize)> {
    let mut seen: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for l in lines {
        *seen.entry(l.as_str()).or_default() += 1;
    }
    seen.into_iter().filter(|(_, n)| *n > 1).map(|(l, n)| (l.to_string(), n)).collect()
}

/// 100 draws the backend refuses (an attribute of no components) log at
/// most one line per cause: a line per draw on the draw path is seconds on
/// a board that logs to its panel (the i.MX8MP cluster, 2026-10-05). The
/// repeats are counted, which shows the refusal ran each time.
#[test]
fn a_draw_refused_100_times_logs_each_cause_once() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.attribs[0].components = 0;
    let _ = rig.logs();
    let (_, repeats0) = crate::osal::log_repeats();
    for _ in 0..100 {
        assert!(draw(&d) < 0, "refused");
    }
    let lines = rig.logs();
    assert_eq!(repeated_lines(&lines), [], "{lines:?}");
    assert!(lines.len() <= 3, "a few causes, not a line per draw: {lines:?}");
    assert!(crate::osal::log_repeats().1.wrapping_sub(repeats0) >= 99, "the refusal ran 100 times: {lines:?}");
}

/// Each part of a PowerVR draw is counted under its step
/// (draw_steps.rs) and the draw is reported to the OSAL once: with a clock
/// that moves 1000 ns a read, a step's time is its laps. The AM62P's
/// Mapbox page spent about 55-60 us a draw in the back end with no step
/// to name (2026-12-18); this names it.
#[test]
fn a_pvr_draw_reports_each_of_its_parts_under_its_step() {
    use crate::draw_steps::Step::*;
    let rig = Rig::new();
    let uniforms = [0u32; 16];
    let mut d = rig.draw(3);
    d.vs_uniform_cpu = uniforms.as_ptr() as *const c_void;
    d.vs_uniform_dwords = 16;
    with_platform(|p| p.clock = Some((1_000_000, 1000)));
    assert_eq!(draw(&d), 0);
    let got = with_platform(|p| core::mem::take(&mut p.draw_stats));
    assert_eq!(got.len(), 1, "one report for one draw: {got:?}");
    let r = got[0];
    assert_eq!(r.untimed, 0);
    /* draw_one: BackDs before and after the frame's flush, BackFrame for
     * that flush and for the frame it opens, BackRest around record_draw
     * (its own start and the lap); record_draw: BackVertex the indices,
     * arrays and vertex-fetch program, BackEmit the kick and varying
     * programs, the PPP block and the VDM words, BackTextures and
     * BackUniforms once a stage */
    for (s, laps) in [
        (BackRest, 2),
        (BackDs, 2),
        (BackTextures, 2),
        (BackFrame, 2),
        (BackUniforms, 2),
        (BackVertex, 1),
        (BackEmit, 3),
    ] {
        assert_eq!(r.ns[s as usize], laps * 1000, "{s:?}: {r:?}");
    }
    for s in [GlProgram, GlUniforms, GlAttribs, GlTextures, GlState] {
        assert_eq!(r.ns[s as usize], 0, "{s:?}: the GL core did not run: {r:?}");
    }
    assert_eq!(pvr_backend_flush(), 0);
    assert!(with_platform(|p| core::mem::take(&mut p.draw_stats)).is_empty(), "a flush outside a draw is not timed");
}

/// Each kick names the GL context current when its frame began
/// (`PvrRenderKick::ctx` from `gl::context::current_id`, 0 with none), so
/// the driver's HWPerf drain can split the GPU time of an application with
/// two contexts (a page drawn into a texture, the window that shows it).
#[test]
fn each_kick_names_the_gl_context_its_frame_began_in() {
    use crate::gl::context::{current_id, gl_context_create, gl_context_destroy, gl_context_set_current};
    let rig = Rig::new();
    let first = current_id();
    assert_ne!(first, 0, "the rig's context is current");
    let d = rig.draw(3);
    let frame = || {
        assert_eq!(draw(&d), 0);
        assert_eq!(pvr_backend_flush(), 0);
    };
    frame();
    // SAFETY: tests are serialised by the rig; no reference to a context is held.
    let other = unsafe { gl_context_create(4, 4) };
    assert!(!other.is_null());
    let second = current_id();
    frame();
    // SAFETY: as above.
    unsafe { gl_context_set_current(core::ptr::null_mut()) };
    frame();
    // SAFETY: as above; the rig's context is live until the rig drops.
    unsafe {
        gl_context_set_current(rig.gl.ctx());
        gl_context_destroy(other);
        gl_context_set_current(rig.gl.ctx());
    }
    frame();
    assert_ne!(second, first);
    let ctx: Vec<u32> = rig.kicks().iter().map(|(k, _)| k.ctx).collect();
    assert_eq!(ctx, [first, second, 0, first]);
    /* a frame submitted under another context than the one it began in (a
     * parked frame's case) is still the first one's */
    assert_eq!(draw(&d), 0);
    // SAFETY: as above.
    unsafe { gl_context_set_current(core::ptr::null_mut()) };
    assert_eq!(pvr_backend_flush(), 0);
    // SAFETY: as above.
    unsafe { gl_context_set_current(rig.gl.ctx()) };
    assert_eq!(rig.kicks().last().map(|(k, _)| k.ctx), Some(first));
}

/* ---- a frame set aside (docs/notes/egl-open-frame-across-make-current.md) ----
 * The back end's half, driven as the GL core's hooks drive it: `frame_park`,
 * the draw that takes the frame up again, `flush_parked`, and the kick
 * numbers around them. The GL core's half is tests/egl_open_frame_*.rs. */

/// Parking on for a test, and off again when it ends, whatever it did.
struct Parking;

impl Parking {
    fn on() -> Parking {
        PARKING.store(true, core::sync::atomic::Ordering::Relaxed);
        Parking
    }
}

impl Drop for Parking {
    fn drop(&mut self) {
        PARKING.store(false, core::sync::atomic::Ordering::Relaxed);
    }
}

/// `rig.draw(count)` into a second target, of another size.
fn window_draw(rig: &Rig, count: u32) -> GlesDraw {
    let mut d = rig.draw(count);
    d.target_gpu = HEAP_GENERAL_BASE + 0x2800_0000;
    (d.target_w, d.target_h) = (32, 32);
    d.viewport = [0, 0, 32, 32];
    d
}

fn park() -> bool {
    // SAFETY: serialised; no entry point is running.
    frame_park(unsafe { &mut PVR.get().b })
}

fn submit_parked() -> i32 {
    // SAFETY: serialised; no entry point is running.
    flush_parked(unsafe { PVR.get() })
}

/// A parked frame's number is taken out of the sequence: the kicks
/// submitted meanwhile take the numbers after it, it stays pending while
/// they complete, and once the frame is taken up again and submitted the
/// number stands for that kick.
#[test]
fn a_parked_frame_s_number_is_a_hole_that_stays_pending_until_its_kick_is_done() {
    let rig = Rig::new();
    let _parking = Parking::on();
    with_platform(|p| p.hold_completion = true);
    let page = GlesDraw { do_clear: false, ..rig.draw(3) };
    assert_eq!(draw(&rig.draw(3)), 0);
    assert_eq!(pvr_backend_kick_id(), 1);
    assert!(park());
    assert!(!rig.b().frame_open && rig.b().parked.open);
    assert_eq!(pvr_backend_kick_id(), 2, "the next frame's number is past the parked one's");
    assert_eq!(pvr_last_kick(), Some(0), "nothing was submitted");
    assert_eq!(pvr_backend_free_fence(0), 1, "a free waits for a kick not yet made");
    /* two window frames */
    for id in [2u32, 3] {
        assert_eq!(draw(&window_draw(&rig, 9)), 0);
        assert_eq!(pvr_backend_kick_id(), id);
        // SAFETY: serialised; no entry point is running.
        assert_eq!(flush(unsafe { PVR.get() }), 0);
        assert_eq!(pvr_last_kick(), Some(id));
    }
    assert_eq!(rig.kicks().len(), 2);
    assert_eq!(pvr_backend_wait_kick(3), 0);
    assert_eq!(with_platform(|p| p.waits.clone()), [2], "kick 3 is the second fence");
    assert!(!pvr_backend_kick_pending(2) && !pvr_backend_kick_pending(3));
    assert!(pvr_backend_kick_pending(1), "the parked frame has not run");
    assert!(pvr_kick_parked(1) && !pvr_kick_parked(2));
    /* a draw into its target takes it up again, under a new number */
    assert_eq!(draw(&page), 0);
    assert!(rig.b().frame_open && !rig.b().parked.open);
    assert_eq!(pvr_backend_kick_id(), 4);
    assert!(pvr_backend_kick_pending(1) && !pvr_kick_parked(1));
    assert_eq!(pvr_backend_flush(), 0);
    let kicks = rig.kicks();
    assert_eq!(kicks.len(), 3);
    assert_eq!((kicks[2].0.width, kicks[2].0.height), (64, 64), "the page, after both window kicks");
    assert!(pvr_backend_kick_pending(1) && pvr_backend_kick_pending(4), "its kick is running");
    /* a wait for the old number is a wait for that kick */
    assert_eq!(pvr_backend_wait_kick(1), 0);
    assert_eq!(with_platform(|p| p.waits.clone()), [2, 3]);
    assert!(!pvr_backend_kick_pending(1) && !pvr_backend_kick_pending(4));
    assert_eq!(pvr_backend_kick_id(), 5);
    assert_eq!((rig.b().parks, rig.b().park_resumes, rig.b().park_submits), (1, 1, 0));
}

/// A parked frame submitted while another frame is being recorded takes
/// that frame's number: the number, and the parked frame's own, become
/// earlier numbers of the frame being recorded, pending until its kick has
/// completed (what was stamped with them is read by it).
#[test]
fn a_parked_frame_submitted_around_a_recorded_one_passes_its_numbers_on() {
    let rig = Rig::new();
    let _parking = Parking::on();
    with_platform(|p| p.hold_completion = true);
    assert_eq!(draw(&rig.draw(3)), 0);
    assert!(park());
    assert_eq!(draw(&window_draw(&rig, 9)), 0);
    assert_eq!(pvr_backend_kick_id(), 2);
    let window_draws = rig.b().ndraws;
    assert_eq!(submit_parked(), 0);
    assert_eq!(rig.kicks().len(), 1, "the parked frame alone");
    assert_eq!(rig.kicks()[0].0.width, 64);
    assert!(rig.b().frame_open && rig.b().target_w == 32, "the window frame is still the one recorded");
    assert_eq!(rig.b().ndraws, window_draws, "with what it held");
    assert_eq!(pvr_backend_kick_id(), 3, "its kick will be the one after the page's");
    /* the page's kick completes: both old numbers still name the window frame */
    assert_eq!(rig.b().wait_fence(1, crate::osal::OSAL_WAIT_SITE_KICK), 0);
    assert!(pvr_backend_kick_pending(1) && pvr_backend_kick_pending(2));
    assert_eq!(draw(&window_draw(&rig, 12)), 0);
    assert_eq!(pvr_backend_flush(), 0);
    let kicks = rig.kicks();
    assert_eq!(kicks.len(), 2);
    assert_eq!(kicks[1].0.width, 32);
    assert!(pvr_backend_kick_pending(1) && pvr_backend_kick_pending(2) && pvr_backend_kick_pending(3));
    assert_eq!(pvr_backend_wait_kick(2), 0);
    assert_eq!(with_platform(|p| p.waits.clone()), [1, 2], "the window's kick, which the number stands for");
    assert!(!pvr_backend_kick_pending(1) && !pvr_backend_kick_pending(2) && !pvr_backend_kick_pending(3));
}

/// The parked frame keeps its frame set, its arenas' cursors and its
/// tables: the frames recorded meanwhile use the other sets, and the kick
/// of a frame parked and taken up again holds every draw, in order.
#[test]
fn a_frame_parked_and_taken_up_again_keeps_its_set_and_its_draws() {
    let rig = Rig::new();
    let _parking = Parking::on();
    let page = GlesDraw { do_clear: false, ..rig.draw(3) };
    assert_eq!(draw(&rig.draw(3)), 0);
    let (set, gen, pds, vdm) = (rig.b().cur, rig.b().gen.bump, rig.b().pds.bump, rig.b().vdm_dw);
    assert!(park());
    /* more frames than there are other sets */
    for _ in 0..5 {
        assert_eq!(draw(&window_draw(&rig, 9)), 0);
        assert_ne!(rig.b().cur, set, "the parked frame's set is stepped over");
        assert_eq!(pvr_backend_flush_recorded_for_tests(), 0);
    }
    assert!(rig.b().parked.open);
    assert_eq!(draw(&GlesDraw { index_count: 6, ..page }), 0);
    let b = rig.b();
    assert_eq!(b.cur, set);
    assert!(b.gen.bump > gen && b.pds.bump > pds && b.vdm_dw > vdm, "the frame goes on where it stopped");
    assert_eq!(b.ndraws, 2);
    rig.reset_records();
    assert_eq!(pvr_backend_flush(), 0);
    let lists: Vec<u32> = rig.index_lists().iter().map(|l| l.2).collect();
    assert!(lists.is_empty(), "no object was recorded by the flush itself: {lists:?}");
    assert_eq!(rig.kicks().len(), 1);
}

/// What cannot be parked is refused with nothing changed: no frame, a
/// frame while one is parked, a frame that counts a query, a 4x frame, and
/// any frame with parking off or fewer than three frame sets.
#[test]
fn a_frame_that_cannot_be_parked_is_left_as_it_is() {
    let rig = Rig::new();
    assert_eq!(draw(&rig.draw(3)), 0);
    assert!(!park(), "parking is off");
    let _parking = Parking::on();
    assert_eq!(pvr_backend_flush(), 0);
    assert!(!park(), "no frame");
    assert_eq!(draw(&GlesDraw { samples: 4, ..rig.draw(3) }), 0);
    assert!(!park(), "a 4x frame");
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(draw(&rig.draw(3)), 0);
    rig.b().vis_frame = 1;
    assert!(!park(), "a frame that counts a query");
    rig.b().vis_frame = 0;
    assert!(park());
    assert_eq!(draw(&window_draw(&rig, 9)), 0);
    assert!(!park(), "one is parked already");
    assert!(rig.b().frame_open && rig.b().parked.open);
    assert_eq!(pvr_backend_flush(), 0);
    assert!(!rig.b().frame_open && !rig.b().parked.open, "a flush submits both");
    assert_eq!(rig.kicks().len(), 4);
    restart_with_arenas(2, 1024, 768);
    assert_eq!(draw(&rig.draw(3)), 0);
    assert!(!park(), "two frame sets");
    assert_eq!(pvr_backend_flush(), 0);
    restart_with_arenas(4, 1024, 768);
}

/// One block of the pool, as the back end allocates its own.
fn pool_block() -> OsalGpuMem {
    let mut m = OsalGpuMem::ZERO;
    assert_eq!(osal::gpu_alloc_now(HEAP_GENERAL_BASE, 4096, osal::OSAL_MEM_DATA, &mut m), 0);
    m
}

/// The back end's own frees while a frame is parked never reach the OSAL
/// before that frame's kick, however many there are: the OSAL would tag
/// them with the next kick submitted, which is another frame's. Past the
/// list's size a block is kept for good instead.
#[test]
fn a_back_end_free_never_reaches_the_osal_before_the_parked_frame_s_kick() {
    use core::sync::atomic::Ordering;
    let rig = Rig::new();
    let _parking = Parking::on();
    assert_eq!(draw(&rig.draw(3)), 0);
    assert!(park());
    with_platform(|p| p.frees.clear());
    let kept = HELD_KEPT.load(Ordering::Relaxed);
    let over = 3;
    let mut blocks = Vec::new();
    for _ in 0..HELD_FREES + over {
        let mut m = pool_block();
        blocks.push(m.gpu);
        held_free(&mut m);
        assert!(m.impl_.is_null(), "the caller's handle is cleared either way");
    }
    assert!(rig.frees().is_empty(), "nothing was freed with the page not submitted: {:?}", rig.frees());
    assert_eq!(HELD_KEPT.load(Ordering::Relaxed) - kept, over as u32, "what did not fit is kept");
    assert!(rig.logs().iter().any(|l| l.contains("is kept, not freed")), "{:?}", rig.logs());
    /* a window frame is submitted meanwhile: still none */
    assert_eq!(draw(&window_draw(&rig, 9)), 0);
    assert_eq!(pvr_backend_flush_recorded_for_tests(), 0);
    assert_eq!(rig.kicks().len(), 1);
    assert!(rig.b().parked.open);
    assert!(rig.frees().is_empty(), "the window's kick is not the page's: {:?}", rig.frees());
    /* the page's kick: the held ones go, in order; the kept ones never */
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.kicks().len(), 2);
    assert_eq!(rig.frees(), blocks[..HELD_FREES]);
    /* the test's own: the kept blocks are still the platform's */
    with_platform(|p| {
        for gpu in &blocks[HELD_FREES..] {
            assert!(p.allocs.remove(gpu).is_some(), "a kept block is still allocated");
        }
    });
}

/// A parked frame whose submit fails is dropped: nothing of it reached the
/// GPU, so the held frees go with the next kick as their tag and no frame
/// stays behind that could read them.
#[test]
fn a_parked_frame_that_does_not_submit_is_dropped_before_the_held_frees_go() {
    let rig = Rig::new();
    let _parking = Parking::on();
    assert_eq!(draw(&rig.draw(3)), 0);
    assert!(park());
    assert_eq!(draw(&window_draw(&rig, 9)), 0);
    with_platform(|p| p.frees.clear());
    let mut m = pool_block();
    let gpu = m.gpu;
    held_free(&mut m);
    assert!(rig.frees().is_empty());
    /* this rig installs no back-end table, so the hook's flush reaches
     * nothing: with the page still parked the frees stay */
    unpark();
    assert!(rig.b().parked.open && rig.frees().is_empty(), "{:?}", rig.frees());
    with_platform(|p| p.fail_submit = true);
    assert_ne!(submit_parked(), 0);
    with_platform(|p| p.fail_submit = false);
    assert!(rig.frees().is_empty(), "the frame being recorded is not pinned yet: {:?}", rig.frees());
    unpark();
    assert!(rig.kicks().is_empty(), "the page was not submitted");
    assert!(!rig.b().parked.open, "and is not kept to be submitted later");
    assert!(rig.b().frame_open && rig.b().target_w == 32 && rig.b().frame_pinned, "the window frame is the next kick");
    assert_eq!(pvr_backend_free_fence(0), 1, "which is the tag the frees get");
    assert_eq!(rig.frees(), [gpu]);
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.kicks().len(), 1);
    assert_eq!(rig.kicks()[0].0.width, 32);
}

fn varying(name: &str, vtxout_off: u8) -> crate::shaderc::ShcVarying {
    let mut v = crate::shaderc::ShcVarying { components: 4, vtxout_off, ..crate::shaderc::ShcVarying::ZERO };
    for (d, s) in v.name.iter_mut().zip(name.bytes()) {
        *d = s as c_char;
    }
    v
}

fn varying_checks() -> u32 {
    VARYING_CHECKS.load(core::sync::atomic::Ordering::Relaxed)
}

/// The varyings of a draw's two stages are compared by name once per stage
/// pair and frame, not at every draw: 64 draws of one pair check once, a
/// second pair once more, and the next frame checks again. An unlinked
/// pair (the fragment shader iterates an offset the vertex shader does not
/// write the varying at) is still reported.
///
/// Revert check: call `check_varyings` from `record_draw` at every draw and
/// the first count is 64.
#[test]
fn the_varyings_of_a_stage_pair_are_checked_once_a_frame() {
    let mut rig = Rig::new();
    rig.fvs.varyings[0] = varying("v_color", 4);
    rig.fvs.num_varyings = 1;
    rig.ffs.varyings[0] = varying("v_color", 4);
    rig.ffs.num_varyings = 1;
    /* the first draw clears, which opens the frame; the rest load it */
    let mut d = rig.draw(3);
    let n0 = varying_checks();
    assert_eq!(draw(&d), 0);
    d.do_clear = false;
    for _ in 1..64 {
        assert_eq!(draw(&d), 0);
    }
    assert_eq!(varying_checks() - n0, 1, "one pair, one frame: one check");

    let other_fs = Box::new(*rig.ffs);
    let mut d2 = d;
    d2.fs = &*other_fs;
    for _ in 0..8 {
        assert_eq!(draw(&d2), 0);
        assert_eq!(draw(&d), 0);
    }
    assert_eq!(varying_checks() - n0, 2, "a second pair: one more check");
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.kicks().len(), 1, "all of them in one frame");

    /* cleared again, so no frame load quad (a pair of its own) is drawn */
    d.do_clear = true;
    assert_eq!(draw(&d), 0);
    assert_eq!(varying_checks() - n0, 3, "the next frame checks again");
    assert!(!rig.logs().iter().any(|l| l.contains("unlinked shader")), "{:?}", rig.logs());

    /* the fragment shader iterates v_color from 8, the vertex shader writes it at 4 */
    let mut unlinked = Box::new(*rig.ffs);
    unlinked.varyings[0].vtxout_off = 8;
    let mut d3 = d;
    d3.fs = &*unlinked;
    assert_eq!(draw(&d3), 0);
    let lines = rig.logs();
    assert!(
        lines
            .iter()
            .any(|l| l.contains("varying 'v_color' iterated from vtxout 8, but the vertex shader writes it at 4")),
        "{lines:?}"
    );
}

#[test]
fn a_draw_and_a_flush_submit_one_terminated_kick() {
    let rig = Rig::new();
    let d = rig.draw(3);

    assert_eq!(draw(&d), 0);
    assert!(rig.kicks().is_empty(), "draws are recorded, not submitted");
    assert_eq!(pvr_backend_flush(), 0);
    let kicks = rig.kicks();
    assert_eq!(kicks.len(), 1);
    let (k, vdm) = &kicks[0];
    assert_eq!((k.width, k.height, k.samples), (64, 64, 1));
    /* the end-of-tile PDS info of the one-attachment program */
    assert_eq!(k.frag.event_pixel_pds_info, 0x61);
    assert_eq!(k.frag.num_rt, 1);
    assert_eq!(k.frag.isp_ctl, ISP_CTL_DEFAULT);
    /* PPP state, VDM state, one sequential index list, trailing PPP, terminate */
    let heads: Vec<u32> = vdm.iter().copied().filter(|w| w >> 24 >= 0xA0).collect();
    assert_eq!(
        heads,
        [W_PPP_STATE | PPP_WORDS, W_VDM_STATE, W_INDEX | PVR_VDM_TOPOLOGY_TRI_LIST, W_PPP_STATE | 3, W_TERM]
    );
    let il = rig.index_lists();
    assert_eq!(il, [(PVR_VDM_TOPOLOGY_TRI_LIST, rig.b().seq_idx.gpu, 3, 0)]);
    assert_eq!(rig.streams()[0][0].address, HEAP_GENERAL_BASE + 0x1000_0008);
    assert!(with_platform(|p| p.flushed_bytes) > 0);
    /* an empty flush submits nothing */
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.kicks().len(), 1);
}

/// The fence a free is held for (CONFIG_YAKOGL_PVR_POOL_RECLAIM in the Zephyr
/// OSAL): the kick being recorded while a frame is open, the last submitted
/// one otherwise. Both sides: a free between frames (glmark2 deletes a scene
/// after its last swap) waits only for the last submitted kick, and a free
/// while a draw is recorded still waits for that draw's kick.
#[test]
fn a_free_waits_for_the_recording_kick_only_while_a_frame_is_open() {
    let rig = Rig::new();
    let d = rig.draw(3);

    assert_eq!(pvr_backend_free_fence(0), 0, "nothing recorded, nothing submitted");
    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_free_fence(0), 1, "the open frame is kick 1");
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.kicks().len(), 1);
    assert_eq!(pvr_backend_free_fence(1), 1, "after the flush only kick 1 can read it");
    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_free_fence(1), 2);
}

/// Growing the sequential index buffer (a draw of more vertices than it
/// holds) gives the smaller one back instead of losing it.
#[test]
fn a_grown_sequential_index_buffer_gives_the_smaller_one_back() {
    let rig = Rig::new();
    assert_eq!(draw(&rig.draw(3)), 0);
    let small = rig.b().seq_idx.gpu;
    assert_eq!(rig.b().seq_idx_count, 1024);
    assert_eq!(draw(&rig.draw(5000)), 0);
    assert_eq!(rig.b().seq_idx_count, 5000);
    assert_ne!(rig.b().seq_idx.gpu, small);
    assert!(rig.frees().contains(&small), "the 1024-entry buffer was given back");
}

/// A shutdown gives back everything the backend holds (frame sets,
/// persistent programs and tables, depth/stencil buffers) after the last
/// kick, and a following init takes the same again: shutdown + init leaves
/// the pool's live bytes where they were. Before, the shutdown freed
/// nothing and the init zeroed the descriptors: ~21 MiB lost per restart.
#[test]
fn shutdown_gives_back_everything_and_a_restart_takes_the_same_again() {
    let rig = Rig::new();
    let live = || with_platform(|p| p.allocs.values().map(|a| a.size.div_ceil(4096) * 4096).sum::<usize>());
    /* a frame with a depth/stencil buffer, left open */
    let mut d = rig.draw(3);
    d.ds_persist = true;
    d.ds_id = (2 << 16) | 3;
    (d.depth_id, d.depth_gen, d.stencil_id, d.stencil_gen) = (12, 1, 13, 1);
    d.depth_test = true;
    d.depth_write = true;
    assert_eq!(draw(&d), 0);
    assert!(rig.b().ds.iter().any(|s| !s.mem.impl_.is_null()), "the frame holds a depth/stencil buffer");
    let held = live();
    assert!(held > 7 * 1024 * 1024, "the frame sets alone are 7488 KiB: {held}");
    pvr_backend_shutdown();
    assert_eq!(live(), 0, "every block back after the shutdown: {:?}", rig.logs());
    assert_eq!(rig.kicks().len(), 1, "the open frame was submitted first");
    assert_eq!(pvr_backend_init(), 0);
    let again = live();
    assert_eq!(draw(&d), 0);
    assert_eq!(live(), held, "the restart takes what the first init and the frame took (init alone {again})");
    pvr_backend_shutdown();
    assert_eq!(live(), 0);
}

/// The owner report's backend half (`pvr_backend_pool_owners`) claims every
/// byte the backend holds: on the rig, the platform's live allocations are
/// all the backend's, so the lines' KiB equal them. And the frame arenas'
/// high-water mark shows a recorded frame (never printed before; CLAUDE.md:
/// every arena prints its high-water mark).
#[test]
fn the_backend_owner_lines_claim_every_live_byte_and_show_the_arena_high_water() {
    let rig = Rig::new();
    let d = rig.draw(3);
    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    let _ = rig.logs();
    let kib = pvr_backend_pool_owners();
    let live: usize = with_platform(|p| p.allocs.values().map(|a| a.size.div_ceil(4096) * 4096).sum());
    let logs = rig.logs();
    assert_eq!(kib as usize * 1024, live, "the backend owner lines do not balance: {logs:?}");
    /* the default since the frame-set measurement: 4 x (1024 + 768 KiB) */
    assert!(
        logs.iter()
            .any(|l| l
                == "pool owner backend frame sets: 28 blocks, 7488 KiB (general 4400, pds 3088, usc 0, elsewhere 0)"),
        "{logs:?}"
    );
    let hw = logs
        .iter()
        .find(|l| l.starts_with("pool owner backend frame arenas high-water:"))
        .expect("the high-water line");
    assert!(!hw.contains("general 0 of"), "a recorded frame used its general arena: {hw}");
}

/// Restart the rig's backend with `sets` frame sets of the given arena
/// sizes (`pvr_backend_set_frame_arenas`).
fn restart_with_arenas(sets: u32, gen_kib: u32, pds_kib: u32) {
    pvr_backend_shutdown();
    assert_eq!(pvr_backend_set_frame_arenas(sets, gen_kib, pds_kib), 0);
    assert_eq!(pvr_backend_init(), 0);
}

/// A draw whose indices are staged into the GENERAL arena: 10000 u16, 20000
/// bytes, more than a 16 KiB arena holds (a triangle list, so a draw of more
/// than half an arena is cut into index pieces).
fn staged_index_draw(rig: &Rig, idx: &[u16]) -> GlesDraw {
    let mut d = rig.draw(3);
    d.index_cpu = idx.as_ptr() as *const c_void;
    d.index_bytes = (idx.len() * 2) as u32;
    d.index_count = idx.len() as u32;
    d
}

/// The frame-set knob's refusal (CONFIG_YAKOGL_PVR_ARENA_GEN_KB): a frame
/// that overflows a smaller GENERAL arena is refused, never written past
/// the arena, and the line names the arena and its size. The control, the
/// same draw with the default arenas, is drawn.
#[test]
fn a_smaller_general_arena_refuses_a_draw_it_cannot_hold_and_names_it() {
    let rig = Rig::new();
    let idx = vec![0u16; 10_000];
    let d = staged_index_draw(&rig, &idx);
    assert_eq!(draw(&d), 0, "the control: the default 4 MiB arena holds it");
    assert_eq!(pvr_backend_flush(), 0);

    restart_with_arenas(4, 16, 1024);
    let _ = rig.logs();
    let mut d = staged_index_draw(&rig, &idx);
    /* a fan, which cannot be cut into index pieces, goes whole */
    d.prim = GLES_PRIM_TRI_FAN;
    assert_eq!(draw(&d), -ENOMEM, "refused, not masked");
    assert!(rig.b().gen.bump as usize <= rig.b().gen.mem.size, "nothing written past the arena");
    let logs = rig.logs();
    assert!(
        logs.iter().any(|l| l
            == "pvr_backend: a draw (10000 vertices/indices) does not fit an empty frame: the general arena (16384 bytes) is too small; not drawn"),
        "{logs:?}"
    );
    pvr_backend_shutdown();
}

/// The default arenas since the frame-set measurement: 4 x (1024 KiB
/// GENERAL + 768 KiB PDS). A draw's client-side indices are staged into the
/// GENERAL arena: 512 KiB of them go whole, and 1.5 MB, which no longer fits
/// an empty frame, are drawn as pieces of half an arena at most (until the
/// pieces it was refused, -ENOMEM with the arena named). A fan, which cannot
/// be cut, is still refused that way.
#[test]
fn the_default_arenas_are_1024_and_768_kib_and_bound_a_draws_client_indices() {
    let rig = Rig::new();
    assert_eq!((rig.b().nsets, rig.b().gen.mem.size, rig.b().pds.mem.size), (4, 1024 * 1024, 768 * 1024));
    let small = vec![0u16; 256 * 1024];
    let mut d = staged_index_draw(&rig, &small);
    d.index_buf_gpu = HEAP_GENERAL_BASE + 0x3000_0000;
    assert_eq!(draw(&d), 0, "512 KiB of client indices fit");
    assert_eq!(rig.index_lists().iter().map(|l| l.2).collect::<Vec<_>>(), [256 * 1024], "whole");
    assert_eq!(pvr_backend_flush(), 0);
    rig.reset_records();
    let big = vec![0u16; 750_000];
    let mut d = staged_index_draw(&rig, &big);
    d.index_buf_gpu = HEAP_GENERAL_BASE + 0x3000_0000;
    assert_eq!(draw(&d), 0, "1.5 MB of client indices are drawn in pieces");
    /* (the frames a piece opens begin with a load quad: not the draw's) */
    let app = HEAP_GENERAL_BASE + 0x1000_0000 + 8;
    let counts: Vec<u32> =
        rig.lists_with_streams().iter().filter(|(_, st)| st[0].address == app).map(|(l, _)| l.2).collect();
    assert_eq!(counts.iter().sum::<u32>(), 750_000);
    assert!(counts.iter().all(|&n| n % 3 == 0 && n as usize * 2 <= 512 * 1024), "{counts:?}");
    assert_eq!(counts.len(), 3, "{counts:?}");
    assert_eq!(pvr_backend_flush(), 0);
    d.prim = GLES_PRIM_TRI_FAN;
    let _ = rig.logs();
    assert_eq!(draw(&d), -ENOMEM, "a fan reaches back to its first vertex: it is not cut");
    assert!(
        rig.logs().iter().any(|l| l
            == "pvr_backend: a draw (750000 vertices/indices) does not fit an empty frame: the general arena (1048576 bytes) is too small; not drawn"),
        "{:?}",
        rig.logs()
    );
}

/// u32 indices (issue #29106): the table takes them (`max_index_size` 4),
/// so a draw of `index_size` 4 reaches the index list as 4-byte indices
/// (B32 in the C emitter), from an element buffer and from a staged copy
/// whose values above 0xffff are intact; a sequential draw's list stays u16.
#[test]
fn u32_indices_reach_the_index_list_as_four_byte_indices() {
    assert_eq!(yakogl_backend_pvr.max_index_size, 4);
    let rig = Rig::new();
    let mut d = rig.draw(3);
    (d.index_buf_gpu, d.index_size, d.index_count) = (HEAP_GENERAL_BASE + 0x3000_0000, 4, 3);
    assert_eq!(draw(&d), 0);
    let idx: [u32; 3] = [0x1_0002, 0, 0x1_0000];
    let mut s = rig.draw(3);
    s.do_clear = false;
    (s.index_cpu, s.index_bytes, s.index_size, s.index_count) = (idx.as_ptr() as *const c_void, 12, 4, 3);
    assert_eq!(draw(&s), 0);
    let mut q = rig.draw(3);
    q.do_clear = false;
    assert_eq!(draw(&q), 0, "a sequential draw");
    let lists = rig.index_lists();
    assert_eq!(rig.index_sizes(), [4, 4, 2]);
    assert_eq!(lists[0].1, HEAP_GENERAL_BASE + 0x3000_0000, "the element buffer, in place");
    let staged: Vec<u32> = (0..3).map(|i| rig.gpu_u32(lists[1].1 + i * 4)).collect();
    assert_eq!(staged, idx, "the staged copy, 4 bytes an index");
    assert_eq!(pvr_backend_flush(), 0);
}

/// A u32 list of client indices larger than half an arena is cut into
/// pieces as a u16 one is: whole triangles, every piece's copy 4 bytes an
/// index within half the arena, the pieces' indices the draw's own.
#[test]
fn a_u32_index_list_too_big_for_half_an_arena_is_cut_into_u32_pieces() {
    let rig = Rig::new();
    let idx: Vec<u32> = (0..300_000u32).map(|i| 0x1_0000 + i % 3).collect();
    let mut d = rig.draw(3);
    d.index_cpu = idx.as_ptr() as *const c_void;
    (d.index_bytes, d.index_size, d.index_count) = (idx.len() as u32 * 4, 4, idx.len() as u32);
    d.index_buf_gpu = HEAP_GENERAL_BASE + 0x3000_0000;
    assert_eq!(draw(&d), 0, "1.2 MB of client indices are drawn in pieces");
    let app = HEAP_GENERAL_BASE + 0x1000_0000 + 8;
    let lists: Vec<((u32, u64, u32, u32), u32)> = rig
        .lists_with_streams()
        .iter()
        .zip(rig.index_sizes())
        .filter(|((_, st), _)| st[0].address == app)
        .map(|((l, _), size)| (*l, size))
        .collect();
    assert!(lists.len() >= 3, "{lists:?}");
    assert!(lists.iter().all(|&(_, size)| size == 4), "{lists:?}");
    let counts: Vec<u32> = lists.iter().map(|(l, _)| l.2).collect();
    assert_eq!(counts.iter().sum::<u32>(), 300_000);
    assert!(counts.iter().all(|&n| n % 3 == 0 && n as usize * 4 <= 512 * 1024), "{counts:?}");
    let (first, _) = lists[0];
    let got: Vec<u32> = (0..6).map(|i| rig.gpu_u32(first.1 + i * 4)).collect();
    assert_eq!(got, idx[..6], "the first piece's indices, intact");
    assert_eq!(pvr_backend_flush(), 0);
}

/// dEQP's vertex-texture grid (dEQP-GLES2.functional.texture.vertex.2d.*,
/// es2fVertexTextureTests.cpp PosTexCoordQuadGrid<2D>, GRID_SIZE_2D 127):
/// 127 x 127 quads of four client vertices each, so 64,516 vertices of a
/// vec2 position and a vec2 texture coordinate (516,128 bytes each) and
/// 96,774 u16 indices (193,548 bytes), drawn with glDrawElements from client
/// memory. 1.2 MB of staged data against the 1 MiB GENERAL arena: until the
/// indexed pieces every such draw was refused ("does not fit an empty
/// frame"), so all 45 2d cases read back the clear colour on the AM62P.
/// Now: whole triangles per piece, each piece's copy within half an arena,
/// and every index of every piece fetches the vertex it names.
#[test]
fn a_deqp_vertex_texture_grid_of_client_arrays_is_drawn_in_index_pieces() {
    let rig = Rig::new();
    const GRID: u32 = 127;
    let nv = (GRID * GRID * 4) as usize;
    /* each vertex's position is (v, -v), its coordinate (v + 0.5, 1) */
    let pos: Vec<f32> = (0..nv).flat_map(|v| [v as f32, -(v as f32)]).collect();
    let tc: Vec<f32> = (0..nv).flat_map(|v| [v as f32 + 0.5, 1.0]).collect();
    let mut idx: Vec<u16> = Vec::new();
    for q in 0..(GRID * GRID) as u16 {
        let f = q * 4;
        idx.extend_from_slice(&[f, f + 1, f + 2, f + 1, f + 3, f + 2]);
    }
    assert_eq!((nv, idx.len()), (64_516, 96_774));
    let mut d = staged_index_draw(&rig, &idx);
    d.index_buf_gpu = HEAP_GENERAL_BASE + 0x3000_0000;
    for (k, a) in [&pos, &tc].into_iter().enumerate() {
        d.attribs[k] = GlesAttrib {
            components: 2,
            stride: 8,
            vi_reg: (k * 2) as u8,
            buffer_gpu: HEAP_GENERAL_BASE + 0x1000_0000 + k as u64 * 0x10_0000,
            cpu: a.as_ptr() as *const c_void,
            cpu_bytes: (a.len() * 4) as u32,
            ..GlesAttrib::ZERO
        };
    }
    d.num_attribs = 2;
    let _ = rig.logs();
    assert_eq!(draw(&d), 0, "{:?}", rig.logs());
    assert!(!rig.logs().iter().any(|l| l.contains("not drawn")), "{:?}", rig.logs());

    /* the draw's pieces: two streams in vi0 and vi2 (a frame a piece opens
     * begins with a load quad, which has other streams) */
    let (lists, streams): (Vec<_>, Vec<_>) =
        rig.lists_with_streams().into_iter().filter(|(_, st)| st.len() == 2 && st[1].dst_reg == 2).unzip();
    assert_eq!(lists.len(), 3, "1.2 MB in pieces of at most 512 KiB: {lists:?}");
    assert_eq!(lists.iter().map(|l| l.2).sum::<u32>(), 96_774);
    let mut at = 0usize;
    for (l, st) in lists.iter().zip(&streams) {
        let n = l.2 as usize;
        assert_eq!(n % 3, 0, "whole triangles");
        for i in 0..n {
            let word = rig.gpu_u32(l.1 + (i as u64 & !1) * 2);
            let v = if i % 2 == 0 { word & 0xffff } else { word >> 16 };
            assert_eq!(v, idx[at + i] as u32, "the piece's indices are the draw's, absolute");
            let p0 = f32::from_bits(rig.gpu_u32(st[0].address.wrapping_add(v as u64 * 8)));
            let p1 = f32::from_bits(rig.gpu_u32(st[0].address.wrapping_add(v as u64 * 8 + 4)));
            let t0 = f32::from_bits(rig.gpu_u32(st[1].address.wrapping_add(v as u64 * 8)));
            assert_eq!((p0, p1, t0), (v as f32, -(v as f32), v as f32 + 0.5), "piece at index {at}, vertex {v}");
        }
        at += n;
    }
    /* the first two pieces are half an arena each: the second opens the
     * next frame, which the third, smaller one joins */
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.kicks().len(), 2);
}

/// An indexed strip is cut as a sequential one: an even number of triangles
/// per piece, each piece repeating the two vertices the next continues from.
#[test]
fn an_indexed_strip_of_client_arrays_is_cut_with_its_shared_vertices_repeated() {
    let rig = Rig::new();
    let nv = 40_000usize;
    let pos: Vec<f32> = (0..nv * 4).map(|k| k as f32).collect();
    let idx: Vec<u16> = (0..nv as u16).collect();
    let mut d = staged_index_draw(&rig, &idx);
    d.prim = GLES_PRIM_TRI_STRIP;
    d.attribs[0] = GlesAttrib {
        components: 4,
        stride: 16,
        cpu: pos.as_ptr() as *const c_void,
        cpu_bytes: (pos.len() * 4) as u32,
        ..d.attribs[0]
    };
    assert_eq!(draw(&d), 0);
    let lists = rig.index_lists();
    assert!(lists.len() >= 2, "{lists:?}");
    let mut at = 0usize;
    for (k, l) in lists.iter().enumerate() {
        let n = l.2 as usize;
        if k + 1 < lists.len() {
            assert_eq!(n % 2, 0, "an even number of triangles: {n}");
        }
        let first = rig.gpu_u32(l.1) & 0xffff;
        assert_eq!(first as usize, at, "piece {k} starts where the last one's final two vertices do");
        at += n - 2;
    }
    assert_eq!(at + 2, nv, "every vertex drawn");
}

/// A primitive whose vertex window alone is more than half an arena cannot
/// be cut finer: the draw is refused by name, as before the pieces, and
/// nothing is recorded.
#[test]
fn an_indexed_draw_whose_one_triangle_spans_more_than_half_an_arena_is_refused() {
    let rig = Rig::new();
    let nv = 65_536usize;
    let pos = vec![0f32; nv * 4];
    let idx: Vec<u16> = (0..30_000).flat_map(|_| [0u16, 1, 65_535]).collect();
    let mut d = staged_index_draw(&rig, &idx);
    d.attribs[0] = GlesAttrib {
        components: 4,
        stride: 16,
        cpu: pos.as_ptr() as *const c_void,
        cpu_bytes: (pos.len() * 4) as u32,
        ..d.attribs[0]
    };
    let _ = rig.logs();
    assert_eq!(draw(&d), -ENOMEM);
    assert!(rig.index_lists().is_empty(), "nothing recorded");
    assert!(
        rig.logs()
            .iter()
            .any(|l| l.starts_with("pvr_backend: a draw (90000 vertices/indices) does not fit an empty frame")),
        "{:?}",
        rig.logs()
    );
}

/// The vertex count of dEQP-GLES3's builtin_functions.precision vec3 draws
/// (clamp.highp_fragment.vec3, AM62P image 7 on f2a13877): one glDrawArrays
/// of client arrays.
const PRECISION_VERTICES: usize = 24_384;

/// A draw of `nv` sequential vertices with four staged arrays, as dEQP's
/// shader executor sends one: a vec4 position and three vec3 inputs, 52
/// bytes a vertex (1,267,968 bytes for [`PRECISION_VERTICES`], past the
/// 1 MiB GENERAL arena). Vertex `v` of array `k` holds `v * 4 + k` in its
/// first component; the arrays are returned to keep them alive.
fn staged_arrays_draw(rig: &Rig, nv: usize) -> (GlesDraw, Vec<Vec<f32>>) {
    let comps = [4usize, 3, 3, 3];
    let arrays: Vec<Vec<f32>> = comps
        .iter()
        .enumerate()
        .map(|(k, &c)| {
            (0..nv).flat_map(|v| (0..c).map(move |j| if j == 0 { (v * 4 + k) as f32 } else { 0.5 })).collect()
        })
        .collect();
    let mut d = rig.draw(nv as u32);
    let mut reg = 0u8;
    for (k, a) in arrays.iter().enumerate() {
        d.attribs[k] = GlesAttrib {
            components: comps[k] as u8,
            stride: comps[k] as u32 * 4,
            vi_reg: reg,
            cpu: a.as_ptr() as *const c_void,
            cpu_bytes: (a.len() * 4) as u32,
            ..GlesAttrib::ZERO
        };
        reg += comps[k] as u8;
    }
    d.num_attribs = 4;
    (d, arrays)
}

/// The index lists of the draw [`staged_arrays_draw`] built (its four
/// streams; a frame a piece opens begins with a load quad, which has other
/// streams), with the absolute vertex every index names, checked to fetch
/// that vertex's data from each stream.
fn staged_pieces(rig: &Rig) -> Vec<Vec<u32>> {
    rig.lists_with_streams()
        .into_iter()
        .filter(|(_, st)| st.len() == 4 && st[0].dst_reg == 0 && st[1].dst_reg == 4)
        .map(|(l, st)| {
            (0..l.2 as u64)
                .map(|i| {
                    let word = rig.gpu_u32(l.1 + (i & !1) * 2);
                    let v = if i % 2 == 0 { word & 0xffff } else { word >> 16 };
                    for (k, s) in st.iter().enumerate() {
                        let x = f32::from_bits(rig.gpu_u32(s.address.wrapping_add(v as u64 * s.stride as u64)));
                        assert_eq!(x, (v * 4 + k as u32) as f32, "vertex {v} of stream {k}");
                    }
                    v
                })
                .collect()
        })
        .collect()
}

/// AM62P image 7 (dEQP-GLES3, f2a13877) stopped at
/// shaders.builtin_functions.precision.clamp.highp_fragment.vec3: its
/// 24,384-vertex glDrawArrays of client arrays "does not fit an empty frame:
/// the general arena (1048576 bytes) is too small", a ResourceError that
/// ended the run 1,397 cases early. Only an indexed draw was cut by its
/// staged size. Now a sequential one is too: whole triangles per piece,
/// each piece's copies within half an arena, and every vertex drawn once,
/// fetching its own data.
#[test]
fn a_24384_vertex_draw_arrays_of_client_arrays_is_drawn_in_pieces() {
    let rig = Rig::new();
    let (d, _arrays) = staged_arrays_draw(&rig, PRECISION_VERTICES);
    assert!(staged_bytes(&d) > rig.b().gen.mem.size as u64, "the draw is larger than an empty arena");
    let _ = rig.logs();
    assert_eq!(draw(&d), 0, "{:?}", rig.logs());
    assert!(!rig.logs().iter().any(|l| l.contains("not drawn")), "{:?}", rig.logs());
    let pieces = staged_pieces(&rig);
    assert_eq!(
        pieces.len(),
        3,
        "1.27 MB in pieces of at most 512 KiB: {:?}",
        pieces.iter().map(Vec::len).collect::<Vec<_>>()
    );
    assert!(pieces.iter().all(|p| p.len() % 3 == 0), "whole triangles");
    let all: Vec<u32> = pieces.concat();
    assert_eq!(all, (0..PRECISION_VERTICES as u32).collect::<Vec<_>>(), "every vertex once, in order, absolute");
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.kicks().len(), 2, "the second piece opens the next frame, which the third joins");
}

/// Strips repeat the vertices the next piece continues from (an even number
/// of triangles per piece keeps the winding), line strips one, line lists
/// cut on an even vertex; the pieces' primitives are the draw's, each once.
#[test]
fn a_sequential_strip_or_line_draw_of_client_arrays_is_cut_on_primitive_boundaries() {
    let rig = Rig::new();
    let (mut d, _arrays) = staged_arrays_draw(&rig, PRECISION_VERTICES);
    for (prim, unit, overlap) in [
        (GLES_PRIM_TRI_STRIP, 2usize, 2usize),
        (GLES_PRIM_LINE_STRIP, 1, 1),
        (GLES_PRIM_LINES, 2, 0),
        (GLES_PRIM_POINTS, 1, 0),
    ] {
        rig.reset_records();
        d.prim = prim;
        assert_eq!(draw(&d), 0, "mode {prim}: {:?}", rig.logs());
        let pieces = staged_pieces(&rig);
        assert!(pieces.len() >= 3, "mode {prim}: {} pieces", pieces.len());
        let mut at = 0u32;
        for (k, p) in pieces.iter().enumerate() {
            assert_eq!(p[0], at, "mode {prim}: piece {k} starts where the last one's shared vertices do");
            assert!(p.windows(2).all(|w| w[1] == w[0] + 1), "mode {prim}: piece {k} is a run of vertices");
            if k + 1 < pieces.len() {
                assert_eq!((p.len() - overlap) % unit, 0, "mode {prim}: piece {k} ends on a primitive boundary");
            }
            at += (p.len() - overlap) as u32;
        }
        assert_eq!(at as usize + overlap, PRECISION_VERTICES, "mode {prim}: every vertex drawn");
        assert_eq!(pvr_backend_flush(), 0);
    }
}

/// gl_VertexID stays the draw's vertex number in every piece: the pieces
/// address the sequential index list at their first vertex, so the index
/// (IR0) is absolute and only the staged copies are windowed.
#[test]
fn a_sequential_draw_reading_gl_vertexid_is_cut_with_absolute_indices() {
    let rig = Rig::new();
    let (mut d, _arrays) = staged_arrays_draw(&rig, PRECISION_VERTICES);
    let mut vs = *rig.fvs;
    vs.vs_vertex_id_reg1 = 5;
    d.vs = &vs;
    assert_eq!(draw(&d), 0, "{:?}", rig.logs());
    let pieces = staged_pieces(&rig);
    assert!(pieces.len() >= 2);
    let seq = rig.b().seq_idx.gpu;
    let lists: Vec<_> = rig.lists_with_streams().into_iter().filter(|(_, st)| st.len() == 4).map(|(l, _)| l).collect();
    let mut at = 0u64;
    for l in &lists {
        assert_eq!(l.1, seq + at * 2, "the piece reads the sequential list from its first vertex");
        at += l.2 as u64;
    }
    assert_eq!(pieces.concat(), (0..PRECISION_VERTICES as u32).collect::<Vec<_>>());
}

/// A fan or a line loop reaches back to its first vertex and is not cut: it
/// goes whole and is refused by name, as an indexed one is.
#[test]
fn a_sequential_fan_or_loop_of_client_arrays_too_large_for_the_arena_is_refused_by_name() {
    let rig = Rig::new();
    let (mut d, _arrays) = staged_arrays_draw(&rig, PRECISION_VERTICES);
    for prim in [GLES_PRIM_TRI_FAN, GLES_PRIM_LINE_LOOP] {
        restart_with_arenas(4, 1024, 768);
        rig.reset_records();
        let _ = rig.logs();
        d.prim = prim;
        assert_eq!(draw(&d), -ENOMEM, "mode {prim}");
        assert!(rig.index_lists().is_empty(), "nothing recorded");
        assert!(
            rig.logs().iter().any(|l| l
                == "pvr_backend: a draw (24384 vertices/indices) does not fit an empty frame: the general arena (1048576 bytes) is too small; not drawn"),
            "mode {prim}: {:?}",
            rig.logs()
        );
    }
}

/// What a frame recorded, folded into one number: the VDM words of every
/// kick, the index lists, the vertex streams, the PPP states' count, and
/// the bytes of the GENERAL and PDS arenas the frame filled.
fn frame_fingerprint(rig: &Rig) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut mix = |x: u64| {
        for b in x.to_le_bytes() {
            h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
        }
    };
    let b = rig.b();
    for a in [&b.gen, &b.pds] {
        // SAFETY: the arena is a live CPU mapping of mem.size >= bump bytes.
        let bytes = unsafe { core::slice::from_raw_parts(a.mem.cpu as *const u8, a.bump as usize) };
        mix(a.bump as u64);
        bytes.iter().for_each(|&x| mix(x as u64));
    }
    for l in rig.index_lists() {
        [l.0 as u64, l.1, l.2 as u64, l.3 as u64].into_iter().for_each(&mut mix);
    }
    for st in rig.streams() {
        for s in st {
            [s.address, s.stride as u64, s.dma_size as u64, s.dst_reg as u64, s.per_instance as u64]
                .into_iter()
                .for_each(&mut mix);
        }
    }
    mix(rig.ppp().len() as u64);
    assert_eq!(pvr_backend_flush(), 0);
    for (_, words) in rig.kicks() {
        words.into_iter().for_each(|w| mix(w as u64));
    }
    h
}

/// A draw that fits half an arena records exactly what it did before the
/// sequential pieces: the fingerprints were taken on 79c73ea2, before the
/// change, with the same draws.
#[test]
fn a_fitting_draw_records_the_same_frame_as_before_the_sequential_pieces() {
    let rig = Rig::new();
    let mut got = Vec::new();
    /* a VBO draw; one staged vec4 of 24,384 vertices (390 KB); a staged
     * strip of 30,000 vertices (480 KB, just under half an arena); and the
     * precision draw cut to 10,000 vertices (520 KB) */
    for case in 0..4 {
        restart_with_arenas(4, 1024, 768);
        rig.reset_records();
        /* the bytes between the 16-byte aligned copies are never written:
         * zero them, or they hold what an earlier test left there */
        for a in [&rig.b().gen, &rig.b().pds] {
            // SAFETY: the arena is a live CPU mapping of mem.size bytes,
            // past the bump of a frame nothing has recorded into yet.
            unsafe {
                let b = a.bump as usize;
                core::ptr::write_bytes((a.mem.cpu as *mut u8).add(b), 0, a.mem.size - b)
            };
        }
        let one: Vec<f32> = (0..30_000 * 4).map(|i| i as f32).collect();
        let (mut d, _arrays) = staged_arrays_draw(&rig, 10_000);
        match case {
            0 => d = rig.draw(PRECISION_VERTICES as u32),
            1 | 2 => {
                d = rig.draw(if case == 1 { PRECISION_VERTICES as u32 } else { 30_000 });
                if case == 2 {
                    d.prim = GLES_PRIM_TRI_STRIP;
                }
                d.attribs[0] = GlesAttrib {
                    components: 4,
                    stride: 16,
                    cpu: one.as_ptr() as *const c_void,
                    cpu_bytes: d.index_count * 16,
                    ..GlesAttrib::ZERO
                };
            }
            _ => {}
        }
        assert!(staged_bytes(&d) <= rig.b().gen.mem.size as u64 / 2, "case {case} fits");
        assert_eq!(draw(&d), 0, "case {case}");
        assert_eq!(rig.index_lists().len(), 1, "case {case}: drawn whole");
        got.push(frame_fingerprint(&rig));
    }
    std::println!("fingerprints: {got:#x?}");
    assert_eq!(got, FITTING_DRAW_FINGERPRINTS);
}

/// [`a_fitting_draw_records_the_same_frame_as_before_the_sequential_pieces`]'s
/// fingerprints, taken on 79c73ea2.
const FITTING_DRAW_FINGERPRINTS: [u64; 4] =
    [0x738f1a79705cffbb, 0x50bc022ef19984d5, 0xcd1bc084af510302, 0xcb902fa8b5be2f15];

/// Fewer, smaller frame sets: the owner report counts what was built, and
/// kicks rotate through the sets in use only.
#[test]
fn two_small_frame_sets_are_what_the_backend_builds_and_rotates() {
    let rig = Rig::new();
    restart_with_arenas(2, 64, 16);
    for _ in 0..3 {
        assert_eq!(draw(&rig.draw(3)), 0);
        assert_eq!(pvr_backend_flush(), 0);
        assert!(rig.b().cur < 2, "only the first two sets are used");
    }
    let _ = rig.logs();
    let kib = pvr_backend_pool_owners();
    let per_set = 16 + 4 + 64 + 64 + 4 + 4 + 4;
    let logs = rig.logs();
    assert!(
        logs.iter().any(|l| l
            == &format!(
                "pool owner backend frame sets: 14 blocks, {} KiB (general {}, pds {}, usc 0, elsewhere 0)",
                2 * per_set,
                2 * (64 + 64 + 4 + 4 + 4),
                2 * (16 + 4)
            )),
        "{logs:?}"
    );
    let live: usize = with_platform(|p| p.allocs.values().map(|a| a.size.div_ceil(4096) * 4096).sum());
    assert_eq!(kib as usize * 1024, live, "the restart left the first init's memory live: {logs:?}");
    pvr_backend_shutdown();
}

/// The setter's refusals leave the configuration as it was.
#[test]
fn the_frame_arena_setter_refuses_what_it_cannot_build() {
    let rig = Rig::new();
    /* running: the same configuration is accepted, another is refused */
    assert_eq!(pvr_backend_set_frame_arenas(4, 1024, 768), 0);
    assert_eq!(pvr_backend_set_frame_arenas(4, 4096, 1024), -EBUSY);
    pvr_backend_shutdown();
    for (sets, gen, pds) in
        [(0, 4096, 1024), (5, 4096, 1024), (4, 15, 1024), (4, 4097, 1024), (4, 4096, 7), (4, 4096, 1025)]
    {
        assert_eq!(pvr_backend_set_frame_arenas(sets, gen, pds), -EINVAL, "{sets} x ({gen} + {pds})");
    }
    assert_eq!(pvr_backend_init(), 0);
    assert_eq!(rig.b().nsets, 4, "the refusals changed nothing");
    assert_eq!((rig.b().gen.mem.size, rig.b().pds.mem.size), (1024 * 1024, 768 * 1024));
}

#[test]
fn a_sequential_triangle_list_past_65535_vertices_is_drawn_in_pieces() {
    let rig = Rig::new();
    let d = rig.draw(70_000);

    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    let il: Vec<u32> = rig.index_lists().iter().map(|l| l.2).collect();
    assert_eq!(il, [65535, 70_000 - 65535], "whole triangles per piece");
    let st = rig.streams();
    assert_eq!(st.len(), 2);
    assert_eq!(st[1][0].address - st[0][0].address, 65535 * 16, "the second piece starts at vertex 65535");
    assert_eq!(rig.kicks().len(), 1, "both pieces in one frame");
    assert!(rig.b().seq_idx_count >= 65535);
}

#[test]
fn strips_are_cut_with_their_shared_vertices_repeated() {
    let rig = Rig::new();
    let mut d = rig.draw(140_000);

    d.prim = GLES_PRIM_TRI_STRIP;
    assert_eq!(draw(&d), 0);
    let st = rig.streams();
    let firsts: Vec<u64> = st.iter().map(|s| (s[0].address - st[0][0].address) / 16).collect();
    let counts: Vec<u32> = rig.index_lists().iter().map(|l| l.2).collect();
    /* 65534 vertices per piece (an even number of triangles keeps the
     * winding), each piece restarting two vertices back */
    assert_eq!(firsts, [0, 65532, 131064]);
    assert_eq!(counts, [65534, 65534, 140_000 - 131064]);

    rig.reset_records();
    /* the same frame, no clear: a clear after the draw would be a clear
     * quad ahead of the pieces (`clear_joins_frame`) */
    d.do_clear = false;
    d.prim = GLES_PRIM_LINE_STRIP;
    d.index_count = 65536;
    assert_eq!(draw(&d), 0);
    let st = rig.streams();
    assert_eq!((st[1][0].address - st[0][0].address) / 16, 65534);
    assert_eq!(rig.index_lists().iter().map(|l| l.2).collect::<Vec<_>>(), [65535, 2]);

    rig.reset_records();
    d.prim = GLES_PRIM_LINES;
    d.index_count = 65536;
    assert_eq!(draw(&d), 0);
    assert_eq!(rig.index_lists().iter().map(|l| l.2).collect::<Vec<_>>(), [65534, 2]);
}

#[test]
fn a_piece_keeps_per_instance_streams_and_copies_only_its_staged_vertices() {
    let rig = Rig::new();
    let mut d = rig.draw(66_000);
    /* a staged per-vertex array (2 floats per vertex) and a per-instance one */
    let verts: Vec<f32> = (0..66_000 * 2).map(|i| i as f32).collect();
    let inst: Vec<f32> = vec![7.0; 3 * 4];
    d.attribs[0] = GlesAttrib {
        components: 2,
        stride: 8,
        cpu: verts.as_ptr() as *const c_void,
        cpu_bytes: (verts.len() * 4) as u32,
        ..GlesAttrib::ZERO
    };
    d.attribs[1] = GlesAttrib {
        vi_reg: 4,
        components: 4,
        stride: 16,
        per_instance: 1,
        cpu: inst.as_ptr() as *const c_void,
        cpu_bytes: 48,
        ..GlesAttrib::ZERO
    };
    d.num_attribs = 2;
    d.instance_count = 3;

    let gen0 = rig.b().gen.bump;
    assert_eq!(draw(&d), 0);
    let st = rig.streams();
    assert_eq!(st.len(), 2);
    /* piece 2's per-vertex stream is a copy of vertices 65535.. */
    let a = st[1][0].address;
    let gen = rig.b().gen;
    let off = (a - gen.mem.gpu) as usize;
    // SAFETY: the arena is a live CPU mapping; the copy lies inside it.
    let first = unsafe { ((gen.mem.cpu as *const u8).add(off) as *const f32).read_unaligned() };
    assert_eq!(first, (65535 * 2) as f32);
    assert_eq!(st[1][1].per_instance, 1);
    assert!(rig.index_lists().iter().all(|l| l.3 == 3), "every piece is instanced");
    /* the pieces copied about the array once, not once per piece */
    assert!((gen.bump - gen0) < (verts.len() * 4) as u32 + 64 * 1024);
}

#[test]
fn draws_that_cannot_be_cut_report_e2big() {
    let rig = Rig::new();
    let mut d = rig.draw(70_000);

    for prim in [GLES_PRIM_TRI_FAN, GLES_PRIM_LINE_LOOP] {
        d.prim = prim;
        assert_eq!(draw(&d), -E2BIG);
    }
    /* and a count that would need more pieces than the backend allows */
    d.prim = GLES_PRIM_TRIANGLES;
    d.index_count = i32::MAX as u32;
    assert_eq!(draw(&d), -E2BIG);
    assert_eq!(draw(&rig.draw(MAX_PIECES * 65535 + 1)), -E2BIG, "one piece too many");
    assert_eq!(draw(&rig.draw(MAX_PIECES * 65535)), 0, "the largest draw the backend splits");
    /* a fresh frame, which the refused draw's clear opens: in the frame
     * above it would be a clear quad (`clear_joins_frame`) */
    assert_eq!(pvr_backend_flush(), 0);
    rig.reset_records();
    d.index_count = 70_000;
    let mut vs = *rig.fvs;
    vs.vs_vertex_id_reg1 = 5;
    d.vs = &vs;
    assert_eq!(draw(&d), -E2BIG, "gl_VertexID would restart per piece");
    assert!(rig.index_lists().is_empty());
    assert!(rig.logs().iter().any(|l| l.contains("cannot be split")), "{:?}", rig.logs());
    d.vs = &*rig.fvs;
    /* a batched second index list would be emitted once per piece */
    d.index_count = 70_000;
    d.index_count2 = 3;
    d.index_buf2_gpu = HEAP_GENERAL_BASE + 0x4000_0000;
    assert_eq!(draw(&d), -E2BIG);
    d.index_count2 = 0;
    /* 65535 vertices still fit one list */
    d.index_count = 65535;
    assert_eq!(draw(&d), 0);
}

#[test]
fn a_draw_that_does_not_fit_the_frame_goes_into_the_next_one() {
    let rig = Rig::new();
    /* the split, at the 4 MiB arena this test was sized for (the default is
     * 1 MiB since the frame-set measurement) */
    restart_with_arenas(4, 4096, 1024);
    let mut d = rig.draw(3);
    /* staged indices of 1.5 MB: two fit the 4 MB arena, the third does not */
    let idx = vec![0u16; 750_000];
    d.index_cpu = idx.as_ptr() as *const c_void;
    d.index_bytes = 1_500_000;
    d.index_count = 750_000;
    d.index_buf_gpu = HEAP_GENERAL_BASE + 0x3000_0000;

    assert_eq!(draw(&d), 0);
    d.do_clear = false;
    assert_eq!(draw(&d), 0);
    assert!(rig.kicks().is_empty());
    assert_eq!(draw(&d), 0, "retried in a fresh frame");
    assert_eq!(rig.kicks().len(), 1, "the full frame was submitted");
    assert_eq!(rig.b().ndraws, 2, "the new frame: the colour-load quad and the draw");
    assert_eq!(pvr_backend_flush(), 0);
    let indexed = rig.index_lists().iter().filter(|l| l.2 == 750_000).count();
    assert_eq!(indexed, 3);
}

#[test]
fn a_draw_larger_than_an_empty_frame_is_out_of_memory_and_leaves_the_frame_alone() {
    let rig = Rig::new();
    let mut d = rig.draw(3);

    assert_eq!(draw(&d), 0);
    let idx = vec![0u16; 750_000];
    let mut big = d;
    big.do_clear = false;
    big.index_cpu = idx.as_ptr() as *const c_void;
    big.index_bytes = 1_500_000;
    big.index_count = 750_000;
    big.index_buf_gpu = HEAP_GENERAL_BASE + 0x3000_0000;
    /* a fan cannot be cut into index pieces: it goes whole */
    big.prim = GLES_PRIM_TRI_FAN;
    assert_eq!(draw(&big), -ENOMEM);
    assert_eq!(rig.kicks().len(), 1, "the retry submitted the frame");
    assert!(rig.logs().iter().any(|l| l.contains("does not fit an empty frame")), "{:?}", rig.logs());
    /* the failed draw left no trace in the new frame */
    let fresh = (rig.b().pds.bump, rig.b().gen.bump, rig.b().ndraws);
    assert_eq!(rig.b().ndraws, 1, "only the load quad");
    assert_eq!(draw(&big), -ENOMEM);
    assert_eq!(rig.kicks().len(), 1, "no retry when the frame holds no draw of the application");
    assert_eq!((rig.b().pds.bump, rig.b().gen.bump, rig.b().ndraws), fresh);
    /* a draw after it records normally */
    d.do_clear = false;
    assert_eq!(draw(&d), 0);
    assert_eq!(rig.b().ndraws, 2);
}

#[test]
fn a_failed_draw_leaves_no_trace_in_the_frame() {
    let rig = Rig::new();
    let d = rig.draw(3);
    let idx = [0u16; 3];
    let mut bad = d;
    bad.index_cpu = idx.as_ptr() as *const c_void;
    bad.index_bytes = u32::MAX; /* the bound check must not wrap */
    bad.index_count = 3;
    /* a fan goes whole (an indexed draw of more staged bytes than half an
     * arena is otherwise cut into pieces, each copying only its indices) */
    bad.prim = GLES_PRIM_TRI_FAN;

    assert_eq!(draw(&d), 0);
    /* the arena cannot take it; the frame has an application draw, so it
     * is retried once in a new frame, where it fails again. `bad`'s clear
     * went into the first frame as a clear quad before the draw
     * (`clear_joins_frame`), so the new frame loads that colour back: its
     * load quad is all it holds */
    assert_eq!(draw(&bad), -ENOMEM);
    assert_eq!(rig.kicks().len(), 1);
    let b = rig.b();
    assert_eq!((b.ndraws, b.frame_quads), (1, 1), "the load quad alone");
    /* the next draw records right after it */
    let streams0 = rig.streams().len();
    assert_eq!(draw(&GlesDraw { do_clear: false, ..d }), 0);
    assert_eq!(rig.b().ndraws, 2);
    assert_eq!(rig.streams().len(), streams0 + 1);
}

/// A VDM size field that does not fit refuses the draw: -E2BIG (not retried
/// in a new frame: a fresh frame would not make the value fit), and the
/// frame is as it was; the next draw records normally.
#[test]
fn a_refused_vdm_size_field_refuses_the_draw_and_leaves_the_frame_alone() {
    let rig = Rig::new();
    let d = rig.draw(3);
    /* no clear: it joins the open frame instead of starting the next one */
    let more = GlesDraw { do_clear: false, ..d };

    assert_eq!(draw(&d), 0);
    let before = (rig.b().pds.bump, rig.b().gen.bump, rig.b().ndraws, rig.b().vdm_dw, rig.b().term_gpu);
    with_gen(|g| g.refuse_vdm_state = true);
    assert_eq!(draw(&more), -E2BIG);
    with_gen(|g| g.refuse_vdm_state = false);
    assert_eq!((rig.b().pds.bump, rig.b().gen.bump, rig.b().ndraws, rig.b().vdm_dw, rig.b().term_gpu), before);
    assert!(rig.kicks().is_empty(), "a refusal submits nothing");
    assert_eq!(draw(&more), 0);
    assert_eq!(rig.b().ndraws, 2);
}

/// A PPP size field that does not fit refuses the draw the same way: -E2BIG,
/// nothing allocated or recorded, and the next draw records normally.
#[test]
fn a_refused_ppp_size_field_refuses_the_draw_and_leaves_the_frame_alone() {
    let rig = Rig::new();
    let d = rig.draw(3);
    /* no clear: it joins the open frame instead of starting the next one */
    let more = GlesDraw { do_clear: false, ..d };

    assert_eq!(draw(&d), 0);
    let before = (rig.b().pds.bump, rig.b().gen.bump, rig.b().ndraws, rig.b().vdm_dw, rig.b().term_gpu);
    with_gen(|g| g.refuse_ppp_block = true);
    assert_eq!(draw(&more), -E2BIG);
    with_gen(|g| g.refuse_ppp_block = false);
    assert_eq!((rig.b().pds.bump, rig.b().gen.bump, rig.b().ndraws, rig.b().vdm_dw, rig.b().term_gpu), before);
    assert!(rig.kicks().is_empty(), "a refusal submits nothing");
    assert_eq!(draw(&more), 0);
    assert_eq!(rig.b().ndraws, 2);
}

/// A non-size field that does not fit (here the index address's low bits)
/// refuses the draw the same way: -E2BIG, the frame as it was, and the next
/// draw records normally.
#[test]
fn a_refused_index_list_field_refuses_the_draw_and_leaves_the_frame_alone() {
    let rig = Rig::new();
    let d = rig.draw(3);
    /* no clear: it joins the open frame instead of starting the next one */
    let more = GlesDraw { do_clear: false, ..d };

    assert_eq!(draw(&d), 0);
    let before = (rig.b().pds.bump, rig.b().gen.bump, rig.b().ndraws, rig.b().vdm_dw, rig.b().term_gpu);
    with_gen(|g| g.refuse_index_list = true);
    assert_eq!(draw(&more), -E2BIG);
    with_gen(|g| g.refuse_index_list = false);
    assert_eq!((rig.b().pds.bump, rig.b().gen.bump, rig.b().ndraws, rig.b().vdm_dw, rig.b().term_gpu), before);
    assert!(rig.kicks().is_empty(), "a refusal submits nothing");
    assert_eq!(draw(&more), 0);
    assert_eq!(rig.b().ndraws, 2);
}

/// A refused terminate block refuses the draw that would carry it, with the
/// frame as it was.
#[test]
fn a_refused_terminate_block_refuses_the_draw_and_leaves_the_frame_alone() {
    let rig = Rig::new();
    let d = rig.draw(3);
    let more = GlesDraw { do_clear: false, ..d };

    assert_eq!(draw(&d), 0);
    let before = (rig.b().pds.bump, rig.b().gen.bump, rig.b().ndraws, rig.b().vdm_dw, rig.b().term_gpu);
    with_gen(|g| g.refuse_terminate = true);
    assert_eq!(draw(&more), -E2BIG);
    with_gen(|g| g.refuse_terminate = false);
    assert_eq!((rig.b().pds.bump, rig.b().gen.bump, rig.b().ndraws, rig.b().vdm_dw, rig.b().term_gpu), before);
    assert!(rig.kicks().is_empty(), "a refusal submits nothing");
    assert_eq!(draw(&more), 0);
    assert_eq!(rig.b().ndraws, 2);
}

/// A refused ISP scissor word (a coordinate that does not fit its 16-bit
/// field) refuses the draw the same way: -E2BIG, the frame as it was, and
/// the next draw records normally.
#[test]
fn a_refused_scissor_word_refuses_the_draw_and_leaves_the_frame_alone() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.scissor = true;
    d.scissor_rect = [4, 4, 8, 8]; /* not the whole target: reaches the scissor table */
    let more = GlesDraw { do_clear: false, ..d };

    assert_eq!(draw(&d), 0);
    let before = (rig.b().pds.bump, rig.b().gen.bump, rig.b().ndraws, rig.b().vdm_dw, rig.b().term_gpu);
    with_gen(|g| g.refuse_scissor = true);
    assert_eq!(draw(&more), -E2BIG);
    with_gen(|g| g.refuse_scissor = false);
    assert_eq!((rig.b().pds.bump, rig.b().gen.bump, rig.b().ndraws, rig.b().vdm_dw, rig.b().term_gpu), before);
    assert!(rig.kicks().is_empty(), "a refusal submits nothing");
    assert_eq!(draw(&more), 0);
    assert_eq!(rig.b().ndraws, 2);
}

#[test]
fn a_full_depth_bias_table_splits_the_frame() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.polygon_offset = true;

    for i in 0..DBIAS_MAX_ENTRIES + 6 {
        d.polygon_offset_units = i as f32;
        assert_eq!(draw(&d), 0);
        d.do_clear = false;
    }
    assert_eq!(rig.kicks().len(), 1, "the 65th distinct bias opened a new frame");
    assert_eq!(rig.b().ndbias, 6);
    let idx: Vec<u32> = rig.ppp().iter().filter(|s| s.dbias_enable != 0).map(|s| s.dbias_index).collect();
    let want: Vec<u32> = (0..DBIAS_MAX_ENTRIES).chain(0..6).collect();
    assert_eq!(idx, want, "every draw names its own entry");
    /* the same state again shares the entry */
    assert_eq!(draw(&d), 0);
    assert_eq!(rig.b().ndbias, 6);
}

#[test]
fn a_full_scissor_table_splits_the_frame() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.scissor = true;

    for i in 0..SCISSOR_MAX_ENTRIES + 2 {
        d.scissor_rect = [(i % 60) as i32, (i / 60) as i32, 4, 4];
        assert_eq!(draw(&d), 0);
        d.do_clear = false;
    }
    assert_eq!(rig.kicks().len(), 1);
    assert_eq!(rig.b().nscissor, 2);
    let idx: Vec<u32> = rig.ppp().iter().filter(|s| s.scissor_enable != 0).map(|s| s.scissor_index).collect();
    assert_eq!(idx.len(), SCISSOR_MAX_ENTRIES as usize + 2);
    assert_eq!(idx[SCISSOR_MAX_ENTRIES as usize - 1], SCISSOR_MAX_ENTRIES - 1);
    assert_eq!(idx[SCISSOR_MAX_ENTRIES as usize..], [0, 1]);
}

#[test]
fn the_draw_table_limit_splits_the_frame() {
    let rig = Rig::new();
    let mut d = rig.draw(3);

    for _ in 0..MAX_DRAWS_PER_FRAME + 1 {
        assert_eq!(draw(&d), 0);
        d.do_clear = false;
    }
    assert_eq!(rig.kicks().len(), 1);
    assert_eq!(rig.b().ndraws, 2, "load quad + the draw that did not fit");
}

#[test]
fn malformed_tables_are_rejected_without_indexing_them() {
    let rig = Rig::new();
    let d = rig.draw(3);

    assert_eq!(unsafe { pvr_backend_draw(core::ptr::null()) }, -EINVAL);
    for n in [17u8, 255] {
        let mut m = d;
        m.num_attribs = n;
        assert_eq!(draw(&m), -EINVAL, "{n} attributes");
    }
    let mut m = d;
    m.attribs[0].components = 0;
    pvr_backend_set_option(PVR_BACKEND_OPT_DEBUG, 1);
    assert_eq!(draw(&m), -EINVAL);
    m.attribs[0].components = 5;
    assert_eq!(draw(&m), -EINVAL);
    m.attribs[0].components = 4;
    m.attribs[0].format = 1;
    assert_eq!(draw(&m), -EINVAL);
    pvr_backend_set_option(PVR_BACKEND_OPT_DEBUG, 0);

    /* staged indices shorter than the count (and a wrapped count * 2) */
    let idx = [0u16; 4];
    let mut m = d;
    m.index_cpu = idx.as_ptr() as *const c_void;
    m.index_bytes = 5;
    m.index_count = 3;
    assert_eq!(draw(&m), -EINVAL);
    m.index_count = 0x8000_0002;
    m.index_bytes = m.index_count.wrapping_mul(2);
    assert_eq!(draw(&m), -EINVAL);

    let mut m = d;
    m.fs = core::ptr::null();
    assert_eq!(draw(&m), -EINVAL);
    let mut m = d;
    m.target_w = 0;
    assert_eq!(draw(&m), -EINVAL);
    let mut ffs = *rig.ffs;
    ffs.num_varyings = 17;
    let mut m = d;
    m.fs = &ffs;
    assert_eq!(draw(&m), -EINVAL);
    assert!(rig.index_lists().is_empty());
}

#[test]
fn the_attribute_dump_survives_a_zero_component_count() {
    let _rig = Rig::new();
    let v = [1.0f32; 4];
    let a = GlesAttrib { components: 0, cpu: v.as_ptr() as *const c_void, cpu_bytes: 16, ..GlesAttrib::ZERO };
    dump_attrib(&a);
}

#[test]
fn huge_targets_do_not_overflow_the_kick_arithmetic() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.target_w = u32::MAX;
    d.target_h = u32::MAX;
    d.ds_persist = true;
    d.ds_id = 9;
    d.do_clear_depth = true;
    d.clear_depth = 1.0;

    /* no depth buffer can be allocated for it: a depth clear is refused
     * (ds_refuse_lost), and the colour-only draw goes ahead without one */
    assert_eq!(draw(&d), -ENOMEM);
    d.do_clear_depth = false;
    assert_eq!(draw(&d), 0);
    assert_eq!(rig.b().frame_ds, DsStore::NoMemory);
    assert_eq!(pvr_backend_flush(), 0);
    let (k, _) = rig.kicks()[0];
    assert_eq!(k.frag.pbe_word[0][1], (u32::MAX - 1) as u64 | (((u32::MAX - 1) as u64) << 32));
    assert_eq!(ds_bytes(u32::MAX, u32::MAX, 4), None);
    /* whole 32-pixel ISP store tiles (upstream 3696af1), per sample */
    assert_eq!(ds_bytes(17, 1, 4), Some(64 * 64 * 4));
    assert_eq!(ds_bytes(16, 16, 1), Some(32 * 32 * 4));
    assert_eq!(ds_bytes(512, 300, 1), Some(512 * 320 * 4), "a 300-row target stores 320 rows");
}

#[test]
fn arena_sizes_are_checked_without_wrapping() {
    let _rig = Rig::new();
    let mut backing = vec![0u64; 16];
    let mut a = Arena {
        mem: OsalGpuMem {
            cpu: backing.as_mut_ptr() as *mut c_void,
            gpu: HEAP_GENERAL_BASE + 0x1000,
            phys: 0,
            size: 128,
            impl_: core::ptr::null_mut(),
        },
        bump: 5,
    };
    let src = [0u8; 8];
    let mut gpu = 0;
    // SAFETY: the sizes are rejected before `src` is read.
    unsafe {
        assert_eq!(arena_put(&mut a, src.as_ptr(), u32::MAX, 16, None, None), -EFRAME_FULL);
        assert_eq!(arena_put(&mut a, src.as_ptr(), u32::MAX - 20, 16, None, None), -EFRAME_FULL);
        a.bump = u32::MAX - 3;
        assert_eq!(arena_put(&mut a, src.as_ptr(), 1, 16, None, None), -EFRAME_FULL, "the alignment wraps");
        a.bump = 5;
        assert_eq!(arena_put(&mut a, src.as_ptr(), 8, 16, None, Some(&mut gpu)), 0);
    }
    assert_eq!((a.bump, gpu), (24, HEAP_GENERAL_BASE + 0x1010));
    // SAFETY: 104 bytes are left but 112 are asked for.
    unsafe { assert_eq!(arena_put(&mut a, [0u8; 112].as_ptr(), 112, 1, None, None), -EFRAME_FULL) };
    assert_eq!(a.bump, 24, "a rejected copy leaves the bump alone");
}

#[test]
fn an_unsupported_sample_count_does_not_split_every_draw() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.samples = 3;

    for _ in 0..4 {
        assert_eq!(draw(&d), 0);
        d.do_clear = false;
    }
    assert!(rig.kicks().is_empty());
    assert_eq!(rig.b().samples, 1);
    d.samples = 4;
    assert_eq!(draw(&d), 0);
    assert_eq!(rig.kicks().len(), 1, "a real change of the sample count still splits");
}

/// The sample rates of the draws' fragment programs (the fixed programs the
/// backend builds at init, the clears, are left out: they are not at the
/// draw's USC address).
fn draw_rates(rig: &Rig) -> Vec<u32> {
    let off = heap_off_of(rig.draw(3).fs_usc_gpu) as u64;
    with_platform(|p| p.kick_usc_rates.iter().filter(|r| r.0 == off).map(|r| r.1).collect())
}

#[test]
fn a_multisampled_draw_that_reads_the_pixel_runs_per_sample() {
    let rig = Rig::new();
    with_platform(|p| p.kick_usc_rates.clear());
    let mut d = rig.draw(3);

    d.samples = 4;
    assert_eq!(draw(&d), 0);
    d.do_clear = false;
    d.blend = true;
    assert_eq!(draw(&d), 0);
    d.samples = 1;
    assert_eq!(draw(&d), 0);
    assert_eq!(
        draw_rates(&rig),
        [PDS_DOUTU_SAMPLE_RATE_INSTANCE, PDS_DOUTU_SAMPLE_RATE_FULL, PDS_DOUTU_SAMPLE_RATE_INSTANCE],
        "4x plain, 4x blended, 1x blended"
    );
}

#[test]
fn a_multisampled_draw_with_the_kill_epilogue_runs_per_sample() {
    let rig = Rig::new();
    let mut fs = *rig.ffs;
    fs.uses_discard = 1;
    let mut d = rig.draw(3);
    d.fs = &fs;
    d.samples = 4;
    assert_eq!(draw(&d), 0);
    assert_eq!(draw_rates(&rig), [PDS_DOUTU_SAMPLE_RATE_FULL]);
}

#[test]
fn the_control_word_carries_the_draws_sample_mask_and_alpha_to_coverage() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.sample_mask = 0x5;
    d.alpha_to_coverage = true;
    assert_eq!(fs_meta_word(1, &d), SHC_FS_META_DEFAULT, "one sample: GL ignores both");
    assert_eq!(fs_meta_word(4, &d), 0x0000_0bfe | 1 << 25, "colour writes, mask 0b0101, a2c");
    d.sample_mask = 0xf;
    d.alpha_to_coverage = false;
    assert_eq!(fs_meta_word(4, &d), 0x0000_1ffe, "every sample of four");
}

#[test]
fn a_sequential_index_allocation_failure_is_out_of_memory() {
    let rig = Rig::new();
    let d = rig.draw(2000); /* more than the first 1024-index buffer */

    with_platform(|p| p.fail_alloc_in = 1);
    assert_eq!(draw(&d), -ENOMEM);
    assert!(rig.kicks().is_empty(), "not a frame-full retry");
    assert_eq!(draw(&d), 0);
    assert_eq!(rig.b().seq_idx_count, 2000);
}

#[test]
fn a_failed_submit_drops_the_frame_and_the_next_draw_starts_a_new_one() {
    let rig = Rig::new();
    let mut d = rig.draw(3);

    assert_eq!(draw(&d), 0);
    with_platform(|p| p.fail_submit = true);
    d.target_gpu += 0x1000_0000; /* a target change submits the open frame */
    assert_eq!(draw(&d), -EIO);
    assert!(!rig.b().frame_open);
    with_platform(|p| p.fail_submit = false);
    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.kicks().len(), 1);
}

/// The kick's clear-depth word is the unfused `dz * 16777215 + 0.5` (the
/// Zephyr C build: gcc -std=c17 does not contract it; see the top of
/// backend.rs), not the fused-multiply-add result a gnu11 build gives.
#[test]
fn the_clear_depth_word_is_the_unfused_product_plus_a_half() {
    let rig = Rig::new();
    let unfused = |dz: f32| (dz * 16777215.0 + 0.5) as u32;
    let fused = |dz: f32| dz.mul_add(16777215.0, 0.5) as u32;
    let dz =
        (1..10_000).map(|i| i as f32 / 10_000.0).find(|&z| unfused(z) != fused(z)).expect("a depth where they differ");
    let mut d = rig.draw(3);
    d.ds_persist = true;
    d.ds_id = 1;
    d.do_clear_depth = true;
    d.clear_depth = dz;

    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    let (k, _) = rig.kicks()[0];
    assert_eq!(k.frag.isp_bgobjdepth, unfused(dz));
    assert_ne!(k.frag.isp_bgobjdepth, fused(dz));
    /* ISP_CTL.dbias_is_int reaches a kick with a depth/stencil buffer
     * (since the AM62P A/B, RESULTS 1i: dEQP
     * polygon_offset 14/0 with it, 10/4 without; gl_test case 3 passes
     * either way). */
    assert_eq!(k.frag.isp_ctl & ISP_CTL_DBIAS_IS_INT, ISP_CTL_DBIAS_IS_INT);
    assert_eq!(k.frag.cmd_flags, FRAG_FLAGS_DEPTHBUFFER | FRAG_FLAGS_STENCILBUFFER);
}

#[test]
fn the_depth_bias_constant_is_integer_units_only_with_a_depth_buffer() {
    let rig = Rig::new();
    /* no depth/stencil: nothing to bias, and the bit must stay clear */
    let mut d = rig.draw(3);
    d.polygon_offset = true;
    d.polygon_offset_units = 4.0;
    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.kicks()[0].0.frag.isp_ctl & ISP_CTL_DBIAS_IS_INT, 0, "no D/S buffer, no dbias_is_int");
}

/// dEQP fbo.render.shared_depthbuffer's shape: FBO A (depth 2, stencil 3)
/// draws, then FBO B (the same depth 2, its own stencil 4). The two kicks
/// store and load one depth buffer and each its own stencil, through
/// CR_ISP_STENCIL_LOAD_BASE with the separate-stencil enable, and B loads
/// the depth A stored. With the `test-knobs` feature,
/// `pvr_debug_set_split_zs(false)` too (gl_test 123's other arm): each pair
/// has a packed buffer of its own, and B's depth is not A's (the AM62P's 14
/// fbo.render failures, a60104c2).
#[test]
fn split_depth_and_stencil_share_the_depth_between_fbos() {
    let arms: &[bool] = if cfg!(feature = "test-knobs") { &[false, true] } else { &[true] };
    for &split in arms {
        let rig = Rig::new();
        #[cfg(feature = "test-knobs")]
        pvr_debug_set_split_zs(split);
        /* the GL core's identities: depth object serial 12, stencil objects
         * 13 and 14, each at storage stamp 1; ds_id names them by slot */
        for stencil in [3u32, 4] {
            let mut d = rig.draw(3);
            d.ds_persist = true;
            d.ds_id = (2 << 16) | stencil;
            (d.depth_id, d.depth_gen, d.stencil_id, d.stencil_gen) = (12, 1, 10 + stencil, 1);
            d.depth_test = true;
            assert_eq!(draw(&d), 0);
            assert_eq!(pvr_backend_flush(), 0);
        }
        /* the depth object specified again (a new stamp, the same names):
         * its old contents are gone, so it is another buffer */
        let mut d = rig.draw(3);
        d.ds_persist = true;
        d.ds_id = (2 << 16) | 3;
        (d.depth_id, d.depth_gen, d.stencil_id, d.stencil_gen) = (12, 2, 13, 1);
        d.depth_test = true;
        assert_eq!(draw(&d), 0);
        assert_eq!(pvr_backend_flush(), 0);
        let k = rig.kicks();
        assert_eq!(k.len(), 3);
        if split {
            let (a, c) = (&k[0].0.frag, &k[2].0.frag);
            assert_ne!(a.isp_zload_store_base, c.isp_zload_store_base, "a respecified depth is a new buffer");
            assert_eq!(a.isp_stencil_load_store_base, c.isp_stencil_load_store_base, "the same stencil object");
        }
        let (a, b) = (&k[0].0.frag, &k[1].0.frag);
        if split {
            assert_eq!(a.isp_zload_store_base, b.isp_zload_store_base, "one depth buffer for both FBOs");
            assert_ne!(a.isp_stencil_load_store_base, b.isp_stencil_load_store_base, "a stencil each");
            for f in [a, b] {
                assert_eq!(f.isp_stencil_load_store_base & ISP_STENCIL_BASE_SEPARATE, 1, "the separate-stencil enable");
                assert_ne!(f.isp_stencil_load_store_base & !1, f.isp_zload_store_base, "apart from the depth");
            }
            assert_ne!(b.isp_zlsctl & ZLSCTL_ZLOADEN, 0, "B loads the depth A stored");
            assert_eq!(b.isp_zlsctl & ZLSCTL_SLOADEN, 0, "B's own stencil holds no store yet");
        } else {
            assert_ne!(a.isp_zload_store_base, b.isp_zload_store_base, "the FB2 symptom: a depth per pair");
            assert_eq!(a.isp_stencil_load_store_base, a.isp_zload_store_base, "packed D24S8");
        }
        drop(rig);
    }
}

const STENCIL_LOAD_BITS: u64 = ZLSCTL_SLOADEN | ZLSCTL_FORCEZLOAD;

/// Draw `d` and submit its frame: the kick's ISP_ZLSCTL.
fn zlsctl_of(rig: &Rig, d: &GlesDraw) -> u64 {
    assert_eq!(draw(d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    rig.kicks().last().expect("a kick").0.frag.isp_zlsctl
}

/// A draw into a framebuffer object with these objects (0: none) on its
/// depth and stencil points, named as the GL core names them, that clears
/// colour and depth and not stencil.
fn ds_objects_draw(rig: &Rig, depth: u32, stencil: u32) -> GlesDraw {
    let mut d = rig.draw(3);
    d.ds_persist = true;
    d.ds_id = (depth << 16) | stencil;
    (d.depth_id, d.depth_gen) = (depth, u32::from(depth != 0));
    (d.stencil_id, d.stencil_gen) = (stencil, u32::from(stencil != 0));
    d.depth_test = true;
    d.do_clear_depth = true;
    d.clear_depth = 1.0;
    d
}

/// glmark2 refract's and shadow's depth pass (issue #1199): a framebuffer
/// with a depth object and no stencil object, depth cleared each frame. No
/// frame loads a stencil, which the buffer does not keep; the stores and a
/// load of the depth are as before.
#[test]
fn a_depth_only_framebuffer_never_loads_a_stencil() {
    const STORES: u64 = ZLSCTL_ZSTOREEN | ZLSCTL_SSTOREEN | ZLSCTL_FORCEZSTORE;
    for z_only in [false, true] {
        let rig = Rig::new();
        let mut d = ds_objects_draw(&rig, 12, 0);
        if z_only {
            d.target_gpu = 0;
        }
        for frame in 0..2 {
            let z = zlsctl_of(&rig, &d);
            assert_eq!(z & (STENCIL_LOAD_BITS | ZLSCTL_ZLOADEN), 0, "frame {frame}, z_only {z_only}: nothing to load");
            assert_eq!(z & STORES, STORES, "frame {frame}, z_only {z_only}: the stores stay");
        }
        /* a frame that continues the pass keeps its depth */
        (d.do_clear, d.do_clear_depth) = (false, false);
        let z = zlsctl_of(&rig, &d);
        assert_eq!(
            z & (STENCIL_LOAD_BITS | ZLSCTL_ZLOADEN),
            ZLSCTL_ZLOADEN | ZLSCTL_FORCEZLOAD,
            "z_only {z_only}: the depth alone is loaded"
        );
    }
}

/// Every target that has a stencil loads it in a frame that clears colour
/// and depth only: a window (or pbuffer), one object on both points, a
/// stencil object of its own, a stencil with no depth; at one sample and 4x.
#[test]
fn a_target_with_a_stencil_loads_it_when_only_depth_is_cleared() {
    const WINDOW: u32 = 0x8000_0001;
    for samples in [1, 4] {
        for (what, depth, stencil) in
            [("window", WINDOW, WINDOW), ("packed", 12, 12), ("separate", 12, 13), ("stencil only", 0, 13)]
        {
            let rig = Rig::new();
            let mut d = ds_objects_draw(&rig, depth, stencil);
            if depth == WINDOW {
                d.ds_id = WINDOW;
            }
            d.samples = samples;
            d.do_clear_depth = depth != 0;
            d.stencil = true;
            let first = zlsctl_of(&rig, &d);
            assert_eq!(first & ZLSCTL_SLOADEN, 0, "{what} at {samples}: no store to load yet");
            let second = zlsctl_of(&rig, &d);
            assert_eq!(second & STENCIL_LOAD_BITS, STENCIL_LOAD_BITS, "{what} at {samples}: the stencil is loaded");
            d.do_clear_stencil = true;
            let cleared = zlsctl_of(&rig, &d);
            assert_eq!(cleared & ZLSCTL_SLOADEN, 0, "{what} at {samples}: a cleared stencil is not");
        }
    }
}

/// A depth-stencil object on both points, then on the depth point alone,
/// then on both again, and on the stencil point alone: the frame in between
/// loads no stencil and does not touch the buffer that holds it, and the
/// later frames load the stencil stored there.
#[test]
fn a_packed_object_attached_as_depth_alone_keeps_its_stencil_for_later() {
    let rig = Rig::new();
    let both = ds_objects_draw(&rig, 12, 12);
    let depth_only = ds_objects_draw(&rig, 12, 0);
    let mut stencil_only = ds_objects_draw(&rig, 0, 12);
    stencil_only.do_clear_depth = false;

    /* attached as depth first: the stencil then starts undefined */
    assert_eq!(zlsctl_of(&rig, &depth_only) & STENCIL_LOAD_BITS, 0);
    let mut write = both;
    write.do_clear_stencil = true;
    write.clear_stencil = 0x5a;
    assert_eq!(zlsctl_of(&rig, &write) & ZLSCTL_SLOADEN, 0, "cleared, not loaded");
    let stored = rig.kicks().last().unwrap().0.frag.isp_stencil_load_store_base;

    assert_eq!(zlsctl_of(&rig, &depth_only) & STENCIL_LOAD_BITS, 0, "no stencil attached");
    let between = rig.kicks().last().unwrap().0.frag;
    assert_ne!(between.isp_stencil_load_store_base & !1, stored & !1, "its stencil store goes elsewhere");
    assert_ne!(between.isp_zload_store_base, stored & !1);

    assert_eq!(zlsctl_of(&rig, &both) & STENCIL_LOAD_BITS, STENCIL_LOAD_BITS, "the stencil again");
    assert_eq!(rig.kicks().last().unwrap().0.frag.isp_stencil_load_store_base, stored, "from where it was stored");

    zlsctl_of(&rig, &stencil_only);
    assert_eq!(zlsctl_of(&rig, &stencil_only) & STENCIL_LOAD_BITS, STENCIL_LOAD_BITS, "on the stencil point alone");
}

/// ISP_CTL.dbias_is_int in a frame with a depth/stencil buffer: the ISP
/// takes glPolygonOffset's constant in integer depth units (the AM62P A/B,
/// RESULTS 1i), and the retired option that used to clear it changes
/// nothing.
#[test]
fn a_frame_with_depth_takes_the_integer_depth_bias() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.ds_persist = true;
    d.ds_id = 1;
    d.polygon_offset = true;
    d.polygon_offset_units = 4.0;
    let mut bits = Vec::new();
    for value in [None, Some(0)] {
        if let Some(v) = value {
            pvr_backend_set_option(PVR_BACKEND_OPT_RETIRED_DBIAS_INT, v);
        }
        assert_eq!(draw(&d), 0);
        assert_eq!(pvr_backend_flush(), 0);
        bits.push(rig.kicks().last().unwrap().0.frag.isp_ctl & ISP_CTL_DBIAS_IS_INT);
    }
    assert_eq!(bits, [ISP_CTL_DBIAS_IS_INT; 2], "set, and the retired slot changes nothing");
}

#[test]
fn a_piece_that_opens_a_new_frame_loads_the_colour_instead_of_clearing_it() {
    let rig = Rig::new();
    /* sized for the 4 MiB arena (the default is 1 MiB since the frame-set
     * measurement) */
    restart_with_arenas(4, 4096, 1024);
    let mut d = rig.draw(66_000);
    /* 64 bytes per vertex of staged data: a piece is 32766 vertices (2.1 MB
     * of the 4 MB arena), so the second piece does not fit the frame */
    let verts = vec![0u8; 66_000 * 64];
    d.attribs[0] = GlesAttrib {
        components: 4,
        stride: 64,
        cpu: verts.as_ptr() as *const c_void,
        cpu_bytes: verts.len() as u32,
        ..GlesAttrib::ZERO
    };
    assert!(d.do_clear, "the draw clears the target");

    assert_eq!(draw(&d), 0);
    assert_eq!(rig.kicks().len(), 1, "the frame was split inside the draw");
    assert!(!rig.b().frame_cleared, "the continuation frame keeps the colour");
    assert_eq!(rig.b().frame_quads, 1, "it starts with the colour-load quad");
    let counts: Vec<u32> = rig.index_lists().iter().map(|l| l.2).collect();
    /* two pieces fill the arena, then the load quad (6) opens the next
     * frame; no piece is drawn twice */
    assert_eq!(counts, [32766, 32766, 6, 468]);
}

/* ---- gl_PointCoord (case 83) ------------------------------------------------- */

#[test]
fn a_fragment_shader_reading_gl_pointcoord_gets_a_point_sprite_iterator() {
    /* pco reads gl_PointCoord from the coefficients after W and places the
     * varyings after it; the driver has to iterate them with a point-sprite
     * DOUTI. Without it case 83 read s = t = 1.0 across the sprite on the
     * AM62P (2026-09-23): the record's uses_pntc must reach the generator. */
    let rig = Rig::new();
    for pntc in [0u8, 1] {
        rig.reset_records();
        let mut ffs = *rig.ffs;
        ffs.uses_pntc = pntc;
        let mut d = rig.draw(3);
        d.fs = &ffs;
        d.prim = GLES_PRIM_POINTS;
        assert_eq!(draw(&d), 0, "uses_pntc={pntc}");
        assert_eq!(with_gen(|g| g.coeff_pntc.clone()), vec![pntc as i32], "uses_pntc={pntc}");
    }
}

/// A point sprite on a target stored y-up (flip_y 0) is drawn as
/// SPRITE_10UV, so gl_PointCoord.t starts at the window's top there too
/// (dEQP builtin_variable.pointcoord into a y-up pbuffer; the AM62P passes
/// with it, 27ebd89a); on a target stored top-down, SPRITE_01UV as always.
#[test]
fn a_point_on_a_y_up_target_is_drawn_as_sprite_10uv() {
    let rig = Rig::new();
    for (flip_y, want) in [(false, PVR_TA_OBJTYPE_SPRITE_10UV), (true, PVR_TA_OBJTYPE_SPRITE_01UV)] {
        assert_eq!(pvr_backend_flush(), 0);
        rig.reset_records();
        let mut d = rig.draw(3);
        d.prim = GLES_PRIM_POINTS;
        d.flip_y = flip_y;
        assert_eq!(draw(&d), 0);
        let ppp = with_gen(|g| g.ppp.clone());
        assert!(!ppp.is_empty());
        assert!(
            ppp.iter().all(|st| st.objtype == want),
            "flip_y {flip_y}: {:?}",
            ppp.iter().map(|s| s.objtype).collect::<Vec<_>>()
        );
    }
    assert_eq!(PVR_TA_OBJTYPE_SPRITE_10UV, 2, "ppp.xml OBJTYPE SPRITE_10UV");
}

/* ---- a fragment shader that reads the pixel ---------------------------------- */

#[test]
fn a_depth_writing_draw_that_reads_the_pixel_is_translucent_not_opaque() {
    /* OPAQUE lets the ISP remove hidden surfaces: only the front-most
     * fragment of a pixel is shaded. A shader that reads the pixel -- a
     * colour-masked draw or clear keeps channels of what is under it -- then
     * reads a pixel the object behind never reached. Mesa's pvr runs
     * `uses.fbfetch` TRANSLUCENT (pvr_arch_pipeline.c); so does this, and a
     * depth-writing draw that does not read the pixel stays OPAQUE. */
    let rig = Rig::new();
    for fbfetch in [0u8, 1] {
        rig.reset_records();
        let mut ffs = *rig.ffs;
        ffs.uses_fbfetch = fbfetch;
        let mut d = rig.draw(3);
        d.fs = &ffs;
        d.do_clear = false;
        d.depth_test = true;
        d.depth_write = true;
        assert_eq!(draw(&d), 0, "uses_fbfetch={fbfetch}");
        let want = if fbfetch != 0 { PVR_PPP_PASSTYPE_TRANSLUCENT } else { PVR_PPP_PASSTYPE_OPAQUE };
        assert_eq!(with_gen(|g| g.passtypes.last().copied()), Some(want), "uses_fbfetch={fbfetch}");
    }
}

/* ---- glClear with glColorMask partly on --------------------------------------- */

#[test]
fn a_partially_masked_clear_quad_draws_the_masked_program_for_its_mask() {
    /* The PowerVR has no per-channel colour write mask: the clear quad is
     * drawn with the masked clear program for the mask (it reads the pixel
     * back for the channels left off), its four uniform dwords the clear
     * colour as floats, and TRANSLUCENT so the pixel it reads is there. A
     * full mask keeps the plain clear program; a one-channel float target
     * with red off clears no colour. */
    let rig = Rig::new();
    let mut first = rig.draw(3);
    first.do_clear = false;
    assert_eq!(draw(&first), 0);
    let mut cq = rig.draw(0);
    cq.clear_quad = true;
    cq.do_clear = true;
    cq.clear_rgba = [1.0, 0.5, 0.25, 1.0];
    cq.clear_color_mask = 0b0101;
    /* the draw's own mask is not the clear's (gc-backend's contract) */
    cq.color_mask = 0xf;
    assert_eq!(draw(&cq), 0);
    assert_eq!(
        with_gen(|g| g.passtypes.last().copied()),
        Some(PVR_PPP_PASSTYPE_TRANSLUCENT),
        "the masked clear reads the pixel"
    );
    let fl = rig.fbload();
    let i = clear_masked_index(0, 0b0101).expect("a partial mask");
    assert_eq!(fl.load_draw.fs, &fl.clear_mask_sh[i] as *const ShcShader, "the program for R and B");
    assert_eq!(fl.load_draw.fs_usc_gpu, rig.b().clear_mask_fs[i].gpu);
    assert_eq!(fl.load_draw.fs_uniform_dwords, 4);
    // SAFETY: the uniform pointer is the backend's own four floats.
    let u = unsafe { core::slice::from_raw_parts(fl.load_draw.fs_uniform_cpu as *const f32, 4) };
    assert_eq!(u, [1.0, 0.5, 0.25, 1.0]);
    assert_eq!(fl.load_draw.color_mask, 0b0101);

    cq.clear_color_mask = 0xf;
    assert_eq!(draw(&cq), 0);
    assert_eq!(
        rig.fbload().load_draw.fs,
        &rig.fbload().clear_fs_sh as *const ShcShader,
        "every channel: the plain clear"
    );

    let before = rig.index_lists().len();
    let mut r16 = cq;
    r16.target_format = GLES_SURF_R16F;
    r16.clear_color_mask = 0b1110;
    assert_eq!(draw(&r16), 0);
    assert_eq!(rig.index_lists().len(), before, "R16F with red off: nothing to clear, no quad");
}

#[test]
fn a_partially_masked_clear_fused_into_a_draw_becomes_the_masked_quad_before_it() {
    /* gc-backend's contract: a partial mask can arrive on the background
     * clear (`do_clear` without `clear_quad`), fused into the draw that
     * follows it. The background object writes every channel, so the
     * PowerVR records the masked clear quad first and the draw after it, and
     * the frame is not background-cleared (the pixels the mask leaves alone
     * are kept). */
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.do_clear = true;
    d.clear_rgba = [1.0, 0.0, 0.0, 1.0];
    d.clear_color_mask = 0b0011;
    assert_eq!(draw(&d), 0);
    assert!(!rig.b().frame_cleared, "not the frame's background clear");
    let fl = rig.fbload();
    let i = clear_masked_index(0, 0b0011).expect("a partial mask");
    assert_eq!(fl.load_draw.fs, &fl.clear_mask_sh[i] as *const ShcShader, "the masked quad for R and G");
    /* the colour-load quad (6), the masked clear quad (6), then the draw (3) */
    let counts: Vec<u32> = rig.index_lists().iter().map(|l| l.2).collect();
    assert_eq!(counts, [6, 6, 3], "the clear lands before the draw it was fused into");
    assert_eq!(rig.kicks().len(), 0, "and forces no flush");
}

/* ---- gl_FragCoord.z (the record's uses_z) ------------------------------------- */

#[test]
fn a_fragment_shader_reading_the_z_plane_gets_a_z_iterator_and_the_te_hands_z_over() {
    /* pco reads gl_FragCoord.z from coefficient set 0, ahead of W; the driver
     * iterates it only when the record says so, and the TE only passes Z to
     * the TSP when TA_OUTPUT_SEL.tsp_unclamped_z_pres is set (Mesa
     * pvr_arch_pipeline.c:1503, pvr_arch_cmd_buffer.c:6587). Both have to
     * follow the flag, or the shader reads a set nobody wrote. */
    let rig = Rig::new();
    for z in [0u8, 1] {
        assert_eq!(pvr_backend_flush(), 0);
        rig.reset_records();
        let mut ffs = *rig.ffs;
        ffs.uses_z = z;
        let mut d = rig.draw(3);
        d.fs = &ffs;
        assert_eq!(draw(&d), 0, "uses_z={z}");
        assert_eq!(with_gen(|g| g.coeff_z.clone()), vec![z as i32], "uses_z={z}");
        let ppp = with_gen(|g| g.ppp.clone());
        assert_eq!(ppp.len(), 1, "uses_z={z}: one PPP block per draw");
        assert_eq!(ppp[0].z_pres, z as i32, "uses_z={z}");
    }
}

/* ---- gl_FrontFacing (upstream 3b827f2) --------------------------------------- */

#[test]
fn a_fragment_shader_reading_gl_frontfacing_gets_the_front_face_op() {
    /* The USC combines the ISP's facing bit with an op in a shared register:
     * 0 keep, 1 swap, 2 always front. The ISP calls its clockwise triangles
     * front, and without pretransform the TA's winding is swapped for a
     * non-flipped target, so GL's default (counter-clockwise front) is
     * clockwise there and the op is "keep". */
    let rig = Rig::new();
    let mut ffs = *rig.ffs;
    ffs.fs_front_face_off1 = 4; /* the op goes to sh3 */
    let base = rig.draw(3);

    for (prim, front_cw, flip_y, want) in [
        (GLES_PRIM_TRIANGLES, false, false, 0u32),
        (GLES_PRIM_TRIANGLES, true, false, 1),
        (GLES_PRIM_TRIANGLES, false, true, 1),
        (GLES_PRIM_TRIANGLES, true, true, 0),
        (GLES_PRIM_POINTS, false, false, 2),
        (GLES_PRIM_LINES, true, false, 2),
    ] {
        rig.reset_records();
        let mut d = base;
        d.fs = &ffs;
        d.prim = prim;
        d.front_cw = front_cw;
        d.flip_y = flip_y;
        assert_eq!(draw(&d), 0, "prim {prim} front_cw={front_cw} flip_y={flip_y}");
        let kicks = rig.dma_kicks();
        let k = kicks.last().expect("a common-store DMA program");
        assert_eq!(k.len(), 1, "one kick: the front-face op ({k:?})");
        assert_eq!((k[0].1, k[0].2), (1, 3), "one dword into sh3");
        assert_eq!(rig.gpu_u32(k[0].0), want, "prim {prim} front_cw={front_cw} flip_y={flip_y}");
    }
}

#[test]
fn a_fragment_shader_that_ignores_gl_frontfacing_uploads_no_front_face_op() {
    let rig = Rig::new();
    let d = rig.draw(3);

    assert_eq!(d.fs_uniform_dwords, 0);
    assert_eq!(draw(&d), 0);
    assert!(rig.dma_kicks().is_empty(), "no shared register to fill");
}

/* ---- gl_FragCoord's y pair, and the common-store DMA kick count ------------ */

#[test]
fn gl_fragcoords_pair_follows_the_targets_flip() {
    /* The online compiler's program computes y' = y * scale + offset from
     * the pair at fragcoord_ytf_off1 - 1: (-1, height) on a target stored
     * top-down, (1, 0) on any other. */
    let rig = Rig::new();
    let mut ffs = *rig.ffs;
    ffs.fragcoord_ytf_off1 = 3; /* the pair goes to sh2..3 */
    let base = rig.draw(3);

    for (flip_y, want) in [(false, (1.0f32, 0.0f32)), (true, (-1.0, 48.0))] {
        rig.reset_records();
        let mut d = base;
        d.fs = &ffs;
        d.flip_y = flip_y;
        d.target_h = 48;
        assert_eq!(draw(&d), 0, "flip_y={flip_y}");
        let kicks = rig.dma_kicks();
        let k = kicks.last().expect("a common-store DMA program");
        assert_eq!(k.len(), 1, "one kick: the pair ({k:?})");
        assert_eq!((k[0].1, k[0].2), (2, 2), "two dwords into sh2");
        let got = (f32::from_bits(rig.gpu_u32(k[0].0)), f32::from_bits(rig.gpu_u32(k[0].0 + 4)));
        assert_eq!(got, want, "flip_y={flip_y}");
    }
    /* none when the record names no pair (every table program) */
    rig.reset_records();
    assert_eq!(draw(&base), 0);
    assert!(rig.dma_kicks().is_empty(), "no pair to write");
}

#[test]
fn a_draw_that_needs_six_common_store_kicks_gets_all_six() {
    /* Descriptors, uniforms, the control word, the front-face op, the y
     * pair and the tile-buffer addresses: six kicks. With four the last two
     * were dropped without a word, and the shader read registers nobody
     * wrote. */
    let rig = Rig::new();
    let mut ffs = *rig.ffs;
    ffs.uniform_dwords = 4;
    ffs.fragcoord_ytf_off1 = 25; /* sh24..25 */
    ffs.meta_off = 26;
    ffs.fs_front_face_off1 = 28; /* sh27 */
    ffs.num_outputs = 3;
    ffs.num_tile_buffers = 1;
    ffs.tile_buffer_sh = 40;
    let block = [0u32; 4];
    let mut d = rig.draw(3);
    d.fs = &ffs;
    d.fs_uniform_dwords = 4;
    d.fs_uniform_cpu = block.as_ptr() as *const c_void;
    d.textures[0] = GlesTextureBind {
        unit: 0,
        base_gpu: HEAP_GENERAL_BASE + 0x100_0000,
        width: 4,
        height: 4,
        stride_texels: 4,
        mip_levels: 1,
        ..GlesTextureBind::ZERO
    };
    d.num_textures = 1;
    d.target_format = GLES_SURF_RGBA16F;
    d.num_targets = 3;
    for i in 0..3u64 {
        d.targets[i as usize] = GlesDrawTarget {
            gpu: HEAP_GENERAL_BASE + 0x2000_0000 + i * 0x10_0000,
            w: 64,
            h: 64,
            format: GLES_SURF_RGBA16F,
            out_shift: 0,
        };
    }
    d.target_gpu = d.targets[0].gpu;

    assert_eq!(draw(&d), 0);
    let kicks = rig.dma_kicks();
    let k = kicks.last().expect("a common-store DMA program");
    let dests: Vec<(u32, u32)> = k.iter().map(|k| (k.2, k.1)).collect();
    assert_eq!(dests, [(0, 20), (20, 4), (26, 1), (27, 1), (24, 2), (40, 2)], "every kick, in order");
    assert!(!rig.logs().iter().any(|l| l.contains("common-store DMA kicks")), "{:?}", rig.logs());
}

#[test]
fn a_kick_past_the_dma_program_is_refused_not_dropped() {
    /* No draw reaches eight kicks today, so the refusal is checked where it
     * is decided: the ninth push says no, and the draw that got that answer
     * fails with -E2BIG and one log line, however often it happens. */
    let rig = Rig::new();
    let mut kicks = [PvrPdsDmaKick::ZERO; PVR_PDS_DMA_MAX_KICKS as usize];
    let mut n = 0usize;
    for i in 0..PVR_PDS_DMA_MAX_KICKS {
        assert!(dma_push(&mut kicks, &mut n, PvrPdsDmaKick { address: 0, dwords: 1, dest_offset: i }));
    }
    assert!(!dma_push(&mut kicks, &mut n, PvrPdsDmaKick { address: 0, dwords: 1, dest_offset: 99 }));
    assert_eq!(n, PVR_PDS_DMA_MAX_KICKS as usize);
    assert_eq!(dma_kicks_full(rig.b()), -E2BIG);
    assert_eq!(dma_kicks_full(rig.b()), -E2BIG);
    let said = rig.logs().iter().filter(|l| l.contains("common-store DMA kicks; refused")).count();
    assert_eq!(said, 1, "{:?}", rig.logs());
}

/* ---- diagnostics (upstream 43efb73, 0fa1a7c, a3b7374) ------------------------ */

#[test]
fn the_workload_counters_add_up_the_draws_and_tiles_of_every_kick() {
    let rig = Rig::new();
    let d = rig.draw(3);
    let (mut draws, mut tiles, mut kicks, mut waits) = (0u32, 0u32, 0u32, 0u32);

    // SAFETY: the pointers are writable.
    unsafe {
        pvr_backend_workload(&mut draws, &mut tiles);
        pvr_backend_counters(&mut kicks, &mut waits);
    }
    let (draws0, tiles0, kicks0) = (draws, tiles, kicks);
    assert_eq!(draw(&d), 0);
    /* the second draw clears nothing: a clear after a draw would be a
     * clear quad, a third object of the frame (`clear_joins_frame`) */
    assert_eq!(draw(&GlesDraw { do_clear: false, ..d }), 0);
    assert_eq!(pvr_backend_flush(), 0);
    // SAFETY: as above.
    unsafe {
        pvr_backend_workload(&mut draws, &mut tiles);
        pvr_backend_counters(&mut kicks, &mut waits);
    }
    /* the two draws, and the 64x64 target's 4 x 4 tiles of 16x16 pixels
     * once per kick */
    assert_eq!(draws - draws0, 2);
    assert_eq!(tiles - tiles0, 16 * (kicks - kicks0));
    assert!(kicks > kicks0);
    // SAFETY: null is ignored.
    unsafe { pvr_backend_workload(core::ptr::null_mut(), core::ptr::null_mut()) };
}

#[cfg(feature = "test-knobs")]
#[test]
fn the_per_draw_debug_dump_has_a_budget_of_draws_from_when_it_is_switched_on() {
    /* upstream a3b7374: ~30 console lines a draw would flood a running app */
    let rig = Rig::new();
    let d = rig.draw(3);
    /* logs() drains the recorder: every call counts the lines since the last */
    let dumps = |r: &Rig| r.logs().iter().filter(|l| l.starts_with("pvr_backend: draw ")).count();

    assert_eq!(draw(&d), 0);
    assert_eq!(dumps(&rig), 0, "the dump is off");
    pvr_backend_set_option(PVR_BACKEND_OPT_DEBUG, 1);
    assert_eq!(rig.b().dbg_draws_left, DBG_DRAW_BUDGET);
    for _ in 0..DBG_DRAW_BUDGET {
        assert_eq!(draw(&d), 0);
    }
    assert_eq!(dumps(&rig), DBG_DRAW_BUDGET as usize, "every draw of the budget is dumped");
    assert_eq!(rig.b().dbg_draws_left, 0);
    assert_eq!(draw(&d), 0);
    assert_eq!(dumps(&rig), 0, "the next draw is not dumped");
    pvr_backend_set_option(PVR_BACKEND_OPT_DEBUG, 0);
}

#[cfg(feature = "test-knobs")]
#[test]
fn a_dump_switched_on_before_the_backend_starts_keeps_its_budget() {
    /* gl_test and the harness set the option before the first GL call; the
     * C zeroes the budget in pvr_backend_init() and prints nothing. */
    let rig = Rig::new();
    pvr_backend_set_option(PVR_BACKEND_OPT_DEBUG, 1);
    pvr_backend_shutdown();
    assert_eq!(pvr_backend_init(), 0);
    assert_eq!(rig.b().dbg_draws_left, DBG_DRAW_BUDGET, "init keeps the budget the option handed out");
    let d = rig.draw(3);
    assert_eq!(draw(&d), 0);
    assert!(rig.logs().iter().any(|l| l.starts_with("pvr_backend: draw ")), "the draw is dumped");
    pvr_backend_set_option(PVR_BACKEND_OPT_DEBUG, 0);
}

#[cfg(feature = "test-knobs")]
#[test]
fn the_per_draw_debug_line_names_each_shaders_usc_size() {
    /* upstream 0fa1a7c: usc_dw identifies the shader in the offline table */
    let rig = Rig::new();
    let mut fvs = *rig.fvs;
    let mut ffs = *rig.ffs;
    let (vs_usc, fs_usc) = ([0u32; 7], [0u32; 9]);

    fvs.usc = vs_usc.as_ptr();
    fvs.usc_dw = vs_usc.len() as u32;
    ffs.usc = fs_usc.as_ptr();
    ffs.usc_dw = fs_usc.len() as u32;
    let mut d = rig.draw(3);
    d.vs = &fvs;
    d.fs = &ffs;
    pvr_backend_set_option(PVR_BACKEND_OPT_DEBUG, 1);
    assert_eq!(draw(&d), 0);
    pvr_backend_set_option(PVR_BACKEND_OPT_DEBUG, 0);
    let logs = rig.logs();
    let line = logs.iter().find(|l| l.starts_with("pvr_backend: draw ")).expect("the per-draw line");
    assert!(line.contains("vs usc off 0x100000 dw 7 temps 2"), "{line}");
    assert!(line.contains("fs usc off 0x200000 dw 9 temps 3"), "{line}");
}

/// PVR_BACKEND_OPT_IF_LOWERING reaches the compiler's switch
/// (`shaderc::if_lowering`) with its three values; any other value is the
/// default, and the rig's reset (every option 0) puts the default back.
#[test]
fn the_if_lowering_option_sets_the_compilers_switch() {
    use crate::shaderc::{if_lowering, IfLowering};
    let _rig = Rig::new();
    for (v, want) in [
        (PVR_IF_LOWERING_BRANCH, IfLowering::Branch),
        (PVR_IF_LOWERING_PREDICATE, IfLowering::Predicate),
        (7, IfLowering::Default),
        (PVR_IF_LOWERING_BRANCH, IfLowering::Branch),
        (PVR_IF_LOWERING_DEFAULT, IfLowering::Default),
    ] {
        pvr_backend_set_option(PVR_BACKEND_OPT_IF_LOWERING, v);
        assert_eq!(if_lowering(), want, "value {v}");
    }
}

/// The `if` lowering switch is the compiler's state: a compile reads it
/// under the compiler's lock (`store::test_lock`), and a test that sets it
/// and then compiles holds that lock across the sequence
/// (`the_if_lowering_switch_keys_the_record_and_its_variants_keep_it`).
/// A rig puts every option, the switch included, back to 0, so a rig
/// started on another thread must wait for such a sequence to end. It
/// did not: the rig held only the GL lock (`TestGl`), reset the switch
/// between two compiles of that test, and the second compile came back
/// with the default record ("the same switch, the same record", once in a
/// whole gate run). Here the window is held open on purpose: with the
/// compiler's lock held and the switch on `Branch`, a rig on another
/// thread must not get through `Rig::new` while we wait for it.
///
/// Revert check: a rig without the compiler's lock finishes at once, and
/// the switch reads `Default`.
#[test]
#[cfg(feature = "shaderc-online")]
fn a_rig_waits_for_a_compile_sequence_that_set_the_if_lowering_switch() {
    use crate::shaderc::online::store;
    use crate::shaderc::{if_lowering, set_if_lowering, IfLowering};
    let serial = store::test_lock();
    set_if_lowering(IfLowering::Branch.as_u32());
    let (tx, rx) = std::sync::mpsc::channel();
    let rig = std::thread::spawn(move || {
        let _rig = Rig::new();
        tx.send(()).unwrap();
    });
    /* a rig that does not wait finishes in milliseconds when it runs alone */
    let got_through = rx.recv_timeout(std::time::Duration::from_millis(500)).is_ok();
    let seen = if_lowering();
    set_if_lowering(IfLowering::Default.as_u32());
    drop(serial);
    rig.join().unwrap();
    assert_eq!(seen, IfLowering::Branch, "a rig on another thread reset the switch under the sequence");
    assert!(!got_through, "a rig got through while a compile sequence held the compiler's lock");
}

/// PVR_BACKEND_OPT_FS_TEMPS_MIN raises the temporaries the fragment kick
/// declares to at least its value, capped at FS_TEMPS_MIN_CAP, and leaves a
/// larger count alone; 0 declares the shader's own count.
#[test]
fn the_fs_temps_floor_raises_only_the_kick_allocation() {
    let rig = Rig::new();
    let declared = |floor: u32| {
        pvr_backend_set_option(PVR_BACKEND_OPT_FS_TEMPS_MIN, floor);
        /* each draw in a frame of its own: a clear after a draw joins its
         * frame as a quad (`clear_joins_frame`) */
        assert_eq!(pvr_backend_flush(), 0);
        with_platform(|p| p.kick_usc_temps.clear());
        assert_eq!(draw(&rig.draw(3)), 0);
        pvr_backend_set_option(PVR_BACKEND_OPT_FS_TEMPS_MIN, 0);
        let off = heap_off_of(rig.draw(3).fs_usc_gpu) as u64;
        with_platform(|p| p.kick_usc_temps.iter().filter(|k| k.0 == off).map(|k| k.1).collect::<Vec<u32>>())
    };
    assert_eq!(declared(0), [3], "the shader's own 3 temps (the rig's fs)");
    assert_eq!(declared(2), [3], "a floor below the shader's count changes nothing");
    assert_eq!(declared(30), [30]);
    assert_eq!(declared(1000), [FS_TEMPS_MIN_CAP], "capped");
}

/// A shader that declares more temporaries than a DOUTU word can hold is
/// refused by the PDS generator; the draw is refused by name instead of
/// uploading the empty program the generator left behind.
#[test]
fn a_shader_past_the_doutu_temps_bound_is_refused_by_name() {
    let mut rig = Rig::new();
    rig.ffs.temps = PVR_PDS_DOUTU_MAX_TEMPS as u16;
    assert_eq!(draw(&rig.draw(3)), 0, "the bound itself fits: {:?}", rig.logs());

    rig.ffs.temps = PVR_PDS_DOUTU_MAX_TEMPS as u16 + 1;
    assert_eq!(draw(&rig.draw(3)), -EINVAL);
    let want = "yakogl/pvr: draw refused: the fragment kick program was refused (253 temps, max 252)";
    assert!(rig.logs().iter().any(|l| l.contains(want)), "{want} not in {:?}", rig.logs());

    rig.ffs.temps = 3;
    rig.fvs.temps = PVR_PDS_DOUTU_MAX_TEMPS as u16 + 1;
    assert_eq!(draw(&rig.draw(3)), -EINVAL);
    let want = "yakogl/pvr: draw refused: the vertex fetch program was refused (1 streams, 253 temps)";
    assert!(rig.logs().iter().any(|l| l.contains(want)), "{want} not in {:?}", rig.logs());
}

/* ---- the sync to upstream e6c449c ------------------------------------------ */

#[cfg(feature = "test-knobs")]
#[test]
fn a_frame_past_the_primitive_budget_is_split_into_kicks() {
    /* upstream 47a31c6: the parameter buffer the firmware fills while tiling
     * is finite, so the host splits the frame itself. */
    let rig = Rig::new();
    let before = overhead();
    pvr_backend_set_option(PVR_BACKEND_OPT_PRIM_BUDGET, 4);
    let d = rig.draw(9); /* three triangles */

    assert_eq!(draw(&d), 0);
    assert_eq!(rig.b().prims, 3);
    let mut d2 = rig.draw(9);
    d2.do_clear = false;
    assert_eq!(draw(&d2), 0, "the second draw does not fit the budget: the frame is flushed");
    assert_eq!(rig.kicks().len(), 1, "the first three triangles went out");
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.kicks().len(), 2);
    assert_eq!(overhead().1 - before.1, 1, "one split");
    pvr_backend_set_option(PVR_BACKEND_OPT_PRIM_BUDGET, 0);
}

/// Without the `test-knobs` feature a test-knob option changes nothing:
/// the primitive budget set to 4 does not split three triangles and three
/// more, as it does in the test above. A product image cannot reach a test
/// knob through `pvr_backend_set_option`.
#[cfg(not(feature = "test-knobs"))]
#[test]
fn a_test_knob_option_is_inert_without_the_feature() {
    let rig = Rig::new();
    let before = overhead();
    pvr_backend_set_option(PVR_BACKEND_OPT_PRIM_BUDGET, 4);
    assert_eq!(rig.b().opt[PVR_BACKEND_OPT_PRIM_BUDGET as usize], 0, "not stored");
    assert_eq!(draw(&rig.draw(9)), 0);
    let mut d2 = rig.draw(9);
    d2.do_clear = false;
    assert_eq!(draw(&d2), 0);
    assert!(rig.kicks().is_empty(), "no split: the frame is still open");
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.kicks().len(), 1);
    assert_eq!(overhead().1 - before.1, 0, "no split");
}

#[cfg(feature = "test-knobs")]
#[test]
fn an_instanced_draw_past_the_budget_is_split_by_instances() {
    let rig = Rig::new();
    pvr_backend_set_option(PVR_BACKEND_OPT_PRIM_BUDGET, 2);
    let mut d = rig.draw(3); /* one triangle per instance */
    d.instance_count = 4;
    d.attribs[1] = GlesAttrib {
        components: 4,
        stride: 32,
        offset: 64,
        buffer_gpu: HEAP_GENERAL_BASE + 0x1000_0000,
        per_instance: 1,
        ..GlesAttrib::ZERO
    };
    d.num_attribs = 2;

    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    /* two chunks of two instances, one kick each */
    let il = rig.index_lists();
    /* the frame the second chunk opens starts with a colour-load quad
     * (instances 0), which is not part of the split */
    assert_eq!(il.iter().map(|l| l.3).filter(|&n| n != 0).collect::<Vec<_>>(), [2, 2], "instances per chunk");
    assert_eq!(rig.kicks().len(), 2);
    /* the per-instance stream of the second chunk starts at instance 2 */
    let streams = rig.streams();
    let per_inst: Vec<u64> =
        streams.iter().filter_map(|ss| ss.iter().find(|s| s.per_instance != 0).map(|s| s.address)).collect();
    assert_eq!(per_inst, [HEAP_GENERAL_BASE + 0x1000_0040, HEAP_GENERAL_BASE + 0x1000_0040 + 64]);
    pvr_backend_set_option(PVR_BACKEND_OPT_PRIM_BUDGET, 0);
}

/// A draw that reads gl_InstanceID past the budget is split by instances
/// too: each chunk's first instance is the vertex fetch's base (Mesa's
/// instance_id_modifier), so the ID does not restart at 0 in every chunk
/// (upstream 575288b kept such a draw whole). The PDS adds the base before
/// the per-instance DMAs as well, so the chunk's per-instance stream is not
/// advanced again.
#[cfg(feature = "test-knobs")]
#[test]
fn a_draw_that_reads_gl_instance_id_is_split_with_each_chunk_as_the_base() {
    let rig = Rig::new();
    let mut fvs = *rig.fvs;
    fvs.vs_instance_id_reg1 = 3;
    pvr_backend_set_option(PVR_BACKEND_OPT_PRIM_BUDGET, 2);
    let mut d = rig.draw(3);
    d.vs = &fvs;
    d.instance_count = 4;
    d.attribs[1] = GlesAttrib {
        components: 4,
        stride: 32,
        offset: 64,
        buffer_gpu: HEAP_GENERAL_BASE + 0x1000_0000,
        per_instance: 1,
        ..GlesAttrib::ZERO
    };
    d.num_attribs = 2;

    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    let il = rig.index_lists();
    assert_eq!(il.iter().map(|l| l.3).filter(|&n| n != 0).collect::<Vec<_>>(), [2, 2], "instances per chunk");
    let bases: Vec<(u32, u32)> = rig.vbases().into_iter().filter(|b| b.0 != PVR_PDS_NO_ID_REG).collect();
    assert_eq!(bases, [(2, 0), (2, 2)], "instance id register 2, bases 0 and 2");
    let per_inst: Vec<u64> =
        rig.streams().iter().filter_map(|ss| ss.iter().find(|s| s.per_instance != 0).map(|s| s.address)).collect();
    assert_eq!(
        per_inst,
        [HEAP_GENERAL_BASE + 0x1000_0040; 2],
        "the base moves the per-instance fetch, not the address"
    );
    pvr_backend_set_option(PVR_BACKEND_OPT_PRIM_BUDGET, 0);
}

/// One instance of an instanced draw the GL core draws instance by instance
/// (GlesDraw::instance_id, a divisor past 1) whose program reads
/// gl_InstanceID is drawn with the instance as the vertex fetch's base
/// (docs/notes/instanceid-per-draw.md, fix P1). Revert check: with the old
/// refusal instances 1..3 return -EINVAL.
#[test]
fn an_instance_drawn_on_its_own_that_reads_gl_instance_id_starts_at_its_instance() {
    let rig = Rig::new();
    let mut fvs = *rig.fvs;
    fvs.vs_instance_id_reg1 = 3;
    for id in 0..4u32 {
        let mut d = rig.draw(3);
        d.vs = &fvs;
        d.instance_id = id;
        d.do_clear = id == 0;
        assert_eq!(draw(&d), 0, "reads gl_InstanceID, instance {id}");
    }
    let mut e = rig.draw(3);
    e.do_clear = false;
    e.instance_id = 2;
    assert_eq!(draw(&e), 0, "does not read gl_InstanceID");
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(
        rig.vbases(),
        [(2, 0), (2, 1), (2, 2), (2, 3), (PVR_PDS_NO_ID_REG, 2)],
        "the instance id register and each draw's base"
    );
}

/// A draw whose list starts past draw buffer 0: `shift` leading GL_NONE
/// draw buffers (`targets[0].out_shift`), then RGBA8 targets at the 64x64
/// addresses `gpus` (0: a GL_NONE slot), the first the rig's target.
fn shifted_draw(rig: &Rig, shift: u8, gpus: &[u64]) -> GlesDraw {
    let mut d = rig.draw(3);
    d.clear_rgba = [1.0, 0.5, 0.25, 1.0];
    d.target_gpu = gpus[0];
    d.num_targets = gpus.len() as u8;
    for (i, &gpu) in gpus.iter().enumerate() {
        d.targets[i] = if gpu == 0 {
            GlesDrawTarget::ZERO
        } else {
            GlesDrawTarget { gpu, w: 64, h: 64, format: GLES_SURF_RGBA8888, out_shift: 0 }
        };
    }
    d.targets[0].out_shift = shift;
    d
}

/// The (source_pos, mrt_index) of the first `n` emits of the last
/// end-of-tile program built.
fn last_emit_sources(rig: &Rig, n: usize) -> Vec<(u32, u32)> {
    let emits = rig.eot_emits();
    let e = emits.last().expect("an end-of-tile program");
    e.chunks(2).take(n).map(|p| ((p[1] >> 14) & 3, (p[1] >> 16) & 7)).collect()
}

/// glDrawBuffers({GL_NONE, GL_COLOR_ATTACHMENT1}) (review R-09): the GL
/// core's list starts at attachment 1 (`out_shift` 1), target 0 takes
/// fragment output 1, which the program writes at register 1. The frame
/// keeps the shift: the end-of-tile emit reads target 0 from register 1,
/// and the background clear is the two-dword one with the clear colour at
/// register 1 (register 0, the dropped draw buffer's, starts from 0).
/// Revert check: with the refusal back the draw answers -ENOTSUP; with the
/// walk from register 0 the emit's source_pos is 0.
#[test]
fn a_list_that_starts_at_attachment_1_is_emitted_from_register_1() {
    let rig = Rig::new();
    let a = HEAP_GENERAL_BASE + 0x2000_0000;
    let d = shifted_draw(&rig, 1, &[a]);
    assert_eq!(draw(&d), 0, "{:?}", rig.logs());
    let b = rig.b();
    assert_eq!(frame_out_base(b), 1);
    assert_eq!(attachment_out_reg(b, 0), Some(1));
    assert_eq!(mrt_clear_dwords(b), 2, "the background clear writes registers 0 and 1");
    let packed = pack_rgba8(&d.clear_rgba);
    assert_eq!(mrt_clear_registers(b), [0, packed, 0, 0], "the colour at register 1");
    let two = b.bg_kick2_off;
    let (k, col, one) = background_clear(&rig);
    assert_eq!(col, [0, packed, 0, 0]);
    assert_eq!(k.frag.usc_clear_register, [0, packed, 0, 0]);
    assert!(!one && (k.frag.pds_bgnd[0] & 0xffff_ffff) as u32 == two, "the two-dword kick program");
    assert_eq!(k.frag.num_rt, 1, "one target stored");
    let emits = rig.eot_emits();
    let e = emits.last().expect("an end-of-tile program");
    assert_eq!(e[..2], pbe_emit_words(a, GLES_SURF_RGBA8888, 1, 0), "target 0 from register 1");
    assert!(!rig.logs().iter().any(|l| l.contains("refused")), "{:?}", rig.logs());
}

/// Shifted lists on a three-pair and a four-pair backend: target k is
/// emitted from register shift + k (a GL_NONE slot inside the list keeps
/// its register and is not stored), and the background clear writes the
/// registers up to the last one. {NONE, ATT1, ATT2} is two targets from 1;
/// at four draw targets {NONE, ATT1, NONE, ATT3} is targets 1 and 3, and
/// {NONE, NONE, NONE, ATT3} one target from register 3, the four-dword
/// background clear.
#[test]
fn shifted_lists_are_emitted_from_the_registers_of_their_outputs() {
    let (a, b2, c) =
        (HEAP_GENERAL_BASE + 0x2000_0000, HEAP_GENERAL_BASE + 0x2100_0000, HEAP_GENERAL_BASE + 0x2200_0000);
    for four in [false, true] {
        let rig = Rig::new();
        if four {
            rig.gl.backend_draws_targets(4);
            restart_with_arenas(4, 1024, 768);
        }
        /* (shift, target addresses, (source_pos, mrt_index) each, background clear dwords) */
        type List<'a> = (u8, &'a [u64], &'a [(u32, u32)], u32);
        let lists: &[List] = if four {
            &[(1, &[a, 0, c], &[(1, 0), (3, 1)], 4), (3, &[c], &[(3, 0)], 4), (2, &[a, b2], &[(2, 0), (3, 1)], 4)]
        } else {
            &[(1, &[a, b2], &[(1, 0), (2, 1)], 3), (2, &[a], &[(2, 0)], 3)]
        };
        for &(shift, gpus, sources, dwords) in lists {
            let what = format!("four {four}, shift {shift}, {} slots", gpus.len());
            let d = shifted_draw(&rig, shift, gpus);
            assert_eq!(draw(&d), 0, "{what}: {:?}", rig.logs());
            assert_eq!(mrt_clear_dwords(rig.b()), dwords, "{what}: the background clear's dwords");
            assert_eq!(pvr_backend_flush(), 0);
            let (k, _) = *rig.kicks().last().expect("a kick");
            assert_eq!(k.frag.num_rt as usize, sources.len(), "{what}: the stored targets");
            assert_eq!(last_emit_sources(&rig, sources.len()), sources, "{what}: (source_pos, mrt_index)");
            let regs: Vec<u32> = (0..gpus.len()).filter_map(|k| draw_target_out_reg(&d, k)).collect();
            assert_eq!(regs, sources.iter().map(|s| s.0).collect::<Vec<_>>(), "{what}: draw_target_out_reg");
        }
        assert!(!rig.logs().iter().any(|l| l.contains("refused")), "{:?}", rig.logs());
    }
}

/// A shifted frame that keeps its colour loads attachment 0 into the
/// register it is emitted from: the frame load's program with its output
/// write moved to register `shift` ([`fbload_program_at`]). A draw into the
/// same target with another shift is another frame (its outputs are in
/// other registers).
#[test]
fn a_shifted_frame_loads_attachment_0_at_its_register_and_a_new_shift_is_a_new_frame() {
    let rig = Rig::new();
    let a = HEAP_GENERAL_BASE + 0x2000_0000;
    let mut d = shifted_draw(&rig, 2, &[a]);
    d.do_clear = false;
    assert_eq!(draw(&d), 0, "{:?}", rig.logs());
    let b = rig.b();
    assert!(b.frame_loads_color, "the frame keeps its colour");
    let l = rig.fbload().loads[0];
    assert_eq!(l.out_reg, 2, "the load writes register 2");
    assert_eq!(l.fs_usc_gpu, b.fbload_fs_at[0][1].gpu, "the RGBA8 load moved to register 2");
    assert_ne!(l.fs_usc_gpu, 0);
    let n = rig.kicks().len();
    let mut e = d;
    e.targets[0].out_shift = 0;
    assert_eq!(draw(&e), 0);
    assert_eq!(rig.kicks().len(), n + 1, "the shift changed: the shifted frame was kicked");
    assert_eq!(frame_out_base(rig.b()), 0);
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(last_emit_sources(&rig, 1), [(0, 0)], "unshifted: from register 0");
}

/// A scissored clear of a shifted list is attachment 0's clear quad, whose
/// program writes the register the target is emitted from (the
/// clear-attach program moved there, [`clear_program_at`]). The masked
/// clear programs write register 0 and are not moved: a clear under a
/// colour mask that keeps some channels is refused by name.
#[test]
fn a_scissored_clear_of_a_shifted_list_writes_its_register() {
    let rig = Rig::new();
    let a = HEAP_GENERAL_BASE + 0x2000_0000;
    let mut d = shifted_draw(&rig, 1, &[a]);
    d.index_count = 0;
    d.clear_quad = true;
    d.scissor = true;
    d.scissor_rect = [0, 0, 16, 16];
    forget_frame_programs();
    assert_eq!(draw(&d), 0, "{:?}", rig.logs());
    let moved = rig.b().clear_fs_at[0][0].gpu;
    assert_ne!(moved, 0, "the one-dword clear program moved to register 1");
    assert!(frame_programs().contains(&(heap_off_of(moved) as u64)), "the quad runs it: {:?}", frame_programs());
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(last_emit_sources(&rig, 1), [(1, 0)]);
    assert!(!rig.logs().iter().any(|l| l.contains("refused") || l.contains("not cleared")), "{:?}", rig.logs());

    d.clear_color_mask = 0b0111;
    assert_eq!(draw(&d), -util::ENOTSUP);
    assert!(rig.logs().iter().any(|l| l.contains("draw buffer 0 GL_NONE")), "{:?}", rig.logs());
}

/// A shifted list the register walk from `shift` does not hold is still
/// refused by name with -ENOTSUP (GL_INVALID_OPERATION), once: a target
/// that is not one 8-bit output register (RGBA16F: its program does not
/// place output n at register n), a multisampled one, and a list past the
/// pixel's four registers. Unshifted, the same draws go in.
#[test]
fn a_shifted_list_the_walk_does_not_hold_is_refused_by_name() {
    let rig = Rig::new();
    let a = HEAP_GENERAL_BASE + 0x2000_0000;
    let mut f16 = shifted_draw(&rig, 1, &[a]);
    f16.target_format = GLES_SURF_RGBA16F;
    f16.targets[0].format = GLES_SURF_RGBA16F;
    let mut ms = shifted_draw(&rig, 1, &[a]);
    ms.samples = 4;
    let past = shifted_draw(&rig, 3, &[a, a + 0x10_0000]);
    for d in [f16, ms, past] {
        assert!(!shifted_list_drawn(&d, rig.b().eot_pairs));
        assert_eq!(draw(&d), -util::ENOTSUP);
        assert_eq!(draw(&d), -util::ENOTSUP);
    }
    let named = rig.logs().iter().filter(|l| l.contains("draw buffer 0 is GL_NONE")).count();
    assert_eq!(named, 1, "one line: {:?}", rig.logs());
    f16.targets[0].out_shift = 0;
    assert_eq!(draw(&f16), 0, "unshifted: drawn");
    assert_eq!(pvr_backend_flush(), 0);
}

#[test]
fn a_per_instance_offset_that_would_wrap_empties_the_attribute() {
    /* the C wraps `first * stride` and hands the GPU a wild address */
    let mut d = GlesDraw::ZERO;
    d.num_attribs = 2;
    d.attribs[0] = GlesAttrib { components: 4, stride: 16, offset: 32, per_instance: 0, ..GlesAttrib::ZERO };
    d.attribs[1] = GlesAttrib { components: 4, stride: u32::MAX, offset: 32, per_instance: 1, ..GlesAttrib::ZERO };
    attribs_advance_instances(&mut d, 3);
    assert_eq!(d.attribs[0].offset, 32, "a per-vertex attribute is left alone");
    assert_eq!(d.attribs[1].offset, u32::MAX, "an offset that cannot be computed reads nothing");
    assert_eq!(d.attribs[1].cpu_bytes, 0);
}

#[test]
fn four_kicks_may_be_in_flight() {
    /* upstream 11a728d: one set of per-kick resources each. */
    let rig = Rig::new();

    for i in 0..5u32 {
        let mut d = rig.draw(3);
        d.target_gpu = HEAP_GENERAL_BASE + 0x2000_0000 + i as u64 * 0x10_0000;
        assert_eq!(draw(&d), 0);
        assert_eq!(pvr_backend_flush(), 0);
        assert_eq!(rig.b().cur, (i as usize + 1) % 4, "the sets rotate through all four");
    }
    /* a swap waits for everything but the most recent kick, by fence */
    assert_eq!(pvr_backend_finish_previous(), 0);
}

/// Two frames of two kicks each, as an application with two contexts
/// submits them (a page drawn into a texture by one, the window drawn by the
/// other, then the swap's flush): `pvr_backend_wait_kick` for the last kick
/// of the first frame waits for that fence alone, and both kicks of the
/// second frame keep running. The swap of a pipelined or double-buffered
/// window waits so for its previous frame (`eglSwapBuffers`); "every kick
/// but the last" (`pvr_backend_finish_previous`) would wait for the second
/// frame's own first kick. Revert check: with `pvr_backend_wait_kick` as
/// `pvr_backend_finish`, the wait is for fence 4 and the frame's kicks are
/// complete.
#[test]
fn wait_kick_waits_for_the_previous_frames_last_kick_and_not_the_frames_own() {
    let rig = Rig::new();
    with_platform(|p| p.hold_completion = true);
    let mut frames = Vec::new();
    for _ in 0..2 {
        let first = pvr_backend_kick_id();
        for _ in 0..2 {
            assert_eq!(draw(&rig.draw(3)), 0);
            assert_eq!(pvr_backend_flush(), 0);
        }
        frames.push((first, pvr_backend_kick_id() - 1));
    }
    assert_eq!(frames, [(1, 2), (3, 4)]);
    assert_eq!(pvr_backend_wait_kick(frames[0].1), 0);
    assert_eq!(with_platform(|p| p.waits.clone()), [2], "the previous frame's last kick, alone");
    assert!(!pvr_backend_kick_pending(1) && !pvr_backend_kick_pending(2));
    assert!(pvr_backend_kick_pending(3), "the frame's own first kick keeps running");
    assert!(pvr_backend_kick_pending(4));
    /* a kick already complete: no wait */
    assert_eq!(pvr_backend_wait_kick(1), 0);
    assert_eq!(pvr_backend_wait_kick(0), 0, "kick 0 is no kick");
    assert_eq!(with_platform(|p| p.waits.len()), 1);
    /* the kick being recorded is submitted, then waited for */
    assert_eq!(draw(&rig.draw(3)), 0);
    assert_eq!(pvr_backend_wait_kick(5), 0);
    assert_eq!(rig.kicks().len(), 5, "the open frame was submitted");
    assert_eq!(with_platform(|p| p.waits.clone()), [2, 5]);
    assert!(!pvr_backend_kick_pending(5));
    assert_eq!(pvr_backend_finish(), 0);
}

/// Across the wrap of the u32 a kick id still names the right fence. Fences
/// 0xffff_ffff, 0x1_0000_0000 and 0x1_0000_0001 are kicks u32::MAX, 2 and 3
/// (`kick_order`: 0 is no kick, 1 the first alone); a wait for u32::MAX
/// waits for fence 0xffff_ffff and leaves the two after it running. Revert
/// check: with the fence taken as `i64::from(kick_id)`, the wait for kick 3
/// names fence 3, complete long ago, and waits for nothing.
#[test]
fn wait_kick_finds_the_fence_across_the_wrap_of_the_kick_ids() {
    let rig = Rig::new();
    with_platform(|p| {
        p.hold_completion = true;
        p.fence = i64::from(u32::MAX) - 1;
        p.completed_to = p.fence;
    });
    for _ in 0..3 {
        assert_eq!(draw(&rig.draw(3)), 0);
        assert_eq!(pvr_backend_flush(), 0);
    }
    assert_eq!(pvr_backend_kick_id(), 4, "the next kick: fence 0x1_0000_0002");
    assert_eq!(pvr_backend_wait_kick(u32::MAX), 0);
    assert_eq!(with_platform(|p| p.waits.clone()), [0xffff_ffff]);
    assert_eq!(pvr_backend_wait_kick(3), 0);
    assert_eq!(with_platform(|p| p.waits.clone()), [0xffff_ffff, 0x1_0000_0001]);
    assert_eq!(pvr_backend_finish(), 0);
}

/// The driver counts kicks in 32 bits and leaves 0 out: what names a kick to
/// it, a kick's `geom_after` and the OSAL's tag of a free, is its own number.
#[test]
fn a_kick_is_named_to_the_driver_by_its_own_number_across_the_wrap() {
    const WRAP: i64 = 1 << 32;
    for (fence, named) in [(7, 7), (WRAP - 1, u32::MAX), (WRAP, 1), (WRAP + 1, 2), (2 * WRAP - 1, 1)] {
        let rig = Rig::new();
        with_platform(|p| {
            p.hold_completion = true;
            (p.fence, p.completed_to) = (fence, fence - 1);
        });
        assert_eq!(draw(&rig.draw(3)), 0);
        rig.b().geom_after = fence; /* a vertex shader samples what it renders */
        assert_eq!(pvr_backend_free_fence(u32::MAX), 1, "a free waits for the open frame, kick 1");
        assert_eq!(pvr_backend_flush(), 0);
        assert_eq!(rig.kicks()[0].0.frag.geom_after, named, "fence {fence:#x}");
        assert_eq!(pvr_backend_free_fence(u32::MAX), u32::MAX, "no frame open");
        assert_eq!(pvr_backend_finish(), 0);
    }
}

/// Three frames of one draw each, a swap's wait after each flush, kicks
/// completing only when waited for: the fences the swaps waited for, the
/// kicks (descriptor bytes and VDM words) and the backend's wait counter.
/// One kick as the platform saw it: the descriptor's bytes and its VDM words.
type SeenKick = (Vec<u8>, Vec<u32>);

fn three_swaps(one_in_flight: u32) -> (Vec<i64>, Vec<SeenKick>, u32) {
    let rig = Rig::new();
    pvr_backend_set_option(PVR_BACKEND_OPT_ONE_IN_FLIGHT, one_in_flight);
    with_platform(|p| p.hold_completion = true);
    /* the counters live across init: take deltas */
    let (mut kicks0, mut waits0) = (0u32, 0u32);
    // SAFETY: two valid u32 out-pointers.
    unsafe { pvr_backend_counters(&mut kicks0, &mut waits0) };
    /* the swap of `eglSwapBuffers`: the flush, then the first swap's
     * "every kick but the last", and each later swap's wait for the last
     * kick of the frame before */
    let mut prev = None;
    for _ in 0..3 {
        let d = rig.draw(3);
        assert_eq!(draw(&d), 0);
        assert_eq!(pvr_backend_flush(), 0);
        match prev {
            None => assert_eq!(pvr_backend_finish_previous(), 0),
            Some(k) => assert_eq!(pvr_backend_wait_kick(k), 0),
        }
        prev = Some(pvr_backend_kick_id() - 1);
    }
    let (mut kicks, mut waits) = (0u32, 0u32);
    // SAFETY: two valid u32 out-pointers.
    unsafe { pvr_backend_counters(&mut kicks, &mut waits) };
    let (kicks, waits) = (kicks.wrapping_sub(kicks0), waits.wrapping_sub(waits0));
    assert_eq!(kicks, 3);
    let (fences, k) = with_platform(|p| {
        let k = p
            .kicks
            .iter()
            .map(|(desc, vdm)| {
                // SAFETY: a repr(C) descriptor read as its bytes.
                let bytes = unsafe {
                    core::slice::from_raw_parts(desc as *const PvrRenderKick as *const u8, size_of::<PvrRenderKick>())
                };
                (bytes.to_vec(), vdm.clone())
            })
            .collect::<Vec<_>>();
        (p.waits.clone(), k)
    });
    pvr_backend_set_option(PVR_BACKEND_OPT_ONE_IN_FLIGHT, 0);
    (fences, k, waits)
}

#[test]
fn one_kick_in_flight_only_adds_the_wait_for_each_flushs_kick() {
    let (off_waits, off_kicks, off_count) = three_swaps(0);
    let (on_waits, on_kicks, on_count) = three_swaps(1);
    /* the default: a swap waits for the frame before its own (the first
     * swap has nothing before it) */
    assert_eq!(off_waits, [1, 2]);
    assert_eq!(off_count, 2);
    /* the knob: each swap's flush waits for its own kick, and the swap's
     * wait then finds the frame before complete */
    assert_eq!(on_waits, [1, 2, 3]);
    assert_eq!(on_count, 3);
    /* and nothing else moves: the same kicks, byte for byte */
    assert_eq!(off_kicks.len(), 3);
    assert!(off_kicks == on_kicks, "the knob changed a kick");
}

/// Four frames into the rig's target with a depth/stencil buffer, each
/// clearing colour and depth (glmark2's frame): 1 swapped, 2 flushed with no
/// swap (glFinish, a GL-split frame), 3 flushed after the swap of another
/// surface, 4 swapped -- or, with `swapped` false, the same four flushed
/// with no swap at all. The kicks the platform saw, with their VDM words.
fn four_frames_with_depth(swapped: bool) -> Vec<(PvrRenderKick, Vec<u32>)> {
    let rig = Rig::new();
    for f in 1..=4 {
        let mut d = rig.draw(3);
        d.ds_persist = true;
        d.ds_id = 1;
        d.do_clear = true;
        d.do_clear_depth = true;
        d.clear_depth = 1.0;
        assert_eq!(draw(&d), 0);
        match f {
            1 | 4 if swapped => pvr_backend_surface_swapped(d.target_gpu),
            3 if swapped => pvr_backend_surface_swapped(d.target_gpu + 0x10_0000),
            _ => {}
        }
        assert_eq!(pvr_backend_flush(), 0);
    }
    let dropped = rig.b().swap_zs_dropped;
    assert_eq!(dropped, if swapped { 2 } else { 0 }, "kicks whose store was dropped");
    with_platform(|p| p.kicks.clone())
}

fn kick_bytes(k: &PvrRenderKick) -> Vec<u8> {
    // SAFETY: a repr(C) descriptor read as its bytes.
    unsafe { core::slice::from_raw_parts(k as *const PvrRenderKick as *const u8, size_of::<PvrRenderKick>()) }.to_vec()
}

/// Against the same frames with no swap, the swapped window frames (kicks 0
/// and 3) lose exactly the three store bits. The frame after a dropped one
/// (kick 1) loses what it would have loaded: glmark2's clear is colour and
/// depth (canvas-generic.cpp:103), so unswapped it loads the stencil the
/// kick before stored; with the store dropped there is none, and its frame
/// quad initialises the stencil instead (that state is in the PPP words the
/// VDM points at, which the rig does not record). Kick 2 follows a stored
/// frame in both runs and is the same. Every other descriptor byte and every
/// VDM word is the same.
#[test]
fn a_swap_changes_only_the_swapped_frames_store_and_the_next_frames_load() {
    const STORE: u64 = ZLSCTL_ZSTOREEN | ZLSCTL_SSTOREEN | ZLSCTL_FORCEZSTORE;
    const STENCIL_LOAD: u64 = ZLSCTL_SLOADEN | ZLSCTL_FORCEZLOAD;
    let off = four_frames_with_depth(false);
    let on = four_frames_with_depth(true);
    assert_eq!((off.len(), on.len()), (4, 4));
    let want = [STORE, STENCIL_LOAD, 0, STORE];
    for (i, ((a, av), (b, bv))) in off.iter().zip(&on).enumerate() {
        assert_eq!(a.frag.isp_zlsctl & STORE, STORE, "kick {i}: stored with no swap");
        assert_eq!(a.frag.isp_zlsctl ^ b.frag.isp_zlsctl, want[i], "kick {i}: the ZLSCTL bits that moved");
        let (mut a2, mut b2) = (*a, *b);
        a2.frag.isp_zlsctl = 0;
        b2.frag.isp_zlsctl = 0;
        assert!(kick_bytes(&a2) == kick_bytes(&b2), "kick {i}: a descriptor byte other than ZLSCTL moved");
        assert!(av == bv, "kick {i}: the VDM words moved");
    }
    /* with no swap kick 1 loads the stencil (the cost the drop removes) */
    assert_eq!(off[1].0.frag.isp_zlsctl & STENCIL_LOAD, STENCIL_LOAD);
}

#[test]
fn after_a_dropped_swap_the_next_frame_initialises_its_depth_instead_of_loading() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.ds_persist = true;
    d.ds_id = 1;
    d.do_clear_depth = true;
    assert_eq!(draw(&d), 0);
    pvr_backend_surface_swapped(d.target_gpu);
    assert_eq!(pvr_backend_flush(), 0);
    /* a frame that does not clear depth: by default it would load what the
     * kick before stored; that kick stored nothing, so it starts defined */
    d.do_clear_depth = false;
    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    let k = rig.kicks();
    assert_eq!(k.len(), 2);
    assert_eq!(k[1].0.frag.isp_zlsctl & (ZLSCTL_ZLOADEN | ZLSCTL_SLOADEN), 0, "nothing stored, nothing loaded");
    assert_ne!(k[1].0.frag.isp_zlsctl & ZLSCTL_ZSTOREEN, 0, "no swap: this frame stores");
}

#[test]
fn the_swap_drops_the_windows_depth_stencil_by_default() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.ds_persist = true;
    d.ds_id = 1;
    assert_eq!(draw(&d), 0);
    pvr_backend_surface_swapped(d.target_gpu);
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.b().swap_zs_dropped, 1);
    assert_eq!(rig.kicks()[0].0.frag.isp_zlsctl & ZLSCTL_ZSTOREEN, 0);
}

#[test]
fn a_kick_with_nothing_to_tile_still_carries_one_object() {
    /* upstream a4afa3a: a freshly allocated HWRT set is zeros, so a geometry
     * phase that writes no region headers makes the ISP follow a null
     * pointer. */
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.index_count = 0; /* a clear with no draw behind it */
    d.do_clear = true;

    assert_eq!(draw(&d), 0);
    assert_eq!(rig.b().ndraws, 0, "a colour clear alone records nothing");
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.kicks().len(), 1);
    assert_eq!(rig.index_lists().len(), 1, "one covering object reached the tiler");
    assert!(rig.ppp()[0].color_write_disable != 0, "it writes no colour");
}

#[test]
fn a_colour_clear_over_a_frame_that_began_by_loading_colour_is_a_quad_after_the_load() {
    /* The frame's first object reloads the old colour when it began without
     * a colour clear; a colour clear made its background afterwards was
     * painted over by that load quad (AM62P 2026-09-24: dEQP color_clear's
     * scissored cases, and glColorMask(0,0,0,0) + glClear(COLOR|DEPTH) then
     * glClear(COLOR), read back the picture from before the clear). It is
     * a clear quad drawn after the load quad instead, in the same frame
     * (`clear_joins_frame`, issue #29933). */
    let rig = Rig::new();
    let mut first = rig.draw(3);
    first.index_count = 0;
    first.do_clear = false; /* depth only: the frame loads colour */
    first.do_clear_depth = true;
    assert_eq!(draw(&first), 0);
    assert!(rig.b().frame_loads_color);

    let mut colour = rig.draw(3);
    colour.index_count = 0;
    colour.do_clear = true;
    colour.clear_rgba = [0.0, 1.0, 0.0, 1.0];
    assert_eq!(draw(&colour), 0);
    assert!(!rig.b().frame_cleared, "not the frame's background clear");
    let counts: Vec<u32> = rig.index_lists().iter().map(|l| l.2).collect();
    assert_eq!(counts, [6, 6], "the load quad, then the clear quad over it");
    assert!(rig.ppp()[1].color_write_disable == 0, "the clear quad writes colour");
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.kicks().len(), 1, "one frame");
}

#[test]
fn a_clear_quad_whose_box_misses_the_target_opens_no_frame() {
    let rig = Rig::new();
    let mut q = rig.draw(3);
    q.index_count = 0;
    q.clear_quad = true;
    q.scissor = true;
    q.scissor_rect = [-200, 0, 50, 50];
    let before = rig.b().draws_empty_box;
    assert_eq!(draw(&q), 0);
    assert!(!rig.b().frame_open, "nothing to clear, nothing opened");
    assert_eq!(rig.b().draws_empty_box, before + 1);
}

#[test]
fn raw_attributes_are_dma_streams_of_their_dwords_at_any_byte_offset() {
    /* issue #29188: a Mapbox line layer's a_pos_normal (two shorts, one
     * dword) and a_data (four bytes, one dword), interleaved at stride 8,
     * here behind a 3-byte offset; and a third array of three bytes (one
     * dword, its last byte past the element). The fetch moves each
     * element's dwords as they lie, from its own byte address, as for
     * float32 (Mesa's pvr_graphics_pipeline_setup_vertex_dma). */
    let rig = Rig::new();
    let mut d = rig.draw(3);
    let buf = HEAP_GENERAL_BASE + 0x1000_0000;
    let raw = |vi_reg: u8, offset: u32, stride: u32| GlesAttrib {
        vi_reg,
        components: 1,
        format: GLES_ATTRIBF_RAW,
        stride,
        offset,
        buffer_gpu: buf,
        ..GlesAttrib::ZERO
    };
    d.attribs[0] = raw(0, 3, 8);
    d.attribs[1] = raw(4, 7, 8);
    d.attribs[2] = raw(8, 0x101, 3);
    d.num_attribs = 3;

    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    let streams = &rig.streams()[0];
    let got: Vec<(u64, u32, u32, u32)> = streams.iter().map(|s| (s.address, s.stride, s.dma_size, s.dst_reg)).collect();
    assert_eq!(
        got,
        [(buf + 3, 8, 4, 0), (buf + 7, 8, 4, 4), (buf + 0x101, 3, 4, 8)],
        "one dword each, at the element's byte address"
    );
}

#[test]
fn a_draw_without_attributes_is_recorded() {
    /* upstream b879c58: a vertex shader may build its geometry from
     * gl_VertexID alone (Qt Quick 3D's post-processing passes). */
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.num_attribs = 0;

    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.streams()[0].len(), 0, "the vertex-fetch program has no stream");
    assert_eq!(rig.index_lists().len(), 1);
}

#[test]
fn a_depth_only_frame_quad_does_not_sample_the_target() {
    /* upstream 892e5b6: its colour write is masked, so the full-screen fetch
     * was work nothing kept. */
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.do_clear = true;
    d.do_clear_depth = true;
    d.clear_depth = 1.0;
    d.ds_persist = true;
    d.ds_id = 7;

    assert_eq!(draw(&d), 0);
    /* the frame opens with a depth-init quad: a single uniform dword and no
     * descriptor block, so nothing samples the target */
    let kicks = rig.dma_kicks();
    let quad = &kicks[0];
    assert_eq!(quad, &[(quad[0].0, 1, 0)], "one dword of clear colour, no descriptors");
}

/// The bytes of `pds_static` from `off` for `n` bytes.
fn pds_static_bytes(rig: &Rig, off: u32, n: u32) -> Vec<u8> {
    let m = &rig.b().pds_static;
    // SAFETY: the mock maps the whole page; the callers stay inside it.
    unsafe { core::slice::from_raw_parts((m.cpu as *const u8).add(off as usize), n as usize).to_vec() }
}

#[test]
fn the_pr_eot_data_slot_follows_the_normal_one() {
    /* docs/notes/pvr-pr-eot.md 3.6 */
    let rig = Rig::new();
    let d = rig.draw(3);
    assert_eq!(draw(&d), 0);
    let b = rig.b();
    assert_eq!(b.eot_pr_data_local, b.eot_data_local + PDS_ALIGN);
    assert_eq!(b.eot_pr_data_off, b.eot_data_off + PDS_ALIGN);
    assert_eq!(b.eot_pr_data_local % PDS_ALIGN, 0);
    assert_ne!(b.eot_pr_data_off, b.eot_data_off);
    assert!(b.eot_pr_data_local + PR_EOT_DATA_MAX_DW * 4 <= PDS_STATIC_BYTES);
    assert_eq!(PR_EOT_DATA_MAX_DW, 3 * PVR_BACKEND_MAX_RT + 2);
}

#[test]
fn the_pr_eot_words_carry_eot1s_doutu_and_the_given_pair() {
    let rig = Rig::new();
    rig.reset_records();
    let mut out = [0u32; PR_EOT_DATA_MAX_DW as usize];
    let n = pr_eot_data_words(0x1001, [0xAAAA_0001, 0xBBBB_0002], rig.b().eot_pairs, &mut out).expect("words");
    assert!(n > 0 && n <= PR_EOT_DATA_MAX_DW);
    assert_eq!(rig.eot_doutus(), vec![0x1001]);
    let e = rig.eot_emits().pop().expect("a generator call");
    assert_eq!(e.len(), 2 * rig.b().eot_pairs as usize, "the static program's pairs");
    assert_eq!(&e[..2], &[0xAAAA_0001, 0xBBBB_0002]);
    assert!(e[2..].iter().all(|&w| w == 0), "pairs 1 and 2 are zero");
    assert_eq!(pr_eot_data_words(0, [0, 0], 3, &mut out[..3]), Err(-EINVAL), "a short buffer is refused");
}

#[test]
fn writing_the_pr_eot_slot_leaves_the_normal_slot_alone() {
    let rig = Rig::new();
    let d = rig.draw(3);
    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    let (nl, pl) = (rig.b().eot_data_local, rig.b().eot_pr_data_local);
    let before = pds_static_bytes(&rig, 0, PDS_STATIC_BYTES);
    let n = pr_eot_data_write(rig.b(), 0x1001, [0x1234_5678, 0x9ABC_DEF0]).expect("written");
    let after = pds_static_bytes(&rig, 0, PDS_STATIC_BYTES);
    assert_eq!(&before[..pl as usize], &after[..pl as usize], "everything below the PR slot is unchanged");
    assert_eq!(&before[nl as usize..(nl + PDS_ALIGN) as usize], &after[nl as usize..(nl + PDS_ALIGN) as usize]);
    let w = u32::from_le_bytes(after[pl as usize..pl as usize + 4].try_into().unwrap());
    assert_eq!(w, 0x1234_5678, "the mock generator puts pair 0 first");
    assert!(n > 0);
}

#[test]
fn the_pr_slot_leaves_the_knob_off_frame_unchanged() {
    /* acceptance c4: the same frame kicks the same bytes, and the normal
     * slot holds the same words, whether or not the PR slot was written. */
    let run = |write_pr: bool| {
        let rig = Rig::new();
        let d = rig.draw(3);
        assert_eq!(draw(&d), 0);
        if write_pr {
            pr_eot_data_write(rig.b(), 0x1001, [1, 2]).expect("written");
        }
        assert_eq!(pvr_backend_flush(), 0);
        let nl = rig.b().eot_data_local;
        let k = rig.kicks()[0].clone();
        // SAFETY: PvrRenderKick is plain data.
        let kb = unsafe {
            core::slice::from_raw_parts(&k.0 as *const PvrRenderKick as *const u8, size_of::<PvrRenderKick>()).to_vec()
        };
        (kb, k.1, pds_static_bytes(&rig, nl, PDS_ALIGN))
    };
    assert_eq!(run(false), run(true));
}

#[test]
fn three_colour_attachments_get_a_pbe_state_and_an_eot_program_each() {
    /* upstream e471a73: a G-buffer pass writes several attachments. */
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.num_targets = 3;
    d.targets[0] = GlesDrawTarget { gpu: d.target_gpu, w: 64, h: 64, format: GLES_SURF_RGBA8888, out_shift: 0 };
    d.targets[1] =
        GlesDrawTarget { gpu: HEAP_GENERAL_BASE + 0x2100_0000, w: 64, h: 64, format: GLES_SURF_RGBA8888, out_shift: 0 };
    d.targets[2] =
        GlesDrawTarget { gpu: HEAP_GENERAL_BASE + 0x2200_0000, w: 32, h: 16, format: GLES_SURF_RGBA8888, out_shift: 0 };

    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    let (k, _) = rig.kicks()[0];
    assert_eq!(k.frag.num_rt, 3);
    assert_eq!(k.frag.event_pixel_pds_info, 0x63, "the three-attachment end-of-tile program");
    assert_eq!(k.frag.pbe_word[1][1], 63 | (63 << 32));
    assert_eq!(k.frag.pbe_word[2][1], 15 | (31 << 32), "each attachment has its own size");
    assert_eq!(k.frag.pbe_word[2][0] >> 34 & 0x3ff, 15, "and its own line stride");
}

/// The GPU address one emit pair names (PBESTATE word 0 = address >> 2,
/// word 1 bits 0..5 = address >> 34).
fn emit_address(w0: u32, w1: u32) -> u64 {
    ((w0 as u64) << 2) | (((w1 & 0x3f) as u64) << 34)
}

#[test]
fn a_slot_with_no_target_is_configured_but_never_stored() {
    /* glDrawBuffers(ATT0, NONE, ATT2) reaches the backend as targets
     * (A, gpu 0, C) (resolve_targets). The middle output still takes its
     * register, so C reads register 2, but nothing is stored for it: an emit
     * with gpu 0 would store the tile to GPU address 0.
     * Revert check: without the skip in the emit loop there are three emits
     * and the second names address 0. */
    let rig = Rig::new();
    let mut d = rig.draw(3);
    let (a, c) = (d.target_gpu, HEAP_GENERAL_BASE + 0x2200_0000);
    d.num_targets = 3;
    d.targets[0] = GlesDrawTarget { gpu: a, w: 64, h: 64, format: GLES_SURF_RGBA8888, out_shift: 0 };
    d.targets[1] = GlesDrawTarget::ZERO;
    d.targets[2] = GlesDrawTarget { gpu: c, w: 32, h: 16, format: GLES_SURF_RGBA8888, out_shift: 0 };

    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    let (k, _) = rig.kicks()[0];
    assert_eq!(k.frag.num_rt, 2, "A and C are stored, the NONE slot is not");
    let emits = rig.eot_emits();
    let e = emits.last().expect("an end-of-tile program");
    assert_eq!(emit_address(e[0], e[1]), a);
    assert_eq!(emit_address(e[2], e[3]), c, "the second emit is C's");
    assert_eq!((e[3] >> 14) & 3, 2, "C's data comes from output register 2: the NONE slot kept register 1");
    assert_eq!((e[3] >> 16) & 7, 1, "and C takes PBE register words 1");
    assert_eq!(&e[4..6], &[0, 0], "no third emit");
    assert_eq!(k.frag.pbe_word[1][1], 15 | (31 << 32), "PBE words 1 are C's size");
    assert!(
        emits.iter().all(|e| e.chunks(2).take(k.frag.num_rt as usize).all(|p| emit_address(p[0], p[1]) != 0)),
        "no emitted state names address 0"
    );
}

#[test]
fn a_change_of_the_other_attachments_starts_a_new_frame() {
    /* A frame stores the slots it began with: a draw into (A, none, C)
     * after one into (A, B, C) must not share its frame, or its output 1
     * would be stored into B.
     * Revert check: without the targets comparison in frame_ends_here both
     * draws are one kick. */
    let rig = Rig::new();
    let mut d = rig.draw(3);
    let a = d.target_gpu;
    d.num_targets = 3;
    d.targets[0] = GlesDrawTarget { gpu: a, w: 64, h: 64, format: GLES_SURF_RGBA8888, out_shift: 0 };
    d.targets[1] =
        GlesDrawTarget { gpu: HEAP_GENERAL_BASE + 0x2100_0000, w: 64, h: 64, format: GLES_SURF_RGBA8888, out_shift: 0 };
    d.targets[2] =
        GlesDrawTarget { gpu: HEAP_GENERAL_BASE + 0x2200_0000, w: 64, h: 64, format: GLES_SURF_RGBA8888, out_shift: 0 };
    assert_eq!(draw(&d), 0);
    /* no clear on the second draw: a clear after draws is a new frame by
     * itself, which would hide the rule under test */
    d.do_clear = false;
    /* control: the same attachments share the frame */
    assert_eq!(draw(&d), 0);
    d.targets[1] = GlesDrawTarget::ZERO;
    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    let kicks = rig.kicks();
    assert_eq!(kicks.len(), 2, "(A, B, C) twice in one frame, then (A, none, C) in its own");
    assert_eq!((kicks[0].0.frag.num_rt, kicks[1].0.frag.num_rt), (3, 2));
}

/// A pixel has four output registers and an RGBA16F attachment takes two,
/// so the third does not fit (upstream 99f6c1d). It was not emitted at all,
/// its clear lost. Since plan #274 item spill-load the frame keeps it in
/// tile buffer 0: the draw's clear of every attachment is per-target quads
/// over the frame's load ([`clear_by_target_quads`]), the third attachment
/// restored into tile buffer 0 ([`record_tile_load`]) and cleared there
/// ([`record_slot_clear_quad`]), and the end-of-tile emit stores it from
/// the tile buffer ([`attachment_tile_buffer`]).
#[test]
fn an_attachment_past_the_pixel_output_registers_is_kept_in_a_tile_buffer() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.target_format = GLES_SURF_RGBA16F;
    d.num_targets = 3;
    for i in 0..3u64 {
        d.targets[i as usize] = GlesDrawTarget {
            gpu: HEAP_GENERAL_BASE + 0x2000_0000 + i * 0x10_0000,
            w: 64,
            h: 64,
            format: GLES_SURF_RGBA16F,
            out_shift: 0,
        };
    }
    d.target_gpu = d.targets[0].gpu;

    assert!(d.do_clear, "the rig's draw clears");
    assert_eq!(draw_target_out_reg(&d, 2), None, "past the registers");
    assert_eq!(draw(&d), 0);
    /* the tile buffer's address reaches the load's and the clear's pair */
    let tb_sh =
        [u32::from(internal(FBLOAD_TB_ROWS[fbload_row(GLES_SURF_RGBA16F)]).tile_buffer_sh), u32::from(CLEAR_TB_SH)];
    let pairs: Vec<(u32, u64)> = rig
        .dma_kicks()
        .iter()
        .flatten()
        .filter(|k| k.1 == 2 && tb_sh.contains(&k.2))
        .map(|k| (k.2, rig.gpu_u32(k.0) as u64 | ((rig.gpu_u32(k.0 + 4) as u64) << 32)))
        .collect();
    assert_eq!(pairs, [(tb_sh[0], TILE_BUFFER_GPU), (tb_sh[1], TILE_BUFFER_GPU)], "load, then clear");
    assert_eq!(pvr_backend_flush(), 0);
    let (k, _) = rig.kicks()[0];
    assert_eq!(k.frag.num_rt, 3, "the third attachment is emitted from its tile buffer");
    assert_eq!(k.frag.event_pixel_pds_info, 0x73, "the tile-buffer end-of-tile program");
    assert!(!rig.logs().iter().any(|l| l.contains("needs output register 4 of 4")), "{:?}", rig.logs());
}

#[test]
fn a_spilled_output_takes_the_tile_buffer_end_of_tile_program() {
    /* upstream 153810d: the shader stores it to memory and the end-of-tile
     * program loads it back before emitting that attachment. */
    let rig = Rig::new();
    let mut ffs = *rig.ffs;
    ffs.num_outputs = 3;
    ffs.num_tile_buffers = 1;
    ffs.tile_buffer_sh = 40;
    let mut d = rig.draw(3);
    d.fs = &ffs;
    d.target_format = GLES_SURF_RGBA16F;
    d.num_targets = 3;
    for i in 0..3u64 {
        d.targets[i as usize] = GlesDrawTarget {
            gpu: HEAP_GENERAL_BASE + 0x2000_0000 + i * 0x10_0000,
            w: 64,
            h: 64,
            format: GLES_SURF_RGBA16F,
            out_shift: 0,
        };
    }
    d.target_gpu = d.targets[0].gpu;

    assert_eq!(draw(&d), 0);
    /* the buffer's address reaches the shared registers the compiler named */
    let kicks = rig.dma_kicks();
    let last = kicks.last().expect("a DMA program");
    let tb = last.iter().find(|k| k.2 == 40).expect("a kick at the tile-buffer register");
    assert_eq!(tb.1, 2, "two dwords of address");
    assert_eq!(rig.gpu_u32(tb.0) as u64 | ((rig.gpu_u32(tb.0 + 4) as u64) << 32), TILE_BUFFER_GPU);
    assert_eq!(pvr_backend_flush(), 0);
    let (k, _) = rig.kicks()[0];
    assert_eq!(k.frag.num_rt, 3, "the third attachment is emitted from the tile buffer");
    assert_eq!(k.frag.event_pixel_pds_info, 0x73, "the tile-buffer end-of-tile program");
}

/// Four attachments of a float-class mix past the four output registers
/// (RGBA16F, RGBA16F, RGBA8, RGBA8: registers 0-1 and 2-3, the last two in
/// tile buffers 0 and 1, `eot4_tb2`) with a program that stores both:
/// every attachment is emitted, the spilled ones from dword 0 through the
/// four-target program of two spilled (plan #325 item mrt4-mix-backend,
/// inv-mrt4-budget step 3). Since the budget lift (step 4) the list has a
/// mixed key, which the rig's program carries for the mix. Four RGBA16F of
/// one class are emitted as before: up to the registers.
#[test]
fn a_four_target_float_mix_emits_both_spilled_attachments_from_tile_buffers() {
    use super::super::mrt_layout::{layout, EotProgram};
    assert_eq!(layout(&[2, 2, 1, 1]).map(|l| l.program), Ok(EotProgram::Eot4Tb { spilled: 2 }));
    for (fmts, want_rt) in [
        ([GLES_SURF_RGBA16F, GLES_SURF_RGBA16F, GLES_SURF_RGBA8888, GLES_SURF_RGBA8888], 4),
        ([GLES_SURF_RGBA16F; 4], 2),
    ] {
        let rig = Rig::new();
        rig.gl.backend_draws_targets(4);
        restart_with_arenas(4, 1024, 768);
        assert_eq!(rig.b().eot_pairs, 4, "the backend's pairs");
        let mut ffs = *rig.ffs;
        ffs.num_outputs = 4;
        ffs.num_tile_buffers = 2;
        ffs.tile_buffer_sh = 40;
        let mut d = rig.draw(3);
        d.do_clear = false;
        d.num_targets = 4;
        for (i, &f) in fmts.iter().enumerate() {
            d.targets[i] = GlesDrawTarget {
                gpu: HEAP_GENERAL_BASE + 0x2000_0000 + i as u64 * 0x10_0000,
                w: 64,
                h: 64,
                format: f,
                out_shift: 0,
            };
        }
        d.target_gpu = d.targets[0].gpu;
        d.target_format = fmts[0];
        if let Ok(key) = super::super::target_keys::draw_mixed_key(&d) {
            ffs.blend_key = key;
        }
        d.fs = &ffs;
        assert_eq!(draw(&d), 0, "{fmts:?}: {:?}", rig.logs());
        assert_eq!(pvr_backend_flush(), 0);
        let (k, _) = rig.kicks()[0];
        assert_eq!(k.frag.num_rt, want_rt, "{fmts:?}: {:?}", rig.logs());
        let e = rig.eot_emits().last().cloned().expect("an end-of-tile program");
        if want_rt == 4 {
            assert!(frame_spills_per_target(rig.b()), "a mix of float classes is drawn per target");
            for (i, (&f, spos)) in fmts.iter().zip([0, 2, 0, 0]).enumerate() {
                assert_eq!(
                    e[2 * i..2 * i + 2],
                    pbe_emit_words(d.targets[i].gpu, f, spos, i as u32),
                    "attachment {i}: {e:x?}"
                );
            }
            assert_eq!(rig.eot_doutus().last(), Some(&0x3002), "eot4_tb2 (tb4_k[2])");
            assert_eq!(k.frag.event_pixel_pds_info, 0x74, "the four-target tile-buffer program's");
        } else {
            assert!(!frame_spills_per_target(rig.b()), "one float class");
            assert!(rig.logs().iter().any(|l| l.contains("needs output register 4 of 4")), "{:?}", rig.logs());
        }
    }
}

#[test]
fn the_vertex_stage_gets_texture_descriptors_of_its_own() {
    /* upstream 0a57cc6: Qt Quick 3D reads bone matrices from a texture in the
     * vertex shader, and the compiler puts the uniform block after the
     * descriptors. */
    let rig = Rig::new();
    let uni = [ShcUniform { dword_off: SHC_UNIFORM_NO_BLOCK, binding: 0, dwords: 1, ..ShcUniform::ZERO }];
    let mut fvs = *rig.fvs;
    fvs.uniforms = uni.as_ptr();
    fvs.num_uniforms = 1;
    let block = [0u32; 8];
    let mut d = rig.draw(3);
    d.vs = &fvs;
    d.vs_uniform_dwords = 8;
    d.vs_uniform_cpu = block.as_ptr() as *const c_void;
    d.vs_textures[0] = GlesTextureBind {
        unit: 0,
        base_gpu: HEAP_GENERAL_BASE + 0x3000_0000,
        width: 4,
        height: 4,
        stride_texels: 4,
        mip_levels: 1,
        ..GlesTextureBind::ZERO
    };
    d.num_vs_textures = 1;

    assert_eq!(draw(&d), 0);
    /* the vertex DMA program is the last one recorded for this draw */
    let vk = rig.dma_kicks().pop().expect("the vertex DMA program");
    assert_eq!(vk.len(), 2);
    assert_eq!((vk[0].1, vk[0].2), (TEX_DESC_DWORDS, 0), "one descriptor at sh0");
    assert_eq!((vk[1].1, vk[1].2), (8, TEX_DESC_DWORDS), "the block behind it");
}

/// The uniforms come from the host arrays the draw names, never from the
/// GL core's GPU copy (`uniforms_host_only`: the GL core no longer writes
/// that copy at every draw, issue #29257). The copy's addresses here are
/// in no allocation: a read of them would fail the draw or the lookup.
#[test]
fn the_uniforms_come_from_the_host_arrays_not_the_gl_cores_copy() {
    assert!(yakogl_backend_pvr.uniforms_host_only, "the GL core skips the copy");
    let rig = Rig::new();
    let mut ffs = *rig.ffs;
    ffs.uniform_dwords = 8;
    let mut fvs = *rig.fvs;
    fvs.uniform_dwords = 8;
    let vs_block: [u32; 8] = core::array::from_fn(|i| 0x5600 + i as u32);
    let fs_block: [u32; 8] = core::array::from_fn(|i| 0xf500 + i as u32);
    let mut d = rig.draw(3);
    (d.vs, d.fs) = (&fvs, &ffs);
    (d.vs_uniform_dwords, d.fs_uniform_dwords) = (8, 8);
    d.vs_uniform_cpu = vs_block.as_ptr() as *const c_void;
    d.fs_uniform_cpu = fs_block.as_ptr() as *const c_void;
    (d.vs_uniform_gpu, d.fs_uniform_gpu) = (0xdead_0000, 0xdead_1000);

    assert_eq!(draw(&d), 0);
    let kicks = rig.dma_kicks();
    let mut seen = Vec::new();
    for k in &kicks {
        for &(addr, dwords, _) in k {
            assert!(addr >> 16 != 0xdead, "a DMA from the GL core's copy at 0x{addr:x}");
            let words: Vec<u32> = (0..dwords as u64).map(|i| rig.gpu_u32(addr + 4 * i)).collect();
            seen.push(words);
        }
    }
    assert!(seen.contains(&vs_block.to_vec()), "the vertex block, from its host array: {seen:x?}");
    assert!(seen.contains(&fs_block.to_vec()), "the fragment block, from its host array: {seen:x?}");
}

#[test]
fn the_whole_uniform_block_reaches_the_shared_registers() {
    /* upstream 8fdf5b8: the compiler's push-constant count is not a bound on
     * what the shader reads, so the prefix trim is off. */
    let rig = Rig::new();
    let mut ffs = *rig.ffs;
    ffs.uniform_dwords = 100;
    ffs.uniform_sh_dwords = 64;
    let block = [0u32; 100];
    let mut d = rig.draw(3);
    d.fs = &ffs;
    d.fs_uniform_dwords = 100;
    d.fs_uniform_cpu = block.as_ptr() as *const c_void;

    assert_eq!(draw(&d), 0);
    let k = &rig.dma_kicks()[0];
    assert_eq!(k[0].1, 100, "the whole block, not the compiler's 64-dword prefix");
}

#[test]
fn a_line_is_never_culled() {
    /* upstream c521beb: GL culls polygons only (ES 3.0 13.6.1), and the TA
     * would apply the test to the quad it expands a line into. */
    let rig = Rig::new();

    for (prim, culled) in [
        (GLES_PRIM_TRIANGLES, true),
        (GLES_PRIM_LINES, false),
        (GLES_PRIM_LINE_STRIP, false),
        (GLES_PRIM_POINTS, false),
    ] {
        rig.reset_records();
        let mut d = rig.draw(6);
        d.prim = prim;
        d.cull = GLES_CULL_CW;
        d.flip_y = true;
        assert_eq!(draw(&d), 0);
        let st = rig.ppp().pop().expect("a PPP state");
        assert_eq!(st.cullmode != PVR_TA_CULLMODE_NONE, culled, "prim {prim}");
    }
}

#[test]
fn a_resized_depth_stencil_buffer_goes_back_to_the_pool() {
    /* upstream 99f6c1d: the old allocation used to be leaked. */
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.ds_persist = true;
    d.ds_id = 5;

    assert_eq!(draw(&d), 0);
    let first = rig.b().ds[0].mem.gpu;
    assert_eq!(pvr_backend_flush(), 0);
    d.target_w = 128;
    d.viewport[2] = 128;
    assert_eq!(draw(&d), 0);
    assert_eq!(rig.frees(), [first], "the buffer sized for the old target was handed back");
    assert_ne!(rig.b().ds[0].mem.gpu, first);
    assert_eq!(pvr_backend_flush(), 0);
}

/// Framebuffer `i` of the cycling tests: a colour target of its own and a
/// depth renderbuffer (object 100 + i), depth test and writes on.
fn fbo_draw(rig: &Rig, i: u32) -> GlesDraw {
    let mut d = rig.draw(3);
    d.target_gpu = HEAP_GENERAL_BASE + 0x2000_0000 + i as u64 * 0x10_0000;
    d.do_clear = false;
    d.ds_persist = true;
    d.ds_id = (i + 1) << 16;
    (d.depth_id, d.depth_gen) = (100 + i, 1);
    (d.depth_test, d.depth_write, d.depth_func) = (true, true, GLES_CMP_LESS);
    d
}

/// The depth buffer the backend keeps for object `id`.
fn ds_of(rig: &Rig, id: u32) -> Option<DsBuf> {
    rig.b().ds.iter().copied().find(|s| !s.mem.impl_.is_null() && s.owners.contains(&id))
}

/// The table's size, as a framebuffer index: the first one past it.
const N: u32 = PVR_BACKEND_MAX_DS as u32;

/// Draw framebuffers 0..N (the table's size), each into its own depth buffer, and write a mark
/// into framebuffer 0's (as the ISP's store would).
fn full_table_drawn(rig: &Rig) -> DsBuf {
    for i in 0..PVR_BACKEND_MAX_DS as u32 {
        assert_eq!(draw(&fbo_draw(rig, i)), 0, "framebuffer {i}: {:?}", rig.logs());
        assert_eq!(pvr_backend_flush(), 0);
    }
    let first = ds_of(rig, 100).expect("framebuffer 0 keeps a depth buffer");
    with_platform(|p| {
        let a = p.allocs.get_mut(&first.mem.gpu).expect("its allocation");
        // SAFETY: the backing holds the buffer's bytes, u64-aligned.
        unsafe { (a.mem.as_mut_ptr() as *mut u32).write(0x5a5a_1234) };
    });
    first
}

/// The refusal: with every buffer holding depth a
/// draw wrote, the first framebuffer past the table's first depth-tested draw is refused
/// (-ENOMEM, which the GL core reports as GL_OUT_OF_MEMORY) with one named
/// line, and framebuffer 0's depth is still there: not freed, its bytes
/// unchanged, and loaded by its next kick.
///
/// Revert check: with the old eviction the draw past the table returns 0 and
/// framebuffer 0's buffer is in `frees()`.
#[test]
fn a_framebuffer_past_the_table_with_depth_is_refused_and_the_first_keeps_its_depth() {
    let rig = Rig::new();
    let first = full_table_drawn(&rig);
    assert_eq!(draw(&fbo_draw(&rig, N)), -ENOMEM, "the one past the table is refused");
    let logs = rig.logs();
    let refused: Vec<_> = logs.iter().filter(|l| l.contains(ds_retention::REFUSED)).collect();
    assert_eq!(refused.len(), 1, "{logs:?}");
    let (object, all) = (format!("object {:#x}", 100 + N), format!("all {N}"));
    assert!(refused[0].contains(&object) && refused[0].contains(&all), "{refused:?}");
    assert_eq!(draw(&fbo_draw(&rig, N)), -ENOMEM, "still refused");
    assert!(rig.logs().is_empty(), "the same refusal is not logged again");
    assert!(rig.frees().is_empty(), "no buffer was given up");
    assert_eq!(rig.gpu_u32(first.mem.gpu), 0x5a5a_1234, "framebuffer 0's depth bytes are intact");
    rig.reset_records();
    assert_eq!(draw(&fbo_draw(&rig, 0)), 0);
    assert_eq!(pvr_backend_flush(), 0);
    let k = rig.kicks();
    assert_eq!(k[0].0.frag.isp_zload_store_base, first.mem.gpu, "framebuffer 0 draws with its own buffer");
    assert_ne!(k[0].0.frag.isp_zlsctl & ZLSCTL_ZLOADEN, 0, "and loads what it stored");
}

/// The run's depth/stencil line as the OSAL prints it at exit
/// (`pvr_backend_ds_report`), counted from a clean start: the peaks and
/// refusal counts survive a backend init on purpose (a process-wide
/// report), so each test zeroes them first.
fn ds_line_from_zero(rig: &Rig) -> impl Fn() -> String {
    let b = rig.b();
    (b.ds_slots_peak, b.ds_bytes_peak, b.ds_full_refused, b.ds_refused, b.ds_given_up) = (0, 0, 0, 0, 0);
    || {
        let mut buf = [0 as c_char; 160];
        // SAFETY: buf is writable for its length.
        unsafe { pvr_backend_ds_report(buf.as_mut_ptr(), buf.len()) };
        // SAFETY: the report NUL-terminates inside buf.
        unsafe { core::ffi::CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned()
    }
}

/// No buffer allocated is its own form, never "0/8" (which would read as
/// measured headroom); refusals are still counted in it.
#[test]
fn the_ds_line_says_none_allocated_when_no_buffer_ever_was() {
    let rig = Rig::new();
    let line = ds_line_from_zero(&rig);
    assert_eq!(line(), "ds slots: none allocated, ds given up 0, ds refused 0 (slots full 0, no buffer 0), depth sampled from the buffer 0 (refused 0)");
    let mut d = rig.draw(3);
    d.ds_persist = false;
    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(
        line(),
        "ds slots: none allocated, ds given up 0, ds refused 0 (slots full 0, no buffer 0), depth sampled from the buffer 0 (refused 0)",
        "{:?}",
        rig.logs()
    );
}

/// One framebuffer, a full table and one past it with depth: the peak counts buffers
/// held at once (of PVR_BACKEND_MAX_DS), the bytes are the sum of their
/// allocations (the rig's 64x64 target: two 32-pixel ZLS tiles each way, 4
/// bytes a pixel),
/// and the one past it is refused with the slots full, counted once per draw.
#[test]
fn the_ds_line_counts_one_a_full_table_and_one_past_it() {
    let rig = Rig::new();
    let line = ds_line_from_zero(&rig);
    let one = ds_bytes(64, 64, 1).expect("fits");
    assert_eq!(one, 16384);
    assert_eq!(draw(&fbo_draw(&rig, 0)), 0);
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(ds_of(&rig, 100).expect("framebuffer 0's buffer").mem.size, one);
    assert_eq!(
        line(),
        format!("ds slots peak 1/{N}, ds bytes peak 16384, ds given up 0, ds refused 0 (slots full 0, no buffer 0), depth sampled from the buffer 0 (refused 0)")
    );
    for i in 1..PVR_BACKEND_MAX_DS as u32 {
        assert_eq!(draw(&fbo_draw(&rig, i)), 0, "framebuffer {i}: {:?}", rig.logs());
        assert_eq!(pvr_backend_flush(), 0);
    }
    assert_eq!(
        line(),
        format!(
            "ds slots peak {N}/{N}, ds bytes peak {}, ds given up 0, ds refused 0 (slots full 0, no buffer 0), depth sampled from the buffer 0 (refused 0)",
            N as usize * 16384
        )
    );
    assert_eq!(draw(&fbo_draw(&rig, N)), -ENOMEM, "the one past the table is refused");
    assert_eq!(
        line(),
        format!(
            "ds slots peak {N}/{N}, ds bytes peak {}, ds given up 0, ds refused 1 (slots full 1, no buffer 0), depth sampled from the buffer 0 (refused 0)",
            N as usize * 16384
        )
    );
    assert_eq!(draw(&fbo_draw(&rig, N)), -ENOMEM, "and again");
    assert_eq!(
        line(),
        format!(
            "ds slots peak {N}/{N}, ds bytes peak {}, ds given up 0, ds refused 2 (slots full 2, no buffer 0), depth sampled from the buffer 0 (refused 0)",
            N as usize * 16384
        )
    );
    /* a freed slot lowers what is held, never the peak */
    pvr_backend_attachment_gone(100);
    assert_eq!(draw(&fbo_draw(&rig, N)), 0, "the one past the table takes the freed slot: {:?}", rig.logs());
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(
        line(),
        format!(
            "ds slots peak {N}/{N}, ds bytes peak {}, ds given up 0, ds refused 2 (slots full 2, no buffer 0), depth sampled from the buffer 0 (refused 0)",
            N as usize * 16384
        )
    );
}

/// A buffer that holds nothing GL keeps (depth tested, never written) is
/// given up for a target past the table, and the line counts it: the count that says
/// an application uses more targets than there are slots, where the peak
/// alone reads 8/8 and nothing refused.
#[test]
fn the_ds_line_counts_a_buffer_given_up_for_another_target() {
    let rig = Rig::new();
    let line = ds_line_from_zero(&rig);
    let no_write = |i: u32| {
        let mut d = fbo_draw(&rig, i);
        d.depth_write = false;
        d
    };
    for i in 0..PVR_BACKEND_MAX_DS as u32 {
        assert_eq!(draw(&no_write(i)), 0, "framebuffer {i}: {:?}", rig.logs());
        assert_eq!(pvr_backend_flush(), 0);
    }
    assert_eq!(
        line(),
        format!(
            "ds slots peak {N}/{N}, ds bytes peak {}, ds given up 0, ds refused 0 (slots full 0, no buffer 0), depth sampled from the buffer 0 (refused 0)",
            N as usize * 16384
        )
    );
    assert_eq!(draw(&no_write(N)), 0, "the one past the table takes a buffer that held nothing: {:?}", rig.logs());
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.frees().len(), 1, "one buffer was given up");
    assert_eq!(
        line(),
        format!(
            "ds slots peak {N}/{N}, ds bytes peak {}, ds given up 1, ds refused 0 (slots full 0, no buffer 0), depth sampled from the buffer 0 (refused 0)",
            N as usize * 16384
        )
    );
}

/// The buffer given up for a target past the table is the least recently
/// used of those that may go, not the lowest slot: with framebuffer 0 used
/// again after the table filled, framebuffer 1's buffer is the one given up.
///
/// Revert check: picking the lowest slot frees framebuffer 0's buffer.
#[test]
fn the_buffer_given_up_is_the_least_recently_used() {
    let rig = Rig::new();
    let no_write = |i: u32| {
        let mut d = fbo_draw(&rig, i);
        d.depth_write = false;
        d
    };
    for i in 0..N {
        assert_eq!(draw(&no_write(i)), 0, "framebuffer {i}: {:?}", rig.logs());
        assert_eq!(pvr_backend_flush(), 0);
    }
    assert_eq!(draw(&no_write(0)), 0);
    assert_eq!(pvr_backend_flush(), 0);
    let second = ds_of(&rig, 101).expect("framebuffer 1 keeps a buffer").mem.gpu;
    rig.reset_records();
    with_platform(|p| p.frees.clear());
    assert_eq!(draw(&no_write(N)), 0, "{:?}", rig.logs());
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.frees(), [second], "framebuffer 1's buffer, the least recently used");
    assert!(ds_of(&rig, 100).is_some(), "framebuffer 0, used last, keeps its buffer");
}

/// A buffer that could not be allocated is counted apart from a full table.
#[test]
fn the_ds_line_counts_a_refusal_for_no_buffer_apart() {
    let rig = Rig::new();
    let line = ds_line_from_zero(&rig);
    with_platform(|p| p.fail_alloc_in = 1);
    assert_eq!(draw(&fbo_draw(&rig, 0)), -ENOMEM, "{:?}", rig.logs());
    assert_eq!(line(), "ds slots: none allocated, ds given up 0, ds refused 1 (slots full 0, no buffer 1), depth sampled from the buffer 0 (refused 0)");
}

/// `depth_resolve` reads the depth a kick left for an object as the
/// texture's floats: the low 24 bits of each packed D24S8 word (the stencil
/// byte ignored), row-linear at the ZLS-tile-aligned width (64 for the
/// rig's 64x64 target), only inside the buffer. A whole clear is its value
/// everywhere, here and once parked; an object nothing holds answers 1 and
/// leaves the texels; the frame still drawing into it answers -EBUSY.
#[test]
fn depth_resolve_reads_the_packed_depth_as_floats() {
    let rig = Rig::new();
    let id = 0x4000_0064; /* a texture's id form */
    let mut d = fbo_draw(&rig, 0);
    d.depth_id = id;
    assert_eq!(draw(&d), 0);
    assert_eq!(
        unsafe { pvr_backend_depth_resolve(id, [0f32; 1].as_mut_ptr(), 1, 1, 1) },
        -crate::util::EBUSY,
        "the open frame"
    );
    assert_eq!(pvr_backend_flush(), 0);
    let buf = ds_of(&rig, id).expect("the object's buffer");
    assert!(buf.valid && buf.planes[DEPTH].is_live());
    with_platform(|p| {
        let a = p.allocs.get_mut(&buf.mem.gpu).expect("its allocation");
        let w = a.mem.as_mut_ptr() as *mut u32;
        // SAFETY: the backing holds 64x64 words.
        unsafe {
            w.add(2 * 64 + 3).write(0xab80_0000); /* (3, 2): stencil 0xab, depth 2^23 */
            w.add(3 * 64 + 1).write(0x00ff_ffff); /* (1, 3): depth 1.0 */
            w.add(0).write(0xff00_0000); /* (0, 0): depth 0 */
        }
    });
    let mut t = [7.0f32; 5 * 4];
    // SAFETY: 4 rows of 5 floats.
    assert_eq!(unsafe { pvr_backend_depth_resolve(id, t.as_mut_ptr(), 4, 4, 5) }, 0);
    assert_eq!(t[2 * 5 + 3], 8_388_608.0 / 16_777_215.0);
    assert_eq!(t[3 * 5 + 1], 1.0);
    assert_eq!(t[0], 0.0);
    assert_eq!(t[4], 7.0, "past the width: the pitch's padding is not written");
    /* a texture larger than the buffer keeps its texels outside it */
    let mut big = [7.0f32; 70];
    // SAFETY: 1 row of 70 floats.
    assert_eq!(unsafe { pvr_backend_depth_resolve(id, big.as_mut_ptr(), 70, 1, 70) }, 0);
    assert!((0.0..=1.0).contains(&big[63]) && big[64] == 7.0, "written up to x 63 only: {:?}", &big[62..66]);
    /* nothing held for another object */
    // SAFETY: as above.
    assert_eq!(unsafe { pvr_backend_depth_resolve(id + 1, t.as_mut_ptr(), 4, 4, 5) }, 1);
    assert_eq!(t[4], 7.0);
    /* a whole clear */
    let mut clear = fbo_draw(&rig, 0);
    (clear.depth_id, clear.index_count, clear.do_clear_depth, clear.clear_depth) = (id, 0, true, 0.25);
    assert_eq!(draw(&clear), 0);
    assert_eq!(pvr_backend_flush(), 0);
    // SAFETY: as above.
    assert_eq!(unsafe { pvr_backend_depth_resolve(id, t.as_mut_ptr(), 4, 4, 5) }, 0);
    assert_eq!((t[0], t[3 * 5 + 3], t[4]), (0.25, 0.25, 7.0));
    /* parked: the buffer let go, its clear value kept */
    for i in 1..=PVR_BACKEND_MAX_DS as u32 {
        assert_eq!(draw(&fbo_draw(&rig, i)), 0, "framebuffer {i}: {:?}", rig.logs());
        assert_eq!(pvr_backend_flush(), 0);
    }
    assert!(ds_of(&rig, id).is_none() && rig.b().ds_parked.len() == 1, "{:?}", rig.logs());
    t = [7.0; 20];
    // SAFETY: as above.
    assert_eq!(unsafe { pvr_backend_depth_resolve(id, t.as_mut_ptr(), 4, 4, 5) }, 0);
    assert_eq!((t[0], t[18], t[19]), (0.25, 0.25, 7.0));
}

/// `ds_write` writes a rectangle of depth or stencil into the packed D24S8
/// words `depth_resolve` and `stencil_resolve` read: only its own half of each
/// word and only inside the rectangle, and the plane is live afterwards (so a
/// clear value is not parked away). Read back through the two resolves.
#[test]
fn ds_write_and_stencil_resolve_round_trip_through_the_packed_words() {
    let rig = Rig::new();
    let id = 0x0000_0064; /* a renderbuffer's id form */
    let mut d = fbo_draw(&rig, 0);
    (d.depth_id, d.stencil_id, d.stencil_gen) = (id, id, 1);
    let depth_at = |x: u32, y: u32| -> f32 {
        let mut t = [7.0f32; 64 * 64];
        // SAFETY: 64 rows of 64 floats.
        assert_eq!(unsafe { pvr_backend_depth_resolve(id, t.as_mut_ptr(), 64, 64, 64) }, 0);
        t[(y * 64 + x) as usize]
    };
    let stencil_at = |x: u32, y: u32| -> u8 {
        let mut t = [7u8; 64 * 64];
        // SAFETY: 64 rows of 64 bytes.
        assert_eq!(unsafe { pvr_backend_stencil_resolve(id, t.as_mut_ptr(), 64, 64, 64) }, 0);
        t[(y * 64 + x) as usize]
    };
    assert_eq!(draw(&d), 0);
    /* the open frame still draws into it */
    // SAFETY: one float.
    let f = [0.5f32];
    assert_eq!(unsafe { pvr_backend_ds_write(id, 0, f.as_ptr().cast(), 0, 0, 1, 1, 1) }, -crate::util::EBUSY);
    assert_eq!(pvr_backend_flush(), 0);
    let buf = ds_of(&rig, id).expect("the object's buffer");
    with_platform(|p| {
        let a = p.allocs.get_mut(&buf.mem.gpu).expect("its allocation");
        // SAFETY: the backing holds 64x64 words.
        unsafe { (a.mem.as_mut_ptr() as *mut u32).add(5 * 64 + 7).write(0xcd00_0000) };
    });
    /* depth: a 2x2 rectangle at (3, 4) from rows of 3 floats */
    let src = [0.0f32, 0.25, 9.0, 0.5, 1.0, 9.0];
    // SAFETY: 2 rows of 3 floats, w 2 <= pitch 3.
    assert_eq!(unsafe { pvr_backend_ds_write(id, 0, src.as_ptr().cast(), 3, 4, 2, 2, 3) }, 0);
    assert_eq!(depth_at(3, 4), 0.0);
    assert_eq!(depth_at(4, 4), 4_194_304.0 / 16_777_215.0);
    assert_eq!(depth_at(3, 5), 8_388_608.0 / 16_777_215.0);
    assert_eq!(depth_at(4, 5), 1.0);
    assert_eq!(depth_at(5, 4), depth_at(60, 60), "outside the rectangle: as it was");
    assert!(rig.b().ds.iter().any(|s| s.planes[DEPTH].is_live()));
    /* stencil: 2x1 at (5, 5), the depth halves stay */
    let sten = [0x11u8, 0x22];
    let before = depth_at(6, 5);
    // SAFETY: one row of 2 bytes.
    assert_eq!(unsafe { pvr_backend_ds_write(id, 1, sten.as_ptr().cast(), 5, 5, 2, 1, 2) }, 0);
    assert_eq!((stencil_at(5, 5), stencil_at(6, 5), stencil_at(7, 5)), (0x11, 0x22, 0xcd));
    assert_eq!(depth_at(6, 5), before);
    assert_eq!(depth_at(3, 5), 8_388_608.0 / 16_777_215.0, "a stencil write leaves the depth");
    /* a bad plane, a rectangle outside the buffer (an object nothing holds
     * is staged: ds_write_into_an_object_no_frame_drew_into_is_staged) */
    // SAFETY: as above.
    unsafe {
        assert_eq!(pvr_backend_ds_write(id, 2, f.as_ptr().cast(), 0, 0, 1, 1, 1), -crate::util::EINVAL);
        assert_eq!(pvr_backend_ds_write(id, 0, f.as_ptr().cast(), 64, 0, 1, 1, 1), -crate::util::EINVAL);
    }
    /* an empty rectangle is the probe: 0 for a buffer that can be written,
     * and it writes nothing */
    let before = (depth_at(3, 4), stencil_at(5, 5));
    // SAFETY: an empty rectangle reads no element.
    assert_eq!(unsafe { pvr_backend_ds_write(id, 0, f.as_ptr().cast(), 0, 0, 0, 0, 0) }, 0);
    // SAFETY: as above.
    assert_eq!(unsafe { pvr_backend_ds_write(id, 1, f.as_ptr().cast(), 0, 0, 0, 0, 0) }, 0);
    assert_eq!((depth_at(3, 4), stencil_at(5, 5)), before);
}

/// A renderbuffer no frame has drawn into has no buffer: its planes are
/// staged (`ds_stage`, fbo-msaablit), so the probe and the write answer 0,
/// no buffer is allocated, and the resolves read what was written (depth
/// 1.0 and stencil 0 where nothing was). Once the staging entries are all
/// taken, another object's probe answers 1, as before (the GL core refuses
/// the blit), and deleting a staged object frees its entry.
#[test]
fn ds_write_into_an_object_no_frame_drew_into_is_staged() {
    let rig = Rig::new();
    let id = 0x0000_0066;
    let f = [0.5f32];
    let st = [0x5au8];
    // SAFETY: an empty rectangle reads no element; each write reads one element.
    unsafe {
        assert_eq!(pvr_backend_ds_write(id, 0, f.as_ptr().cast(), 0, 0, 0, 0, 0), 0);
        assert_eq!(pvr_backend_ds_write(id, 1, f.as_ptr().cast(), 0, 0, 0, 0, 0), 0);
        assert_eq!(pvr_backend_ds_write(id, 0, f.as_ptr().cast(), 1, 0, 1, 1, 1), 0);
        assert_eq!(pvr_backend_ds_write(id, 1, st.as_ptr().cast(), 1, 0, 1, 1, 1), 0);
    }
    assert!(ds_of(&rig, id).is_none(), "staged, not a buffer");
    let (mut d, mut s) = ([7.0f32; 6], [7u8; 6]);
    // SAFETY: 2 rows of 3 floats and of 3 bytes.
    unsafe {
        assert_eq!(pvr_backend_depth_resolve(id, d.as_mut_ptr(), 3, 2, 3), 0);
        assert_eq!(pvr_backend_stencil_resolve(id, s.as_mut_ptr(), 3, 2, 3), 0);
    }
    assert_eq!(d, [1.0, 8_388_608.0 / 16_777_215.0, 1.0, 1.0, 1.0, 1.0]);
    assert_eq!(s, [0, 0x5a, 0, 0, 0, 0]);
    /* every entry taken: a fifth object answers 1 */
    for k in 1..crate::pvr::ds_stage::STAGED_MAX as u32 {
        // SAFETY: one float.
        assert_eq!(unsafe { pvr_backend_ds_write(id + k, 0, f.as_ptr().cast(), 0, 0, 1, 1, 1) }, 0);
    }
    let other = id + crate::pvr::ds_stage::STAGED_MAX as u32;
    // SAFETY: as above.
    unsafe {
        assert_eq!(pvr_backend_ds_write(other, 0, f.as_ptr().cast(), 0, 0, 0, 0, 0), 1);
        assert_eq!(pvr_backend_ds_write(other, 0, f.as_ptr().cast(), 0, 0, 1, 1, 1), 1);
    }
    /* gone: the entry is free again, and the object reads nothing */
    pvr_backend_attachment_gone(id);
    // SAFETY: as above.
    unsafe {
        assert_eq!(pvr_backend_depth_resolve(id, d.as_mut_ptr(), 3, 2, 3), 1);
        assert_eq!(pvr_backend_ds_write(other, 0, f.as_ptr().cast(), 0, 0, 0, 0, 0), 0);
    }
}

/// A buffer whose plane held only a whole clear takes a write as live (the
/// clear value would otherwise be parked, and the write lost); a plane whose
/// buffer went away with only that clear value left answers -ENOMEM; a
/// stencil kept apart answers -ENOTSUP on both entries.
#[test]
fn ds_write_into_a_cleared_or_parked_plane_and_a_split_stencil() {
    let rig = Rig::new();
    let id = 0x0000_0064;
    let mut clear = fbo_draw(&rig, 0);
    (clear.depth_id, clear.stencil_id, clear.stencil_gen) = (id, id, 1);
    (clear.index_count, clear.do_clear_depth, clear.clear_depth) = (0, true, 0.25);
    assert_eq!(draw(&clear), 0);
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(ds_of(&rig, id).map(|s| s.planes[DEPTH].cleared_value().is_some()), Some(true));
    /* the rig has no ISP: store the clear as the ISP would */
    let buf = ds_of(&rig, id).expect("the object's buffer");
    with_platform(|p| {
        let a = p.allocs.get_mut(&buf.mem.gpu).expect("its allocation");
        // SAFETY: the backing holds 64x64 words.
        unsafe { core::slice::from_raw_parts_mut(a.mem.as_mut_ptr() as *mut u32, 64 * 64) }.fill(4_194_304);
    });
    let v = [1.0f32];
    // SAFETY: one float.
    assert_eq!(unsafe { pvr_backend_ds_write(id, 0, v.as_ptr().cast(), 2, 2, 1, 1, 1) }, 0);
    assert!(ds_of(&rig, id).is_some_and(|s| s.planes[DEPTH].is_live()));
    let mut t = [0f32; 64 * 64];
    // SAFETY: 64 rows of 64 floats.
    assert_eq!(unsafe { pvr_backend_depth_resolve(id, t.as_mut_ptr(), 64, 64, 64) }, 0);
    assert_eq!(
        (t[2 * 64 + 2], t[0], t[63 * 64 + 63]),
        (1.0, 4_194_304.0 / 16_777_215.0, 4_194_304.0 / 16_777_215.0),
        "the clear value outside the write"
    );
    /* a stencil of its own buffer (a depth object and another stencil object) */
    let (zid, sid) = (0x0000_0070, 0x0000_0071);
    let mut split = fbo_draw(&rig, 3);
    (split.depth_id, split.stencil_id, split.stencil_gen) = (zid, sid, 1);
    (split.stencil, split.stencil_write_mask) = (true, 0xff);
    assert_eq!(draw(&split), 0);
    assert_eq!(pvr_backend_flush(), 0);
    let mut s = [0u8; 64 * 64];
    // SAFETY: 64 rows of 64 bytes.
    assert_eq!(unsafe { pvr_backend_stencil_resolve(sid, s.as_mut_ptr(), 64, 64, 64) }, -crate::util::ENOTSUP);
    let b = [3u8];
    // SAFETY: one byte.
    assert_eq!(unsafe { pvr_backend_ds_write(sid, 1, b.as_ptr().cast(), 0, 0, 1, 1, 1) }, -crate::util::ENOTSUP);
    /* a clear value alone, its buffer given to other targets */
    let id2 = 0x0000_0065;
    let mut c2 = fbo_draw(&rig, 1);
    (c2.depth_id, c2.stencil_id, c2.stencil_gen) = (id2, id2, 1);
    (c2.index_count, c2.do_clear_depth, c2.clear_depth) = (0, true, 0.5);
    assert_eq!(draw(&c2), 0);
    assert_eq!(pvr_backend_flush(), 0);
    /* four slots hold the objects above: the draw past the table gives up the cleared one */
    let mut i = 4;
    while ds_of(&rig, id2).is_some() && i < 4 + 2 * N {
        assert_eq!(draw(&fbo_draw(&rig, i)), 0, "framebuffer {i}: {:?}", rig.logs());
        assert_eq!(pvr_backend_flush(), 0);
        i += 1;
    }
    assert!(ds_of(&rig, id2).is_none() && !rig.b().ds_parked.is_empty(), "{:?}", rig.logs());
    // SAFETY: one float.
    assert_eq!(unsafe { pvr_backend_ds_write(id2, 0, v.as_ptr().cast(), 0, 0, 1, 1, 1) }, -crate::util::ENOMEM);
    /* the probe says so too, so the GL core refuses before copying */
    // SAFETY: an empty rectangle reads no element.
    assert_eq!(unsafe { pvr_backend_ds_write(id2, 0, v.as_ptr().cast(), 0, 0, 0, 0, 0) }, -crate::util::ENOMEM);
}

/// The words of the backend's buffer `buf` (its CPU view: the rig's "GPU"
/// writes nothing into it).
fn ds_words(rig: &Rig, buf: &DsBuf) -> Vec<u32> {
    let _ = rig;
    with_platform(|p| {
        let a = p.allocs.get(&buf.mem.gpu).expect("its allocation");
        // SAFETY: the backing holds `buf.mem.size` bytes.
        unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, buf.mem.size / 4) }.to_vec()
    })
}

/// A draw that carries depth texels (`GlesDraw::depth_texels`: the CPU
/// wrote the depth texture after a kick stored its depth) puts them into
/// the buffer before its frame begins, as packed D24S8 depth at the
/// ZLS-aligned width (64 for the rig's 64x64 target) with each word's
/// stored stencil byte kept, and the frame loads the buffer: the draw
/// tests against the texels. The frame open on that target is submitted
/// first, the texels go in once, and `depth_resolve` reads them back
/// exactly (they are 24-bit depths; any other float is rounded to the
/// nearest one, the buffer's precision). A buffer no kick stored takes
/// depth 1.0 and stencil 0 around the texels, as a new frame would
/// initialise it.
///
/// Revert check: without `ds_seed_depth` the buffer keeps the stored words
/// and the resolve answers them.
#[test]
fn a_draw_with_depth_texels_loads_them_into_its_buffer() {
    let rig = Rig::new();
    let id = 0x4000_0064; /* a texture's id form */
    let mut d = fbo_draw(&rig, 0);
    d.depth_id = id;
    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    let buf = ds_of(&rig, id).expect("the object's buffer");
    with_platform(|p| {
        let a = p.allocs.get_mut(&buf.mem.gpu).expect("its allocation");
        let w = a.mem.as_mut_ptr() as *mut u32;
        for i in 0..64 * 64 {
            // SAFETY: the backing holds 64x64 words.
            unsafe { w.add(i).write(0xab12_3456) }; /* what the kick stored */
        }
    });
    /* 3 rows of 4 texels at a pitch of 5 (the fifth is padding), each a
     * 24-bit depth, as texels a resolve wrote are */
    let texels: Vec<f32> =
        (0..15u32).map(|i| if i % 5 == 4 { 9.0 } else { ds_retention::unorm24_depth(i * 0x11_1111 + 3) }).collect();
    (d.ds_w, d.ds_h, d.depth_texels, d.depth_texels_pitch) = (4, 3, texels.as_ptr(), 5);
    assert_eq!(draw(&d), 0, "{:?}", rig.logs());
    rig.reset_records();
    assert!(rig.b().frame_open && rig.b().load_depth, "the frame loads the buffer");
    let words = ds_words(&rig, &buf);
    for (x, y) in [(0, 0), (3, 0), (1, 1), (3, 2)] {
        let want = 0xab00_0000 | ds_retention::depth_unorm24(texels[y * 5 + x]);
        assert_eq!(words[y * 64 + x], want, "({x}, {y})");
    }
    assert_eq!((words[4], words[3 * 64]), (0xab12_3456, 0xab12_3456), "past the texels: as stored");
    let b = ds_of(&rig, id).expect("the object's buffer");
    assert!(b.valid && b.planes[DEPTH].is_live());
    /* the next draw of the frame carries nothing: the frame goes on */
    d.depth_texels = core::ptr::null();
    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.kicks().len(), 1, "one frame for both draws");
    let mut t = [7.0f32; 15];
    // SAFETY: 3 rows of 5 floats.
    assert_eq!(unsafe { pvr_backend_depth_resolve(id, t.as_mut_ptr(), 4, 3, 5) }, 0);
    let back: Vec<f32> = (0..15).map(|i| if i % 5 == 4 { 7.0 } else { texels[i] }).collect();
    assert_eq!(t.to_vec(), back, "the resolve answers the texels bit for bit");

    /* a frame open on the target is submitted before the texels go in */
    assert_eq!(draw(&d), 0);
    rig.reset_records();
    d.depth_texels = texels.as_ptr();
    assert_eq!(draw(&d), 0);
    assert_eq!(rig.kicks().len(), 1, "the open frame went first");

    /* a buffer no kick stored */
    let mut e = fbo_draw(&rig, 1);
    (e.depth_id, e.ds_w, e.ds_h, e.depth_texels, e.depth_texels_pitch) = (id + 1, 4, 3, texels.as_ptr(), 5);
    assert_eq!(draw(&e), 0, "{:?}", rig.logs());
    assert!(rig.b().load_depth, "loaded, not initialised");
    let fresh = ds_of(&rig, id + 1).expect("its buffer");
    let words = ds_words(&rig, &fresh);
    assert_eq!(words[64 + 2], ds_retention::depth_unorm24(texels[5 + 2]));
    assert_eq!((words[4], words[63 * 64 + 63]), (0x00ff_ffff, 0x00ff_ffff), "depth 1.0, stencil 0 around them");
}

/// The PowerVR's half of the stamp contract (`YakoglBackend::kick_id`,
/// pvr-depth-resolve): after a draw that returned 0, `kick_id()` names the
/// kick holding it, which is what the GL core moves the draw's stamps to.
/// glmark2 shadow's depth pass after the window's frame: the draw ends that
/// frame (another target and depth/stencil), submits it and opens its own,
/// so `kick_id()` is one larger across the draw, that kick is pending, and
/// `depth_resolve` answers -EBUSY for its depth until it is submitted. A
/// draw the open frame has no room for (the draw table full) splits inside
/// the backend: `kick_id()` after it again names the frame holding it.
#[test]
fn after_a_draw_the_kick_id_names_the_kick_holding_it() {
    let rig = Rig::new();
    assert_eq!(draw(&rig.draw(3)), 0);
    let window = pvr_backend_kick_id();
    assert!(rig.b().frame_open && pvr_backend_kick_pending(window));
    let id = 0x4000_0064; /* a texture's id form */
    let mut depth = fbo_draw(&rig, 1);
    depth.depth_id = id;
    assert_eq!(draw(&depth), 0);
    assert_eq!(rig.kicks().len(), 1, "the depth pass's draw submitted the window's frame");
    let pass = pvr_backend_kick_id();
    assert_eq!(pass, window + 1, "the depth pass is the next kick");
    assert!(rig.b().frame_open && pvr_backend_kick_pending(pass));
    assert_eq!(rig.b().frame_zs[0], id, "the open frame renders the depth");
    let mut t = [0f32; 1];
    // SAFETY: 1 row of 1 float.
    assert_eq!(unsafe { pvr_backend_depth_resolve(id, t.as_mut_ptr(), 1, 1, 1) }, -crate::util::EBUSY);
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(pvr_backend_finish(), 0);
    assert!(!pvr_backend_kick_pending(pass), "submitted and waited for");
    // SAFETY: as above.
    assert_ne!(unsafe { pvr_backend_depth_resolve(id, t.as_mut_ptr(), 1, 1, 1) }, -crate::util::EBUSY);

    /* a split inside the backend: the draw table's limit */
    let mut d = rig.draw(3);
    for _ in 0..MAX_DRAWS_PER_FRAME {
        assert_eq!(draw(&d), 0);
        d.do_clear = false;
    }
    let before = pvr_backend_kick_id();
    assert_eq!(draw(&d), 0);
    assert_eq!(rig.b().ndraws, 2, "the draw went into a new frame (load quad + the draw)");
    assert_eq!(pvr_backend_kick_id(), before + 1, "and kick_id() names it");
    assert!(rig.b().frame_open);
}

/// The GL core deleting framebuffer 0's depth renderbuffer frees its
/// buffer exactly, and the framebuffer past the table gets that slot.
#[test]
fn a_deleted_depth_object_gives_its_buffer_to_the_one_past_the_table() {
    let rig = Rig::new();
    let first = full_table_drawn(&rig);
    pvr_backend_attachment_gone(100);
    assert_eq!(rig.frees(), [first.mem.gpu], "object 100's buffer, and only it");
    assert_eq!(draw(&fbo_draw(&rig, N)), 0, "{:?}", rig.logs());
    assert_eq!(pvr_backend_flush(), 0);
    assert!(ds_of(&rig, 100 + N).is_some());
}

/// A whole depth clear with no draw after it leaves one value in the
/// buffer: its slot may go to the framebuffer past the table, and the value is kept
/// (parked). When framebuffer 0 draws again (after another object is
/// deleted, for room) its new buffer starts from that clear value, not
/// loaded and not 1.0.
#[test]
fn a_whole_depth_clear_frees_the_slot_and_the_clear_value_comes_back() {
    let rig = Rig::new();
    let first = full_table_drawn(&rig);
    let mut clear = fbo_draw(&rig, 0);
    (clear.index_count, clear.do_clear_depth, clear.clear_depth) = (0, true, 0.25);
    assert_eq!(draw(&clear), 0);
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(ds_of(&rig, 100).map(|s| s.planes[DEPTH]), Some(Plane::cleared(0.25f32.to_bits())));
    assert_eq!(draw(&fbo_draw(&rig, N)), 0, "the cleared buffer's slot is free: {:?}", rig.logs());
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.frees(), [first.mem.gpu]);
    assert_eq!(rig.b().ds_parked.len(), 1, "framebuffer 0's clear value is kept");
    assert_eq!(draw(&fbo_draw(&rig, 0)), -ENOMEM, "every slot holds depth again");
    pvr_backend_attachment_gone(101);
    rig.reset_records();
    let mut again = fbo_draw(&rig, 0);
    again.depth_write = false; /* a test against what is there */
    assert_eq!(draw(&again), 0, "{:?}", rig.logs());
    assert_eq!(rig.b().clear_depth, 0.25, "the new buffer starts from the parked clear value");
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.kicks()[0].0.frag.isp_zlsctl & ZLSCTL_ZLOADEN, 0, "initialised, not loaded");
    assert!(rig.b().ds_parked.is_empty());
    assert_eq!(
        ds_of(&rig, 100).map(|s| s.planes[DEPTH]),
        Some(Plane::cleared(0.25f32.to_bits())),
        "still only the clear"
    );
}

/* ---- a depth/stencil buffer that could not be allocated (review #6) ----------- */

/// A 64x64 target with a packed depth/stencil attachment (an FBO's `ds_id`),
/// drawn with no clear and no depth or stencil test.
fn ds_target(rig: &Rig) -> GlesDraw {
    let mut d = rig.draw(3);
    d.do_clear = false;
    d.ds_persist = true;
    d.ds_id = 0x0002_0003;
    d.depth_func = GLES_CMP_LESS;
    d
}

/// The refusal lines logged since the last call.
fn ds_refusals(rig: &Rig) -> Vec<String> {
    rig.logs().into_iter().filter(|l| l.contains("yakogl/pvr: draw refused: no depth/stencil buffer")).collect()
}

/// The finding: when the depth/stencil buffer could not be allocated, the
/// frame used to be built with `frame_ds` 0 -- no load, no store -- and a
/// depth-tested draw tested against on-chip values starting from the clear
/// (or 1.0), then lost what it wrote at the kick's end, with rc 0. Now it is
/// refused (-ENOMEM, the contract's "does not fit" row) with one named line
/// per frame and a count; a draw that uses no depth or stencil goes ahead;
/// the contents stay lost for a depth or stencil test until a clear covers
/// that half, per half.
#[test]
fn a_draw_that_tests_a_depth_buffer_that_could_not_be_allocated_is_refused() {
    let rig = Rig::new();
    let refused0 = pvr_backend_ds_refused();
    rig.logs();

    /* the next allocation is the depth/stencil buffer's: it fails */
    let mut d = ds_target(&rig);
    d.depth_test = true;
    d.depth_write = true;
    with_platform(|p| p.fail_alloc_in = 1);
    assert_eq!(draw(&d), -ENOMEM, "a depth-tested draw without a depth buffer");
    assert!(!rig.b().frame_open, "the refused draw opened no frame");
    let lines = ds_refusals(&rig);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("for a 64x64 target; it tests or clears depth"), "{lines:?}");
    assert!(lines[0].contains(&format!("({} refused so far)", refused0 + 1)), "the count: {lines:?}");
    /* a clear of it is refused the same way, and within one frame the line
     * is not repeated */
    let mut clear = ds_target(&rig);
    (clear.index_count, clear.do_clear_depth, clear.do_clear_stencil) = (0, true, true);
    with_platform(|p| p.fail_alloc_in = 1);
    assert_eq!(draw(&clear), -ENOMEM, "a depth/stencil clear without a buffer");
    assert!(ds_refusals(&rig).is_empty(), "one line per frame");
    assert_eq!(pvr_backend_ds_refused(), refused0 + 2, "the count has every refusal");

    /* the same target, no depth or stencil test: drawn, without a buffer */
    with_platform(|p| p.fail_alloc_in = 1);
    assert_eq!(draw(&ds_target(&rig)), 0, "a draw that uses no depth/stencil goes ahead");
    assert_eq!(rig.b().frame_ds, DsStore::NoMemory, "no memory, not no attachment");
    assert_eq!(pvr_backend_flush(), 0);
    let k = rig.kicks();
    assert_eq!(k.len(), 1);
    assert_eq!(k[0].0.frag.cmd_flags & FRAG_FLAGS_DEPTHBUFFER, 0, "that kick keeps no depth");

    /* memory is back, but what the attachment held is gone: a depth test
     * without a clear is still refused (a new frame: logged again) */
    assert_eq!(draw(&d), -ENOMEM, "the lost depth sticks to the attachment");
    let lines = ds_refusals(&rig);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("it tests depth that was lost with its buffer"), "{lines:?}");
    /* a scissored depth clear covers part of it: still lost */
    let mut part = ds_target(&rig);
    (part.index_count, part.do_clear_depth, part.clear_quad) = (0, true, true);
    (part.scissor, part.scissor_rect) = (true, [0, 0, 8, 8]);
    assert_eq!(draw(&part), 0, "a partial clear of a buffer that exists is drawn");
    assert_eq!(draw(&d), -ENOMEM, "a partial clear does not make the depth defined");

    /* a full depth clear fused into the draw: the target renders again */
    d.do_clear_depth = true;
    assert_eq!(draw(&d), 0, "a covering depth clear, then the depth-tested draw");
    d.do_clear_depth = false;
    assert_eq!(draw(&d), 0, "and later draws test it");
    /* the packed buffer's stencil was lost too, and only depth was cleared */
    let mut st = ds_target(&rig);
    (st.stencil, st.stencil_func) = (true, GLES_CMP_EQUAL);
    assert_eq!(draw(&st), -ENOMEM, "the stencil half is still lost");
    st.do_clear_stencil = true;
    st.clear_stencil_write_mask = 0xff;
    assert_eq!(draw(&st), 0, "a covering stencil clear, then the stencil-tested draw");
    st.do_clear_stencil = false;
    assert_eq!(draw(&st), 0);
    assert_eq!(rig.b().nds_lost, 0, "nothing is remembered lost");
    assert_eq!(pvr_backend_flush(), 0);
    assert_ne!(rig.kicks().last().unwrap().0.frag.cmd_flags & FRAG_FLAGS_DEPTHBUFFER, 0, "a kick with depth");
    assert_eq!(pvr_backend_ds_refused(), refused0 + 5);
}

/// A target with no depth/stencil attachment is not a target whose buffer
/// could not be allocated: its depth-tested draw (which the GL core sends
/// only with an attachment, so this is the backend's own guard) is drawn.
#[test]
fn a_target_without_a_depth_attachment_is_not_refused() {
    let rig = Rig::new();
    let refused0 = pvr_backend_ds_refused();
    let mut d = rig.draw(3);
    d.depth_test = true;
    assert_eq!(draw(&d), 0);
    assert_eq!(rig.b().frame_ds, DsStore::NoAttachment);
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(pvr_backend_ds_refused(), refused0);
}

/// Apart (the default): a stencil object whose buffer could not be
/// allocated refuses a stencil test; the depth, which has its buffer, is
/// tested.
#[test]
fn a_separate_stencil_that_could_not_be_allocated_refuses_only_the_stencil_test() {
    let rig = Rig::new();
    let mut d = ds_target(&rig);
    (d.depth_id, d.depth_gen, d.stencil_id, d.stencil_gen) = (12, 1, 13, 1);
    d.depth_test = true;
    /* the depth's allocation succeeds, the stencil's (the second) fails */
    with_platform(|p| p.fail_alloc_in = 2);
    assert_eq!(draw(&d), 0, "a depth test with the depth buffer there");
    assert!(rig.b().frame_ds.buf().is_some());
    assert_eq!(rig.b().frame_s, DsStore::NoMemory);
    d.stencil = true;
    assert_eq!(draw(&d), -ENOMEM, "a stencil test without the stencil's buffer");
    assert_eq!(pvr_backend_flush(), 0);
}

/// At the GL level: glClear(GL_DEPTH_BUFFER_BIT) on the window surface, whose
/// depth/stencil buffer could not be allocated, is GL_OUT_OF_MEMORY (the
/// clear is fused into the kick glFlush makes, so it is refused as a draw).
#[test]
fn a_gl_depth_clear_without_a_depth_buffer_is_out_of_memory() {
    use crate::gl::consts::*;
    let rig = Rig::new();
    // SAFETY: serialised by the rig's TestGl; TestGl's drop resets the table.
    unsafe { crate::backend::g_backend = &yakogl_backend_pvr };
    rig.logs();
    with_platform(|p| p.fail_alloc_in = 1);
    // SAFETY: plain GL calls on the rig's context.
    unsafe {
        crate::gl::state::glClear(GL_DEPTH_BUFFER_BIT);
        crate::gl::state::glFlush();
    }
    assert_eq!(rig.gl.error(), GL_OUT_OF_MEMORY);
    let lines = ds_refusals(&rig);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("it tests or clears depth"), "{lines:?}");
    assert!(rig.kicks().is_empty(), "nothing was kicked");
    /* with memory: the same clear is kicked */
    // SAFETY: as above.
    unsafe {
        crate::gl::state::glClear(GL_DEPTH_BUFFER_BIT);
        crate::gl::state::glFlush();
    }
    assert_eq!(rig.gl.error(), GL_NO_ERROR);
    assert_eq!(rig.kicks().len(), 1);
}

#[test]
fn a_sampler_image_address_outside_the_heaps_is_reported() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.textures[0] = GlesTextureBind {
        unit: 0,
        base_gpu: 0x1000,
        width: 4,
        height: 4,
        stride_texels: 4,
        mip_levels: 1,
        ..GlesTextureBind::ZERO
    };
    d.num_textures = 1;

    assert_eq!(draw(&d), 0);
    assert!(rig.logs().iter().any(|l| l.contains("image address 0x1000 is not a heap address")), "{:?}", rig.logs());
}

#[test]
fn the_overhead_counters_report_the_drivers_own_quads() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.do_clear = false; /* the frame opens with a colour-load quad */

    let before = overhead();
    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    let after = overhead();
    assert_eq!((after.0 - before.0, after.1 - before.1), (1, 0));
}

/// `pvr_backend_overhead` as a pair. The counters are totals that survive a
/// backend init, so a test compares two readings.
fn overhead() -> (u32, u32) {
    let (mut quads, mut splits) = (0u32, 0u32);

    // SAFETY: both pointers are valid for a write.
    unsafe { pvr_backend_overhead(&mut quads, &mut splits) };
    (quads, splits)
}

/* ---- glClear the background object cannot carry out -------------------------- */

#[test]
fn a_clear_quad_is_an_object_of_the_frame_and_not_its_background() {
    /* A scissored clear cannot be the ISP background object (that covers the
     * whole target and has no scissor), so the GL core sends it as
     * GlesDraw::clear_quad and the backend draws a full-screen quad with the
     * clear's scissor instead. It joins the frame: it must not clear the
     * frame's background and must not force a flush. */
    let rig = Rig::new();
    let mut first = rig.draw(3);
    first.do_clear = false;
    assert_eq!(draw(&first), 0, "a plain draw opens the frame");
    assert!(!rig.b().frame_cleared);

    let mut cq = rig.draw(0);
    cq.clear_quad = true;
    cq.do_clear = true;
    cq.clear_rgba = [1.0, 0.0, 0.0, 1.0];
    cq.scissor = true;
    cq.scissor_rect = [4, 5, 6, 7];
    assert_eq!(draw(&cq), 0);

    assert_eq!(rig.kicks().len(), 0, "the clear quad did not end the frame");
    assert!(!rig.b().frame_cleared, "and did not become the frame's background clear");
    /* the frame's colour-load quad (6), the draw (3), then the clear quad (6) */
    let counts: Vec<u32> = rig.index_lists().iter().map(|l| l.2).collect();
    assert_eq!(counts, [6, 3, 6]);
    /* and only the clear quad carries a scissor box */
    let sc: Vec<u32> = rig.ppp().iter().map(|s| s.scissor_enable as u32).collect();
    assert_eq!(sc, [0, 0, 1], "the load quad and the draw have none, the clear quad does");
}

#[test]
fn a_masked_scissored_clear_draws_the_masked_program_in_the_clears_box() {
    /* dEQP color_clear masked_scissored_rgb/rgba: the masked program, and
     * the scissor box the clear was issued with (the GL core puts it in the
     * draw's scissor fields for a clear quad, draw.rs plan_clear), not the
     * whole target. */
    let rig = Rig::new();
    let mut cq = rig.draw(0);
    cq.clear_quad = true;
    cq.do_clear = true;
    cq.clear_rgba = [1.0, 0.5, 0.25, 1.0];
    cq.clear_color_mask = 0b0011;
    cq.scissor = true;
    cq.scissor_rect = [4, 5, 6, 7];
    assert_eq!(draw(&cq), 0);
    let fl = rig.fbload();
    let i = clear_masked_index(0, 0b0011).expect("a partial mask");
    assert_eq!(fl.load_draw.fs, &fl.clear_mask_sh[i] as *const ShcShader, "the program for R and G");
    assert!(fl.load_draw.scissor, "the quad is scissored");
    assert_eq!(fl.load_draw.scissor_rect, [4, 5, 6, 7], "to the clear's box");
    let sc: Vec<u32> = rig.ppp().iter().map(|s| s.scissor_enable as u32).collect();
    assert_eq!(sc.last(), Some(&1), "and the PPP state it records enables the scissor: {sc:?}");
}

#[test]
fn a_clear_quad_that_opens_a_frame_leaves_the_background_clear_alone() {
    let rig = Rig::new();
    let mut cq = rig.draw(0);
    cq.clear_quad = true;
    cq.do_clear = true;
    cq.clear_rgba = [0.0, 1.0, 0.0, 1.0];
    cq.scissor = true;
    cq.scissor_rect = [1, 1, 2, 2];
    assert_eq!(draw(&cq), 0);

    let b = rig.b();
    assert!(!b.frame_cleared, "the frame starts from memory: the quad writes the pixels");
    assert_eq!(b.clear_depth, 1.0, "no background depth clear either");
    assert_eq!(b.clear_stencil, 0);
    /* the colour-load quad opens the frame, then the clear quad */
    let counts: Vec<u32> = rig.index_lists().iter().map(|l| l.2).collect();
    assert_eq!(counts, [6, 6]);
    assert_eq!(b.frame_quads, 1, "only the load quad counts as the frame's own");
}

/* ---- a whole-target clear after the frame's objects (issue #29933) ----------- */

/// The rig's draw into a target with the window's depth/stencil buffer.
fn ds_draw(rig: &Rig, count: u32) -> GlesDraw {
    let mut d = rig.draw(count);
    d.ds_persist = true;
    d.ds_id = 1;
    (d.depth_id, d.stencil_id) = (1, 1);
    (d.ds_w, d.ds_h) = (d.target_w, d.target_h);
    d
}

/// Draw, clear the buffers `bits` names (colour, depth, stencil) with no
/// scissor, then draw again: one frame, the clear a quad between the two
/// draws that writes the clear values over the whole target. Returns the
/// clear quad's PPP state and the GlesDraw it was recorded from.
fn clear_between_draws(
    rig: &Rig,
    (c, z, s): (bool, bool, bool),
    tweak: impl Fn(&mut GlesDraw),
) -> (PvrPppState, GlesDraw) {
    let first = ds_draw(rig, 3);
    assert_eq!(draw(&first), 0, "the first draw opens the frame from its clear");
    let mut clear = ds_draw(rig, 0);
    (clear.do_clear, clear.do_clear_depth, clear.do_clear_stencil) = (c, z, s);
    clear.clear_rgba = [0.25, 0.5, 0.75, 1.0];
    clear.clear_depth = 0.375;
    clear.clear_stencil = 0x5a;
    clear.clear_stencil_write_mask = if s { 0xff } else { 0 };
    tweak(&mut clear);
    assert_eq!(draw(&clear), 0);
    let quad = rig.fbload().load_draw;
    let second = GlesDraw { do_clear: false, ..ds_draw(rig, 3) };
    assert_eq!(draw(&second), 0);
    assert_eq!(rig.kicks().len(), 0, "the clear did not end the frame");
    /* the frame's depth/stencil initialisation quad ([`record_frame_quad`]),
     * the draw, the clear quad, the draw */
    let counts: Vec<u32> = rig.index_lists().iter().map(|l| l.2).collect();
    assert_eq!(counts, [6, 3, 6, 3], "draw, the clear quad, draw");
    let ppp = rig.ppp();
    assert_eq!(ppp.len(), 4);
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.kicks().len(), 1, "one kick for the whole frame");
    (ppp[2], quad)
}

#[test]
fn a_full_clear_after_a_draw_is_a_clear_quad_in_the_frame() {
    for bits in [(true, false, false), (false, true, false), (false, false, true), (true, true, true)] {
        let rig = Rig::new();
        let (st, q) = clear_between_draws(&rig, bits, |_| {});
        let (c, z, s) = bits;
        let b = rig.b();
        assert!(!b.frame_cleared || b.clear_rgba != [0.25, 0.5, 0.75, 1.0], "{bits:?}: not the background clear");
        /* the whole target, no scissor */
        assert_eq!(st.scissor_enable, 0, "{bits:?}");
        assert_eq!((q.viewport[2], q.viewport[3]), (64, 64), "{bits:?}");
        /* colour: written by the clear program for every channel */
        assert_eq!(st.color_write_disable != 0, !c, "{bits:?}");
        if c {
            assert_eq!(q.color_mask, 0xf, "{bits:?}");
            let fl = rig.fbload();
            assert_eq!(fl.clear_pack, clear_uniform(GLES_SURF_RGBA8888, &[0.25, 0.5, 0.75, 1.0]), "{bits:?}");
        }
        /* depth: ALWAYS and written, at the clear depth */
        if z {
            assert_eq!((st.depth_cmp, st.depth_write), (PVR_TA_CMPMODE_ALWAYS, 1), "{bits:?}");
            assert_eq!(q.depth_range, [0.375, 0.375], "{bits:?}");
        } else {
            assert_eq!(st.depth_write, 0, "{bits:?}");
        }
        /* stencil: ALWAYS, REPLACE with the clear value, every bit */
        if s {
            assert_eq!(st.stencil_cmp, PVR_TA_CMPMODE_ALWAYS, "{bits:?}");
            assert_eq!(st.stencil_ref, 0x5a, "{bits:?}");
            assert_eq!(
                (st.stencil_sop_fail, st.stencil_sop_dfail, st.stencil_sop_pass),
                (PVR_TA_STENCILOP_REPLACE, PVR_TA_STENCILOP_REPLACE, PVR_TA_STENCILOP_REPLACE),
                "{bits:?}"
            );
            assert_eq!(st.stencil_write_mask, 0xff, "{bits:?}");
        } else {
            assert!(!q.stencil, "{bits:?}");
        }
        /* the planes it cleared count as written: the kick stores them */
        assert!(!z || b.frame_wrote[DEPTH], "{bits:?}");
        assert!(!s || b.frame_wrote[STENCIL], "{bits:?}");
    }
}

#[test]
fn a_full_clear_after_a_draw_keeps_its_write_masks() {
    /* glColorMask(1,0,1,0) at the glClear: the masked clear program for R
     * and B, in the same quad as the depth and stencil */
    let rig = Rig::new();
    let (st, q) = clear_between_draws(&rig, (true, true, true), |d| d.clear_color_mask = 0b0101);
    let fl = rig.fbload();
    let i = clear_masked_index(0, 0b0101).expect("a partial mask");
    assert_eq!(q.fs, &fl.clear_mask_sh[i] as *const ShcShader, "the program for R and B");
    assert_eq!(q.color_mask, 0b0101);
    assert_eq!((st.depth_cmp, st.depth_write), (PVR_TA_CMPMODE_ALWAYS, 1));
    assert_eq!(st.stencil_ref, 0x5a);
    drop(rig); /* one rig at a time: it holds the backend */
    /* a clear fused into a draw carries its own masks: the draw's 0x0f
     * stencil write mask is not the clear's 0xff */
    let rig = Rig::new();
    let first = ds_draw(&rig, 3);
    assert_eq!(draw(&first), 0);
    let mut fused = ds_draw(&rig, 3);
    (fused.do_clear, fused.do_clear_stencil) = (false, true);
    fused.clear_stencil = 3;
    fused.clear_stencil_write_mask = 0xff;
    (fused.stencil, fused.stencil_write_mask, fused.stencil_back_write_mask) = (true, 0x0f, 0x0f);
    assert_eq!(draw(&fused), 0);
    let ppp = rig.ppp();
    let counts: Vec<u32> = rig.index_lists().iter().map(|l| l.2).collect();
    assert_eq!(counts, [6, 3, 6, 3], "the init quad, draw, the clear quad, then the draw it was fused into");
    assert_eq!((ppp[2].stencil_ref, ppp[2].stencil_write_mask), (3, 0xff), "the clear's mask");
    assert_eq!(ppp[3].stencil_write_mask, 0x0f, "the draw's own");
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.kicks().len(), 1);
}

#[test]
fn a_full_clear_after_a_draw_still_ends_a_frame_it_cannot_join() {
    /* a frame of several colour attachments: the background clear writes
     * each, the clear quad does not always (`clear_joins_frame`) */
    let rig = Rig::new();
    let mut d = rig.draw(3);
    let a = d.target_gpu;
    d.num_targets = 2;
    d.targets[0] = GlesDrawTarget { gpu: a, w: 64, h: 64, format: GLES_SURF_RGBA8888, out_shift: 0 };
    d.targets[1] =
        GlesDrawTarget { gpu: HEAP_GENERAL_BASE + 0x2100_0000, w: 64, h: 64, format: GLES_SURF_RGBA8888, out_shift: 0 };
    assert_eq!(draw(&d), 0);
    assert_eq!(draw(&GlesDraw { index_count: 0, ..d }), 0);
    assert_eq!(rig.kicks().len(), 1, "the clear ended the frame of two attachments");
    assert_eq!(pvr_backend_flush(), 0);
    drop(rig); /* one rig at a time: it holds the backend */

    /* a frame whose draw table is full: the clear quad would not fit */
    let rig = Rig::new();
    let first = rig.draw(3);
    assert_eq!(draw(&first), 0);
    rig.b().ndraws = MAX_DRAWS_PER_FRAME;
    assert!(!clear_joins_frame(rig.b(), &GlesDraw { index_count: 0, ..first }));
    rig.b().ndraws = 1;
    assert!(clear_joins_frame(rig.b(), &GlesDraw { index_count: 0, ..first }), "the control");
    drop(rig);

    /* a clear before any object of the frame stays its background clear */
    let rig = Rig::new();
    let mut z = ds_draw(&rig, 0);
    (z.do_clear, z.do_clear_depth) = (true, true);
    assert_eq!(draw(&z), 0);
    assert!(!clear_joins_frame(rig.b(), &z), "only the frame's own quads are ahead of it");
}

/* ---- clipping against the near and far planes -------------------------------- */

#[test]
fn near_far_clipping_is_on_by_default() {
    /* GL ES 2.0 2.11 clips against all six planes and ES 2.0 has no depth
     * clamp, so an application that asks for nothing must get near and far
     * clipping. It was off for a while because FRONT_REAR appeared to
     * over-clip: dEQP's clip_z cases rendered a sliver of the reference, the
     * shape you get when the hardware clips 0 <= z <= w and GL wants
     * -w <= z <= w. The volume turned out to be chosen by CR_PPP_CTRL bit 0,
     * which we had inherited clear from Mesa (a Vulkan driver, and Vulkan
     * clips 0 <= z <= w); with it set, measured on silicon by z_probe, the TA
     * clips GL's volume and FRONT_REAR is simply correct. */
    let rig = Rig::new();
    let d = rig.draw(3);

    assert_eq!(draw(&d), 0);
    let ppp = rig.ppp();
    assert!(!ppp.is_empty(), "the draw emitted PPP state");
    for (i, st) in ppp.iter().enumerate() {
        if st.pretransform != 0 {
            continue; /* the rig's screen-space template clips nothing */
        }
        assert_eq!(st.clip_mode, PVR_TA_CLIP_MODE_FRONT_REAR, "PPP block {i}");
    }
}

#[test]
fn the_clip_space_ppp_ctrl_selects_gls_clip_volume() {
    /* CR_PPP_CTRL bit 0 ("opengl") is what makes the TA clip -w <= z <= w
     * rather than Vulkan's 0 <= z <= w, and bit 9 (fixed_point_format) is
     * what makes the PSG read our VS position format. Both have to be set:
     * bit 9 alone was Mesa's 0x202, which is where the wrong volume came
     * from, and bit 0 alone is the DDK's 0x3, which goes with ITS coordinate
     * format and would make the PSG misread ours. */
    let rig = Rig::new();
    let d = rig.draw(3);

    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0); /* draws are recorded; the flush kicks */
    let kicks = rig.kicks();
    assert!(!kicks.is_empty(), "the flush submitted a kick");
    for (i, (k, _)) in kicks.iter().enumerate() {
        assert_eq!(k.geom.ppp_ctrl & 1, 1, "kick {i}: opengl (bit 0), GL's clip volume");
        assert_eq!(k.geom.ppp_ctrl & (1 << 9), 1 << 9, "kick {i}: fixed_point_format (bit 9)");
    }
}

#[cfg(feature = "test-knobs")]
#[test]
fn the_knob_selects_each_clip_mode() {
    /* z_probe and gl_test case 62 pass these values, so 1 and 2 have to keep
     * meaning what they meant when those were measured. */
    let rig = Rig::new();
    let d = rig.draw(3);

    /* the last PPP block of the kick that is not the pretransform's */
    let clip_mode = || rig.ppp().iter().filter(|st| st.pretransform == 0).map(|st| st.clip_mode).next_back();

    pvr_backend_set_option(PVR_BACKEND_OPT_DEPTH_CLIP, PVR_DEPTH_CLIP_FRONT_REAR);
    assert_eq!(draw(&d), 0);
    assert_eq!(clip_mode(), Some(PVR_TA_CLIP_MODE_FRONT_REAR), "1: GL's near and far planes");

    pvr_backend_set_option(PVR_BACKEND_OPT_DEPTH_CLIP, PVR_DEPTH_CLIP_FRONT_REAR_DEPTH);
    assert_eq!(draw(&d), 0);
    assert_eq!(clip_mode(), Some(PVR_TA_CLIP_MODE_FRONT_REAR_DEPTH), "2: clipping against depth");

    /* off is explicit now that the conformant setting is the default */
    pvr_backend_set_option(PVR_BACKEND_OPT_DEPTH_CLIP, PVR_DEPTH_CLIP_OFF);
    assert_eq!(draw(&d), 0);
    assert_eq!(clip_mode(), Some(PVR_TA_CLIP_MODE_NONE), "3: off, for bring-up");

    /* put the default back for the tests that follow -- and check it is the
     * conformant one, which is the behaviour change this commit is about */
    pvr_backend_set_option(PVR_BACKEND_OPT_DEPTH_CLIP, 0);
    assert_eq!(draw(&d), 0);
    assert_eq!(clip_mode(), Some(PVR_TA_CLIP_MODE_FRONT_REAR), "0: the default, on");
}

#[test]
fn a_draw_is_clipped_to_its_viewport_even_with_the_scissor_test_off() {
    /* GL clips a primitive at the view volume, and the viewport transform
     * maps that volume onto the viewport rectangle -- so nothing GL draws
     * lands outside the viewport. The hardware clipper works to a guard band
     * rather than exactly at the volume, which is a performance feature and
     * fine, but then something has to bound rasterisation to the viewport.
     * Only the scissor path did, so with GL_SCISSOR_TEST off a primitive with
     * a vertex far outside was rasterised past the viewport edge -- a border
     * strip on exactly the side the vertex went out.
     *
     * Clipping to the viewport can never drop a fragment GL asks for, so this
     * holds whatever the guard band turns out to be. */
    let rig = Rig::new();
    let mut d = rig.draw(3);

    d.viewport = [8, 12, 20, 24]; /* a sub-rectangle of the 64x64 target */
    assert!(!d.scissor, "the scissor test is off");
    assert_eq!(draw(&d), 0);

    let st = rig.ppp().into_iter().rfind(|s| s.pretransform == 0).expect("a PPP block");
    assert_eq!(st.clip_enable, 1, "the viewport bounds rasterisation");
    /* the region clip is in REGION_CLIP_PIXELS tiles, top-down; the draw is
     * not flipped, so GL y is the top-down y */
    assert_eq!(st.clip_left, 8 / REGION_CLIP_PIXELS);
    assert_eq!(st.clip_right, (8 + 20 - 1) / REGION_CLIP_PIXELS);
    assert_eq!(st.clip_top, 12 / REGION_CLIP_PIXELS);
    assert_eq!(st.clip_bottom, (12 + 24 - 1) / REGION_CLIP_PIXELS);
}

#[test]
fn no_draw_reaches_the_ppp_with_an_inverted_region_clip() {
    /* A box wholly outside the target used to come out inverted (top below
     * bottom after the y flip) and went to TA_REGION_CLIP as such; the
     * firmware then never started the kick's geometry phase and the GPU
     * wedged (AM62P 2026-09-24: glScissor(0, -200, 100, 50) + glClear on a
     * 256x256 target, and dEQP color_clear.complex_rgb on its first kick).
     * The rule, for every box: a region clip that is emitted is not inverted. */
    let rig = Rig::new();
    let vals = [-300, -64, -40, -1, 0, 1, 20, 63, 64, 100];
    let sizes = [0, 1, 8, 30, 64, 200];
    let mut emitted = 0;
    for flip in [false, true] {
        for &x in &vals {
            for &y in &vals {
                for &w in &sizes {
                    for &h in &sizes {
                        rig.reset_records();
                        let mut d = rig.draw(3);
                        d.flip_y = flip;
                        d.scissor = true;
                        d.scissor_rect = [x, y, w, h];
                        assert_eq!(draw(&d), 0, "box {x},{y} {w}x{h} flip {flip}");
                        for st in rig.ppp().iter().filter(|s| s.pretransform == 0 && s.clip_enable != 0) {
                            emitted += 1;
                            assert!(
                                st.clip_left <= st.clip_right && st.clip_top <= st.clip_bottom,
                                "box {x},{y} {w}x{h} flip {flip}: region clip l{} r{} t{} b{}",
                                st.clip_left,
                                st.clip_right,
                                st.clip_top,
                                st.clip_bottom
                            );
                        }
                    }
                }
            }
        }
    }
    /* the sweep reached the clip path, not only the early return */
    assert!(emitted > 1000, "only {emitted} clipped blocks checked");
}

#[test]
fn a_draw_whose_box_misses_the_target_is_recorded_as_nothing() {
    let rig = Rig::new();
    /* wholly above (after the flip), below, left and right of the 64x64 target */
    for (rect, flip) in
        [([0, -200, 32, 50], true), ([0, 100, 32, 50], false), ([-200, 0, 50, 32], false), ([100, 0, 50, 32], true)]
    {
        rig.reset_records();
        let mut d = rig.draw(3);
        d.do_clear = false;
        d.flip_y = flip;
        d.scissor = true;
        d.scissor_rect = rect;
        let before = rig.b().draws_empty_box;
        assert_eq!(draw(&d), 0, "{rect:?}");
        assert_eq!(rig.b().draws_empty_box, before + 1, "{rect:?}: recorded as nothing");
        /* the frame's own full-target load quad may be there; the draw is not */
        assert!(rig.ppp().iter().all(|s| s.clip_enable == 0), "{rect:?}: no clipped block");
    }
    /* and one that overlaps by a pixel is drawn */
    rig.reset_records();
    let mut d = rig.draw(3);
    d.do_clear = false;
    d.scissor = true;
    d.scissor_rect = [63, 63, 10, 10];
    let before = rig.b().draws_empty_box;
    assert_eq!(draw(&d), 0);
    assert_eq!(rig.b().draws_empty_box, before, "the overlapping box is drawn");
    assert!(rig.ppp().iter().any(|s| s.clip_enable != 0), "and clipped to its pixel");
}

#[test]
fn the_scissor_narrows_the_viewport_rather_than_replacing_it() {
    /* With both, the clip is their intersection: GL applies the scissor on
     * top of the viewport, it does not widen it. */
    let rig = Rig::new();
    let mut d = rig.draw(3);

    d.viewport = [10, 10, 40, 40]; /* 10..50 */
    d.scissor = true;
    d.scissor_rect = [0, 20, 64, 8]; /* x covers everything, y 20..28 */
    assert_eq!(draw(&d), 0);

    let st = rig.ppp().into_iter().rfind(|s| s.pretransform == 0).expect("a PPP block");
    assert_eq!(st.clip_enable, 1);
    assert_eq!(st.clip_left, 10 / REGION_CLIP_PIXELS, "x from the viewport, which is narrower");
    assert_eq!(st.clip_right, (10 + 40 - 1) / REGION_CLIP_PIXELS);
    assert_eq!(st.clip_top, 20 / REGION_CLIP_PIXELS, "y from the scissor, which is narrower");
    assert_eq!(st.clip_bottom, (20 + 8 - 1) / REGION_CLIP_PIXELS);
}

#[test]
fn a_full_target_viewport_still_emits_no_region_clip() {
    /* The common case, and the one every sample and gl_test case takes: a
     * viewport covering the whole target with the scissor off. Nothing can be
     * drawn outside the target, so there is nothing to clip away and the
     * block is the one it always was. This is what keeps the viewport clip
     * from churning every draw's command stream. */
    let rig = Rig::new();
    let d = rig.draw(3); /* the rig's viewport is the whole 64x64 target */

    assert_eq!(d.viewport, [0, 0, 64, 64]);
    assert!(!d.scissor);
    assert_eq!(draw(&d), 0);

    let st = rig.ppp().into_iter().rfind(|s| s.pretransform == 0).expect("a PPP block");
    assert_eq!(st.clip_enable, 0, "nothing to clip");
    assert_eq!(st.scissor_enable, 0, "and no ISP scissor entry spent on it");
}

/// The PowerVR clear quad carries the SURFACE as its viewport, never the
/// application's.
///
/// The same defect class the GC7000 backend had (a clear is a full-screen quad
/// in clip space, and the viewport transform maps clip space onto the viewport
/// rectangle, so a clear put through the application's viewport clears only
/// that rectangle). This backend is immune by construction and this test is
/// what keeps it so: `record_clear_quad` builds a FRESH `GlesDraw::ZERO` and
/// sets `viewport[2..4]` to the target's size, rather than inheriting the
/// application's draw state the way the GC7000 path did.
///
/// That structural difference is the whole reason one backend had the bug and
/// the other did not, and it is the thing a later refactor would undo without
/// noticing.
#[test]
fn a_clear_quad_spans_the_surface_and_not_the_applications_viewport() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.viewport = [16, 8, 32, 16];
    d.do_clear = true;
    /* the quad path: a clear the background object cannot carry out */
    d.clear_quad = true;
    d.scissor = true;
    d.scissor_rect = [4, 4, 8, 8];

    assert_eq!(draw(&d), 0);

    // SAFETY: serialised by the rig; no entry point is running.
    let ld = unsafe { &PVR.get().fbload.load_draw };
    assert_eq!(ld.viewport, [0, 0, 64, 64], "the clear spans the target, not the application's viewport");
    /* and the scissor DOES reach it: ES 2.0 3.7.3 lists the scissor test as
     * affecting a clear, which is the half that must keep working. */
    assert!(ld.scissor, "a scissored clear stays scissored");
    assert_eq!(ld.scissor_rect, [4, 4, 8, 8]);
}

#[cfg(feature = "test-knobs")]
#[test]
fn the_pbe_twiddle_probe_sets_the_memlayout_and_log2_sizes_and_is_off_by_default() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.target_w = 16;
    d.target_h = 8;
    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    pvr_backend_set_option(PVR_BACKEND_OPT_PBE_TWIDDLE, 1);
    let rc = (draw(&d), pvr_backend_flush());
    pvr_backend_set_option(PVR_BACKEND_OPT_PBE_TWIDDLE, 0);
    assert_eq!(rc, (0, 0));
    let kicks = rig.kicks();
    let (lin, tw) = (kicks[0].0, kicks[1].0);
    assert_eq!((lin.frag.pbe_word[0][0] >> 32) & 3, 0, "LINEAR by default");
    assert_eq!(lin.frag.pbe_word[0][1] >> 60, 0);
    assert_eq!((tw.frag.pbe_word[0][0] >> 32) & 3, 1, "TWIDDLE_2D");
    assert_eq!(tw.frag.pbe_word[0][1] >> 60, 4, "size_x = log2 16");
    assert_eq!((tw.frag.pbe_word[0][1] >> 28) & 0xf, 3, "size_y = log2 8");
    assert_eq!(tw.frag.pbe_word[0][1] & 0x3fff, 7, "maxclip_y unchanged");
    assert_eq!((tw.frag.pbe_word[0][1] >> 32) & 0x3fff, 15, "maxclip_x unchanged");
}

/// The program a draw into a mix of float classes runs: the variant of the
/// draw's mixed key writing the registers its layout spans (the gate of
/// [`int_targets_drawn`] checks both, a draw without one is refused).
fn mixed_fs(d: &GlesDraw) -> ShcShader {
    use super::super::target_keys::*;
    let (keys, k) = draw_target_keys(d).expect("target keys");
    let (_, span) = crate::target_key::shc_mixed_out_layout(&keys[..k]).expect("a layout");
    ShcShader {
        meta_off: SHC_NO_META,
        temps: 3,
        num_outputs: span,
        blend_key: draw_mixed_key(d).expect("a mix"),
        ..ShcShader::ZERO
    }
}

/// [`mrt_clear_dwords`]: a clear of several 8-bit attachments uploads the
/// packed colour once per attachment, kicks the background object with the
/// program of as many output dwords (two: the RGBA16F one, which is the same
/// two moves) and starts every output register from it (the USC clear
/// registers, which a tile with any object starts from); with a float
/// attachment among them, or one attachment, it is the one-dword program
/// with the colour in dword 0 and register 0 alone.
#[test]
fn a_clear_of_several_8bit_attachments_writes_every_output() {
    let rig = Rig::new();
    let c = [1.0f32, 0.5, 0.25, 1.0];
    let packed = pack_rgba8(&c);
    /* the kick program, whether it is the frame's own one-dword one (a
     * frame set's, so read for the set the frame used), and the colour */
    let frame = |n: u64, float_last: bool| -> (u32, Vec<u32>) {
        let mut d = rig.draw(3);
        d.clear_rgba = c;
        d.num_targets = n as u8;
        for i in 0..n {
            d.targets[i as usize] = GlesDrawTarget {
                gpu: HEAP_GENERAL_BASE + 0x2000_0000 + i * 0x10_0000,
                w: 64,
                h: 64,
                format: if float_last && i + 1 == n { GLES_SURF_RGBA16F } else { d.target_format },
                out_shift: 0,
            };
        }
        d.target_gpu = d.targets[0].gpu;
        let fs = if float_last { Some(mixed_fs(&d)) } else { None };
        if let Some(f) = fs.as_ref() {
            d.fs = f;
        }
        assert_eq!(draw(&d), 0);
        let (bg, own) = (rig.b().bg_color.gpu, rig.b().bg_kick_off);
        assert_eq!(pvr_backend_flush(), 0);
        let (k, _) = rig.kicks().last().cloned().expect("a kick");
        let col: Vec<u32> = (0..4).map(|i| rig.gpu_u32(bg + 4 * i)).collect();
        /* the tile-start registers hold what the background program uploads:
         * a tile with any object starts from them instead */
        assert_eq!(k.frag.usc_clear_register[..], col[..], "the USC clear registers are the uploaded colours");
        let kick = (k.frag.pds_bgnd[0] & 0xffff_ffff) as u32;
        (if kick == own { ONE } else { kick }, col)
    };
    const ONE: u32 = u32::MAX;
    let b = rig.b();
    let (one, two, three) = (ONE, b.bg_kick2_off, b.bg_kick3_off);
    assert!(two != three && b.bg_kick_off != two && b.bg_kick_off != three, "three distinct programs");
    assert_eq!(frame(3, false), (three, vec![packed, packed, packed, 0]), "three 8-bit attachments");
    assert_eq!(frame(2, false), (two, vec![packed, packed, 0, 0]), "two: the two-dword program");
    let float = frame(3, true);
    assert_eq!((float.0, float.1[0]), (one, packed), "a float attachment among them: one dword, the colour in 0");
    assert_eq!(frame(1, false), (one, vec![packed, 0, 0, 0]), "one attachment");
}

/// A window that is a view into a wider scan-out buffer (an 800x600 window
/// in a 1920-pixel framebuffer, `GlesDraw::target_pitch`): its pitch, not its
/// width, goes into the PBE's line stride and into the load quad's texture
/// stride, decoded back from the packed words at the bit positions of the
/// generated headers (pbestate.h: linestride is word 0's dw[1] bits 2..17,
/// pixel pairs minus one; texstate.h: STRIDE_IMAGE_WORD1's stride is dw[0]
/// bits 0..14, texels minus one). A packed target keeps tex_pitch(w), and a
/// pitch change ends the frame.
#[test]
fn a_view_window_puts_its_pitch_into_the_pbe_line_stride_and_the_load() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.target_w = 800;
    d.target_h = 600;
    d.target_pitch = 1920;
    d.do_clear = false; /* the frame loads the colour: the load quad is built */
    assert_eq!(draw(&d), 0);
    let ld = rig.fbload().load_draw;
    assert_eq!((ld.target_pitch, ld.textures[0].stride_texels), (1920, 1920));
    let tw1 = tex_stride_image_word1(ld.textures[0].stride_texels, 1, ld.textures[0].base_gpu, true);
    assert_eq!(tw1[0] & 0x7fff, 1920 - 1, "the load's texture stride, decoded");

    /* the same target packed: another frame (the pitch changed) */
    let mut packed = d;
    packed.target_pitch = 0;
    assert_eq!(draw(&packed), 0);
    assert_eq!(pvr_backend_flush(), 0);
    let kicks = rig.kicks();
    assert_eq!(kicks.len(), 2, "a pitch change ends the frame");
    let linestride = |k: &PvrRenderKick| (k.frag.pbe_word[0][0] >> 34) & 0xffff;
    assert_eq!(linestride(&kicks[0].0), 1920 / 2 - 1, "the view's pitch in pixel pairs minus one");
    assert_eq!(linestride(&kicks[1].0), 800 / 2 - 1, "the packed pitch: tex_pitch(800)");
    /* an odd width packs at tex_pitch, as before */
    assert_eq!((pbe_reg_words(GLES_SURF_RGBA8888, false, 7, 4, 8, false, false)[0] >> 34) & 0xffff, 3);
}

/* ---- a framebuffer with no colour attachment (DRAWS_WITHOUT_COLOUR) -------- */

/// `CR_ISP_ZLSCTL.zonlyrender`: bit 0 (Mesa 26.2.1 csbgen/rogue/cr.xml,
/// ISP_ZLSCTL). Spelled out here, not taken from the backend's packer, so the
/// test does not check the packer against itself.
const ZLSCTL_ZONLYRENDER: u64 = 1 << 0;
/// `PBESTATE_STATE_WORD1.emptytile`: bit 6 (Mesa 26.2.1
/// csbgen/rogue/pbestate.xml, STATE_WORD1).
const PBE_WORD1_EMPTYTILE: u32 = 1 << 6;

/// glmark2's shadow pass as the GL core sends it: no colour target
/// (`target_gpu` 0), the depth texture's size and id, no colour clear, no
/// colour written.
fn z_only_draw(rig: &Rig) -> GlesDraw {
    let mut d = fbo_draw(rig, 0);
    d.target_gpu = 0;
    d.depth_id = 0x4000_0065; /* a texture's id form */
    d.do_clear = false;
    d.do_clear_depth = true;
    d.color_write = false;
    d.color_mask = 0;
    d
}

/// A draw into a depth-only framebuffer is a z-only render, as Mesa's pvr
/// renders a pass with no colour attachment: one end-of-tile emit whose
/// state is word 0 zero and word 1 `emptytile` only
/// (pvr_arch_cmd_buffer.c:1508-1515), the PBE register words zero
/// (pvr_arch_job_common.c:102-111), `zonlyrender` in CR_ISP_ZLSCTL
/// (pvr_arch_job_render.c:1005), and the depth stored to the object's own
/// buffer as for any frame. The frame's first quad initialises depth and
/// samples nothing: there is no colour to load.
#[test]
fn a_depth_only_framebuffer_is_a_z_only_render() {
    let rig = Rig::new();
    let d = z_only_draw(&rig);
    assert_eq!(draw(&d), 0, "a draw with no colour target and a depth attachment: {:?}", rig.logs());
    let fl = rig.fbload();
    assert_eq!(fl.load_draw.num_textures, 0, "the frame's quad samples no colour target");
    assert!(!fl.load_draw.color_write, "and writes no colour");
    assert!(fl.load_draw.depth_write, "it initialises the cleared depth");
    assert_eq!(pvr_backend_flush(), 0);

    let k = rig.kicks();
    assert_eq!(k.len(), 1);
    let f = &k[0].0.frag;
    assert_eq!(rig.eot_emits().last().map(|e| e[..2].to_vec()), Some(vec![0, PBE_WORD1_EMPTYTILE]));
    assert_eq!(f.num_rt, 1, "one emit");
    assert_eq!(f.pbe_word[0], [0, 0], "no PBE register words");
    assert_ne!(f.isp_zlsctl & ZLSCTL_ZONLYRENDER, 0, "zonlyrender");
    assert_ne!(f.isp_zlsctl & ZLSCTL_ZSTOREEN, 0, "the depth is stored");
    let buf = ds_of(&rig, d.depth_id).expect("the depth texture's buffer");
    assert_eq!(f.isp_zload_store_base & !0xf, buf.mem.gpu & !0xf, "stored to the depth texture's own buffer");
    assert_eq!((k[0].0.width, k[0].0.height), (64, 64), "the depth attachment's size");
}

/// The known negative of the test above: a framebuffer with a colour target
/// keeps its colour emit and register words, and no `zonlyrender`.
#[test]
fn a_framebuffer_with_colour_is_not_a_z_only_render() {
    let rig = Rig::new();
    let d = fbo_draw(&rig, 0);
    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    let f = rig.kicks()[0].0.frag;
    let e = rig.eot_emits().last().cloned().expect("an end-of-tile program");
    assert_ne!(e[..2], [0, PBE_WORD1_EMPTYTILE], "the colour attachment's emit");
    assert_eq!(e[1] & PBE_WORD1_EMPTYTILE, 0);
    assert_ne!(f.pbe_word[0], [0, 0]);
    assert_eq!(f.isp_zlsctl & ZLSCTL_ZONLYRENDER, 0);
}

/// A program that writes gl_FragDepth drawn to a target with no colour
/// attachment is refused by name (-EINVAL), never a kick: Mesa's pvr runs
/// that combination by clearing the job's `z_only_render` and giving the
/// pass to the depth feedback (`pvr_arch_cmd_buffer.c` :1689,
/// `pvr_arch_pipeline.c` :1351). This backend's z-only frame is built whole
/// from the target at flush (`zonlyrender` and the `emptytile` emit of the
/// test above) and has no depth-feedback variant of it yet, so the draw is
/// refused rather than run in a shape that would drop the written depth.
#[test]
fn a_depth_feeding_program_in_a_z_only_framebuffer_is_refused() {
    let rig = Rig::new();
    let mut ffs = *rig.ffs;
    ffs.writes_depth = 1;
    let mut d = z_only_draw(&rig);
    d.fs = &ffs;
    assert_eq!(draw(&d), -EINVAL, "depth feedback over no colour attachment: {:?}", rig.logs());
    assert_eq!(pvr_backend_flush(), 0);
    assert!(rig.kicks().is_empty(), "a refused draw builds nothing");
}

/// The pass above holds for a framebuffer with colour too: a program that
/// writes gl_FragDepth runs DEPTH_FEEDBACK even when the draw would be
/// OPAQUE (depth test on, depth written, no blending). A sampler flag
/// (`native_cube`, every bit: the native cube, 2D array and 3D samples)
/// must not pick the pass: it stays whatever the draw's state says.
#[test]
fn a_depth_feeding_program_draws_depth_feedback_not_opaque() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.do_clear = false;
    d.depth_test = true;
    d.depth_write = true;
    {
        let mut ffs = *rig.ffs;
        ffs.writes_depth = 1;
        d.fs = &ffs;
        assert_eq!(draw(&d), 0, "depth-feeding program: {:?}", rig.logs());
        assert_eq!(with_gen(|g| g.passtypes.last().copied()), Some(PVR_PPP_PASSTYPE_DEPTH_FEEDBACK));
    }
    {
        let mut ffs = *rig.ffs;
        ffs.native_cube = 0xff; /* sampler flavours only, no depth written */
        ffs.writes_depth = 0;
        d.fs = &ffs;
        assert_eq!(draw(&d), 0);
        assert_eq!(with_gen(|g| g.passtypes.last().copied()), Some(PVR_PPP_PASSTYPE_OPAQUE), "no pass change");
    }
    assert_eq!(pvr_backend_flush(), 0);
}

/// No colour target and no depth or stencil either: nothing the draw could
/// write, refused by name of its arguments (-EINVAL), never a kick.
#[test]
fn a_draw_with_no_target_at_all_is_refused() {
    let rig = Rig::new();
    let mut d = z_only_draw(&rig);
    (d.depth_id, d.stencil_id, d.ds_persist, d.ds_id) = (0, 0, false, 0);
    assert_eq!(draw(&d), -EINVAL);
    assert_eq!(pvr_backend_flush(), 0);
    assert!(rig.kicks().is_empty());
}

/// The GL core asks `backend::DEPTH_ONLY_TARGETS`, which in a PowerVR build
/// is this backend's `DRAWS_WITHOUT_COLOUR`: with it false, glmark2's shadow
/// framebuffer is GL_FRAMEBUFFER_UNSUPPORTED again ("Set up failed" on the
/// AM62P, round 2 of 2026-10-04) whatever the kick above can do.
/// Checked when the tests compile.
const _: () = assert!(DRAWS_WITHOUT_COLOUR && crate::backend::DEPTH_ONLY_TARGETS);

/* ---- occlusion queries: ISPCTL vistest, ISP_OCLQRY_BASE, GETVISRESULTS ---- */

/// A depth-writing draw as an occlusion query counts it.
fn counted_draw(rig: &Rig, handle: u32) -> GlesDraw {
    let mut d = rig.draw(3);
    d.do_clear = false;
    d.depth_test = true;
    d.depth_write = true;
    d.occlusion_query = handle;
    d
}

/// Write what the ISP would count into dword `handle` of the area at `base`.
fn vis_write(base: u64, handle: u32, n: u32) {
    with_platform(|p| {
        let gpu = base + u64::from(handle) * 4;
        let (b, a) = p.allocs.range_mut(..=gpu).next_back().expect("the result area");
        let off = (gpu - b) as usize;
        assert!(off + 4 <= a.size);
        // SAFETY: inside the allocation (checked).
        unsafe { (a.mem.as_mut_ptr() as *mut u8).add(off).cast::<u32>().write_unaligned(n) };
    });
}

fn query_result(handle: u32) -> u64 {
    let mut n = 0u64;
    // SAFETY: `n` is a live u64.
    assert_eq!(unsafe { pvr_backend_query_result(handle, &mut n) }, 0);
    n
}

/// A counted draw is a TRANSLUCENT object with ISPCTL.vistest and visreg =
/// its handle; an uncounted draw of the same frame keeps OPAQUE and no
/// vistest; the kick names a zeroed result area (16-byte aligned) as
/// ISP_OCLQRY_BASE and sets GETVISRESULTS; a kick with no counted draw
/// carries neither (the ES 2.0 kick is unchanged). The result is the area's
/// dword once the kick completed.
///
/// Deliberate breaks: drop `st.vis_test = 1` and the PPP state has no
/// vistest; drop the isp_oclqry_base line in `flush` and the kick names no
/// area; drop `!counted` from the OPAQUE arm and the counted draw is OPAQUE.
#[test]
fn a_counted_draw_tests_visibility_into_its_kicks_result_area() {
    let rig = Rig::new();
    let mut plain = counted_draw(&rig, 0);
    plain.do_clear = true;
    assert_eq!(draw(&plain), 0);
    assert_eq!(pvr_backend_flush(), 0);
    let k0 = rig.kicks().last().unwrap().0;
    assert_eq!((k0.frag.isp_oclqry_base, k0.frag.cmd_flags & FRAG_FLAGS_GETVISRESULTS), (0, 0), "no query: no area");
    assert!(rig.b().vis.impl_.is_null(), "no memory until a query starts");

    assert_eq!(pvr_backend_query_begin(5), 0);
    let area = rig.b().vis.gpu;
    vis_write(area, 5, 0xdead); /* a stale count: the kick's area is zeroed */
    rig.reset_records();
    assert_eq!(draw(&counted_draw(&rig, 5)), 0);
    assert_eq!(draw(&counted_draw(&rig, 0)), 0);
    /* the frame's first object is its colour load (no vistest), then the two draws */
    let ppp = rig.ppp();
    let seen: Vec<(i32, u32)> = ppp.iter().map(|s| (s.vis_test, s.vis_reg)).collect();
    assert_eq!(seen, [(0, 0), (1, 5), (0, 0)]);
    let pass = with_gen(|g| g.passtypes.clone());
    assert_eq!(pass[1..], [PVR_PPP_PASSTYPE_TRANSLUCENT, PVR_PPP_PASSTYPE_OPAQUE]);
    assert_eq!(pvr_backend_flush(), 0);
    let k = rig.kicks().last().unwrap().0;
    assert_ne!(k.frag.cmd_flags & FRAG_FLAGS_GETVISRESULTS, 0);
    assert_eq!(k.frag.isp_oclqry_base, area, "the first result area");
    assert_eq!(k.frag.isp_oclqry_base & 15, 0);
    assert_eq!(rig.gpu_u32(area + 5 * 4), 0, "the area was zeroed before the kick");
    vis_write(area, 5, 3); /* the ISP counted 3 */
    assert_eq!(query_result(5), 3);
}

/// One query over two kicks: each kick has its own area, the counts add
/// up; a new begin on the handle starts from 0.
#[test]
fn a_query_over_two_kicks_sums_both_areas() {
    let rig = Rig::new();
    assert_eq!(pvr_backend_query_begin(7), 0);
    with_platform(|p| p.hold_completion = true);
    let mut bases = Vec::new();
    for n in [3u32, 4] {
        assert_eq!(draw(&counted_draw(&rig, 7)), 0);
        assert_eq!(pvr_backend_flush(), 0);
        let base = rig.kicks().last().unwrap().0.frag.isp_oclqry_base;
        vis_write(base, 7, n);
        bases.push(base);
    }
    assert_ne!(bases[0], bases[1], "a kick in flight keeps its area");
    with_platform(|p| p.completed_to = p.fence);
    assert_eq!(query_result(7), 7);
    assert_eq!(pvr_backend_query_begin(7), 0);
    assert_eq!(query_result(7), 0);
}

/// With every area in flight the next counting kick waits for the oldest
/// and takes its area (after folding its count).
#[test]
fn a_counting_kick_waits_for_the_oldest_area_when_all_are_in_flight() {
    let rig = Rig::new();
    assert_eq!(pvr_backend_query_begin(2), 0);
    with_platform(|p| p.hold_completion = true);
    for _ in 0..VIS_SLOTS {
        assert_eq!(draw(&counted_draw(&rig, 2)), 0);
        assert_eq!(pvr_backend_flush(), 0);
        vis_write(rig.kicks().last().unwrap().0.frag.isp_oclqry_base, 2, 1);
    }
    let first = rig.kicks()[0].0.frag.isp_oclqry_base;
    let waits = with_platform(|p| p.waits.len());
    assert_eq!(draw(&counted_draw(&rig, 2)), 0);
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(with_platform(|p| p.waits.len()), waits + 1, "one wait, for the oldest kick");
    assert_eq!(rig.kicks().last().unwrap().0.frag.isp_oclqry_base, first, "its area again");
    with_platform(|p| p.completed_to = p.fence);
    assert_eq!(query_result(2), VIS_SLOTS as u64, "every kick's count, the reused area's last one zeroed");
}

/// glEndQuery ends the frame that holds the query's draws (an occluder
/// recorded after it would hide them in the same kick: the TBDR hazard);
/// an end with no counted draw in the open frame submits nothing.
///
/// Deliberate break: make `pvr_backend_query_end` do nothing and the
/// counted frame stays open.
#[test]
fn query_end_submits_the_frame_holding_the_querys_draws() {
    let rig = Rig::new();
    assert_eq!(pvr_backend_query_begin(4), 0);
    assert_eq!(draw(&counted_draw(&rig, 4)), 0);
    let before = rig.kicks().len();
    pvr_backend_query_end(3);
    assert_eq!(rig.kicks().len(), before, "another handle's end: nothing to split");
    pvr_backend_query_end(4);
    assert_eq!(rig.kicks().len(), before + 1, "the query's frame was submitted");
    assert!(!rig.b().frame_open);
    let mut occluder = counted_draw(&rig, 0);
    occluder.depth_func = GLES_CMP_ALWAYS;
    assert_eq!(draw(&occluder), 0);
    pvr_backend_query_end(4);
    assert!(rig.b().frame_open, "a frame with no draw of the query stays open");
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.kicks().last().unwrap().0.frag.isp_oclqry_base, 0, "the occluder's kick counts nothing");
}

/* ---- PDS programs shared within a frame (gl_test 198) ---------------------- */

/// dEQP-GLES2 multisample's draw (es2fMultisampleTests.cpp renderTriangle):
/// one triangle of two client arrays (a vec4 position and a vec4 colour) on
/// a 4x target, the fragment shader the sample-kill variant (the epilogue,
/// its control word in a one-dword uniform block, one varying), alpha to
/// coverage on. The shaders live in `vs` and `fs`, the arrays in `arrays`.
fn deqp_multisample_draw(rig: &Rig, vs: &mut ShcShader, fs: &mut ShcShader, arrays: &[[f32; 12]; 2]) -> GlesDraw {
    *fs = *rig.ffs;
    fs.uses_discard = 1;
    fs.meta_off = 0;
    fs.uniform_dwords = 1;
    fs.num_varyings = 1;
    fs.varyings[0] = crate::shaderc::ShcVarying { location: 0, components: 4, ..crate::shaderc::ShcVarying::ZERO };
    *vs = *rig.fvs;
    vs.vs_output_size = 8;
    let mut d = rig.draw(3);
    d.vs = vs;
    d.fs = fs;
    d.samples = 4;
    d.alpha_to_coverage = true;
    d.vs_output_size_dwords = 8;
    for (k, a) in arrays.iter().enumerate() {
        d.attribs[k] = GlesAttrib {
            components: 4,
            stride: 16,
            vi_reg: 4 * k as u8,
            cpu: a.as_ptr() as *const c_void,
            cpu_bytes: 48,
            ..GlesAttrib::ZERO
        };
    }
    d.num_attribs = 2;
    d
}

/// dEQP-GLES2.functional.multisample.constancy_alpha_to_coverage draws 1024
/// triangles into one 4x frame (16x16 cells, a green and a red quad each, a
/// quad two draws). Each draw uploaded its six PDS blocks (vertex data and
/// code, the fragment kick, the coefficients, the control word's DMA data
/// and code: 768 bytes), so the 768 KiB arena held 1014 draws: the 1015th,
/// the red quad over cell 253's green one, opened the next kick, which
/// loaded the resolved colour back into all four samples: the green the red
/// quad does not cover stayed (32778b57 on the AM62P). A frame now uploads a
/// program it already holds once: after the first draw, two blocks a draw
/// (the data segments that carry its arrays and its control word), and the
/// frame holds the 1024 draws of the draw cap.
#[test]
fn a_4x_frame_of_deqps_1024_multisample_draws_is_one_kick() {
    let rig = Rig::new();
    let (mut vs, mut fs) = (ShcShader::ZERO, ShcShader::ZERO);
    let arrays = [[0.25f32; 12], [0.5f32; 12]];
    let mut d = deqp_multisample_draw(&rig, &mut vs, &mut fs, &arrays);
    assert_eq!(draw(&d), 0);
    d.do_clear = false;
    let first = rig.b().pds.bump;
    assert_eq!(draw(&d), 0);
    let shared = rig.b().pds.bump - first;
    assert!(shared <= 2 * PDS_ALIGN + PDS_ALIGN / 2, "the second draw took {shared} PDS bytes");
    for _ in 2..MAX_DRAWS_PER_FRAME {
        assert_eq!(draw(&d), 0);
    }
    assert!(rig.kicks().is_empty(), "the frame was split at {} draws", rig.b().ndraws);
    assert_eq!(rig.b().ndraws, MAX_DRAWS_PER_FRAME);
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.kicks().len(), 1);
    /* every draw's triangle went out, in that kick */
    assert_eq!(rig.index_lists().len(), MAX_DRAWS_PER_FRAME as usize);
}

/// The ISP holds no more 4x tiles than the USC's partition store fits at the
/// pixel width the kick programs (Mesa pvr_arch_setup_tiles_in_flight derives
/// CR_ISP_CTL.pipe_enable and CR_USC_PIXEL_OUTPUT_CTRL.width from the same
/// width). The 4x kick said four registers a pixel and four tiles in flight:
/// four 4096-dword partitions against 8192 reserved dwords. gl_test 198's
/// 1024 alpha-to-coverage triangles over a 64x64 4x pbuffer (64 a tile) locked the
/// fragment DM up on the AM62P with no USC slot in use (2026-10-10). The
/// one-sample kick keeps its six tiles (the DDK capture's PIPE(5)).
#[test]
fn a_4x_kicks_tiles_in_flight_fit_the_partitions_its_pixel_width_takes() {
    let pipe = |isp_ctl: u32| (isp_ctl >> 12) & 0xf;
    let regs = |ctl: u32| [2u32, 4, 8, 1][(ctl & 3) as usize];
    let fit = |k: &PvrRenderKick| {
        let partition = regs(k.frag.usc_pixel_output_ctrl) * k.samples.max(1) * 256;
        (pipe(k.frag.isp_ctl) + 1) * partition <= RESERVED_PARTITION_DWORDS
    };
    let rig = Rig::new();
    let mut d = rig.draw(3);
    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    d.samples = 4;
    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    let kicks = rig.kicks();
    assert_eq!(kicks.len(), 2);
    let got: Vec<(u32, u32, u32)> =
        kicks.iter().map(|(k, _)| (k.samples, regs(k.frag.usc_pixel_output_ctrl), pipe(k.frag.isp_ctl) + 1)).collect();
    assert_eq!(got, [(1, 4, 6), (4, 4, 2)], "(samples, registers a pixel, ISP tiles in flight)");
    assert!(kicks.iter().all(|(k, _)| fit(k)));
    assert_eq!((kicks[0].0.frag.isp_ctl, kicks[1].0.frag.isp_ctl), (ISP_CTL_DEFAULT, ISP_CTL_MSAA4));
}

/// The same words again in the open frame are the program already there,
/// and only the same words: a different program of the same length, put
/// where a rolled-back transaction had left one, is not taken for it; a
/// program remembered in the previous frame is uploaded again in the next.
#[test]
fn a_pds_program_the_frame_already_holds_is_pointed_at_not_uploaded() {
    let rig = Rig::new();
    let d = rig.draw(3);
    assert_eq!(draw(&d), 0);
    let b = rig.b();
    let base = heap_off_of(b.pds.mem.gpu);
    let a = [0x1111_1111u32, 2, 3, 4];
    let c = [0x2222_2222u32, 2, 3, 4];
    let (mut oa, mut oa2, mut oc, mut oa3) = (0u32, 0u32, 0u32, 0u32);
    let start = b.pds.bump;
    assert_eq!(pds_put(b, &a, &mut oa), 0);
    let after_a = b.pds.bump;
    assert_eq!(pds_put(b, &a, &mut oa2), 0);
    assert_eq!((oa2, b.pds.bump), (oa, after_a), "the same words: the same program, nothing uploaded");
    /* a draw that put `a` and then failed: its transaction gives the bytes
     * back, and the next upload lands where `a` was */
    b.pds.bump = start;
    pds_once_forget(b, start);
    assert_eq!(pds_put(b, &c, &mut oc), 0);
    assert_eq!(oc, oa, "`c` overwrote `a`'s bytes");
    assert_eq!(pds_put(b, &a, &mut oa3), 0);
    assert_ne!(oa3, oc, "`a` is not where it was any more: uploaded again");
    let held = |off: u32| rig.gpu_u32(b.pds.mem.gpu + (off - base) as u64);
    assert_eq!((held(oc), held(oa3)), (c[0], a[0]));
    /* a new frame forgets the old frame's programs */
    assert_eq!(pvr_backend_flush(), 0);
    let mut d2 = d;
    d2.do_clear = true;
    assert_eq!(draw(&d2), 0);
    let b = rig.b();
    let before = b.pds.bump;
    let mut o = 0u32;
    assert_eq!(pds_put(b, &a, &mut o), 0);
    assert!(b.pds.bump > before, "uploaded in the new frame");
}

/// [`pds_put`] as it compared before: a hash hit is confirmed by reading the
/// arena back at the remembered offset. Same slots, same hash.
struct ReadBackPut {
    seen: [(u32, u32, u32); PDS_SEEN_SLOTS],
    arena: Vec<u32>,
    bump: u32,
}

impl ReadBackPut {
    fn put(&mut self, words: &[u32]) -> u32 {
        let (hash, bytes) = (pds_hash(words), 4 * words.len() as u32);
        let at = |off: u32| off as usize / 4..(off + bytes) as usize / 4;
        let seen = &mut self.seen[pds_slot(hash)];
        if (seen.1, seen.2) == (bytes, hash) && seen.0 + bytes <= self.bump && self.arena[at(seen.0)] == *words {
            return seen.0;
        }
        let off = self.bump.next_multiple_of(PDS_ALIGN);
        self.arena[at(off)].copy_from_slice(words);
        self.bump = off + bytes;
        *seen = (off, bytes, hash);
        off
    }
}

/// Two programs of one length with one hash: the second word makes up for
/// the first one's difference.
fn colliding_pds_words() -> ([u32; 3], [u32; 3]) {
    let (a, first) = ([0x1234_5678u32, 7, 9], 0x8765_4321u32);
    let second = a[1] ^ pds_hash(&a[..1]).rotate_left(5) ^ pds_hash(&[first]).rotate_left(5);
    let c = [first, second, a[2]];
    assert!(a != c && pds_hash(&a) == pds_hash(&c));
    (a, c)
}

/// Comparing with the cached copy gives every offset and every word that
/// reading the arena back gave, over a frame with repeated programs, two
/// programs of one hash, draws that give their bytes back, and more programs
/// than the copy has slots.
///
/// Revert check: compare the hash alone, or leave `pds_seen` out of
/// `pds_once_forget`, and an offset differs.
#[test]
fn the_cached_copy_shares_what_reading_the_arena_back_shared() {
    let rig = Rig::new();
    assert_eq!(draw(&rig.draw(3)), 0);
    let b = rig.b();
    /* the frame as it starts: an empty arena */
    b.pds.bump = 0;
    pds_once_forget(b, 0);
    /* the same bytes to start from: neither writes the gaps between programs */
    let base = heap_off_of(b.pds.mem.gpu);
    let arena = pds_words_at(&rig, base, b.pds.mem.size / 4);
    let mut old = ReadBackPut { seen: [(0, 0, 0); PDS_SEEN_SLOTS], arena, bump: 0 };
    let (mut hits, mut puts) = (0, 0);
    let mut both = |b: &mut Backend, old: &mut ReadBackPut, w: &[u32]| {
        let (before, mut off) = (b.pds.bump, 0);
        assert_eq!(pds_put(b, w, &mut off), 0);
        assert_eq!((off - base, b.pds.bump), (old.put(w), old.bump), "{w:x?}");
        assert_eq!(pds_words_at(&rig, off, w.len()), w);
        (hits, puts) = (hits + u32::from(b.pds.bump == before), puts + 1);
        off
    };
    let program = |i: u32| -> Vec<u32> { (0..2 + i % 17).map(|k| i << 16 | k).collect() };

    /* repeats, and the longest segment a slot holds */
    let longest = vec![0x55u32; PDS_SEEN_WORDS];
    for i in [0, 1, 0, 2, 1, 0] {
        both(b, &mut old, &program(i));
        both(b, &mut old, &longest);
    }
    /* one hash, two programs: neither is taken for the other */
    let (x, y) = colliding_pds_words();
    let (ox, oy) = (both(b, &mut old, &x), both(b, &mut old, &y));
    assert_ne!(ox, oy);
    assert_eq!(both(b, &mut old, &y), oy);
    assert_ne!(both(b, &mut old, &x), ox, "its slot was taken: uploaded again");
    /* draws that put programs and fail; the next ones land on their bytes,
     * then the same programs come again */
    for round in 0..4u32 {
        let keep = b.pds.bump;
        for i in 0..4 {
            both(b, &mut old, &program(100 + 10 * round + i));
        }
        b.pds.bump = keep;
        pds_once_forget(b, keep);
        old.bump = keep;
        for i in [104, 0, 100, 101, 102, 103, 100] {
            both(b, &mut old, &program(i + 10 * round));
        }
    }
    /* more programs than slots, twice over, each put twice */
    for i in (200..200 + 8 * PDS_SEEN_SLOTS as u32).chain(200..200 + 8 * PDS_SEEN_SLOTS as u32) {
        both(b, &mut old, &program(i));
        both(b, &mut old, &program(i));
    }
    assert!(b.pds_seen.iter().all(|s| s.bytes != 0), "every slot is taken");
    assert!(hits > 0 && hits < puts, "{hits} of {puts}");
    let words = old.arena.len();
    assert!(pds_words_at(&rig, base, words) == old.arena, "the whole arena");
}

/// `pds_put` does not read the arena: a program put again is found although
/// the test has overwritten its bytes there. One longer than a slot is
/// uploaded each time, not refused; a failed draw's programs are forgotten,
/// those put before it stay.
#[test]
fn a_pds_program_is_compared_without_reading_gpu_memory() {
    let rig = Rig::new();
    let d = rig.draw(3);
    assert_eq!(draw(&d), 0);
    let b = rig.b();
    let base = heap_off_of(b.pds.mem.gpu);
    let a = [0x1111_1111u32, 2, 3, 4];
    let (mut first, mut again) = (0u32, 0u32);
    assert_eq!(pds_put(b, &a, &mut first), 0);
    // SAFETY: the arena is CPU-mapped and holds `a` at this offset.
    unsafe { (b.pds.mem.cpu as *mut u8).add((first - base) as usize).cast::<[u32; 4]>().write([0; 4]) };
    assert_eq!(pds_put(b, &a, &mut again), 0);
    assert_eq!(again, first);

    let long = [7u32; PDS_SEEN_WORDS + 1];
    let (mut l1, mut l2) = (0u32, 0u32);
    assert_eq!((pds_put(b, &long, &mut l1), pds_put(b, &long, &mut l2)), (0, 0));
    assert_ne!(l1, l2);
    assert_eq!(pds_words_at(&rig, l2, long.len()), long);

    with_gen(|g| g.refuse_ppp_block = true);
    let bump = rig.b().pds.bump;
    assert_eq!(draw(&GlesDraw { do_clear: false, fs_usc_gpu: d.fs_usc_gpu + 0x1000, ..d }), -E2BIG);
    with_gen(|g| g.refuse_ppp_block = false);
    let b = rig.b();
    assert_eq!(b.pds.bump, bump);
    assert!(b.pds_seen.iter().all(|s| s.off + s.bytes <= bump), "the failed draw's programs are forgotten");
    assert_eq!(pds_put(b, &a, &mut again), 0);
    assert_eq!((again, b.pds.bump), (first, bump), "those before it are not");
}

/// The kick-USC words at PDS heap offset `off`: (fs code offset, the word
/// that carries the sample rate in the fake).
fn kick_words_at(rig: &Rig, off: u32) -> (u32, u32) {
    (rig.gpu_u32(HEAP_PDS_BASE + off as u64), rig.gpu_u32(HEAP_PDS_BASE + off as u64 + 4))
}

/// One fragment program drawn at both sample rates in one 4x frame (blend
/// on runs it per sample, off per pixel, with the same code here): each rate
/// generates its kick-USC program once, and every draw points at its own
/// rate's.
#[test]
fn a_kick_program_is_generated_once_per_sample_rate_in_a_frame() {
    let rig = Rig::new();
    with_platform(|p| p.kick_usc_rates.clear());
    let mut d = rig.draw(3);
    d.samples = 4;
    for i in 0..6 {
        d.blend = i % 2 == 1;
        assert_eq!(draw(&d), 0);
        d.do_clear = false;
    }
    assert!(rig.kicks().is_empty(), "one frame");
    let (inst, full) = (PDS_DOUTU_SAMPLE_RATE_INSTANCE, PDS_DOUTU_SAMPLE_RATE_FULL);
    assert_eq!(draw_rates(&rig), [inst, full], "generated once per rate");
    let offs: Vec<u32> = with_gen(|g| g.frag_pds.iter().map(|f| f.0).collect());
    assert_eq!(offs.len(), 6);
    let usc = heap_off_of(d.fs_usc_gpu);
    for (i, &off) in offs.iter().enumerate() {
        let rate = if i % 2 == 1 { full } else { inst };
        assert_eq!(kick_words_at(&rig, off), (usc, 0x4B00_0001 | rate << 8), "draw {i}");
    }
    /* and the next frame generates them again */
    assert_eq!(pvr_backend_flush(), 0);
    d.do_clear = true;
    assert_eq!(draw(&d), 0);
    assert_eq!(draw_rates(&rig).len(), 3);
}

/// A draw that fails after putting its kick-USC program gives the bytes
/// back (`record_draw_txn`), and its program with them: the next program
/// put lands there, and a later draw of the failed one's program generates
/// it again instead of pointing at the other's words.
#[test]
fn a_failed_draws_kick_program_is_not_reused() {
    let rig = Rig::new();
    let d = rig.draw(3);
    let more = GlesDraw { do_clear: false, ..d };
    let other = GlesDraw { fs_usc_gpu: d.fs_usc_gpu + 0x1000, ..more };
    assert_eq!(draw(&d), 0);
    with_gen(|g| g.refuse_ppp_block = true);
    assert_eq!(draw(&other), -E2BIG);
    with_gen(|g| g.refuse_ppp_block = false);
    let third = GlesDraw { fs_usc_gpu: d.fs_usc_gpu + 0x2000, ..more };
    assert_eq!(draw(&third), 0);
    assert_eq!(draw(&other), 0);
    let offs: Vec<u32> = with_gen(|g| g.frag_pds.iter().map(|f| f.0).collect());
    assert_eq!(offs.len(), 3);
    let usc = |x: &GlesDraw| heap_off_of(x.fs_usc_gpu);
    assert_eq!(kick_words_at(&rig, offs[1]).0, usc(&third));
    assert_eq!(kick_words_at(&rig, offs[2]).0, usc(&other), "the failed draw's program, generated again");
    assert!(rig.kicks().is_empty(), "one frame");
}

/// `n` dwords of the PDS heap at offset `off`.
fn pds_words_at(rig: &Rig, off: u32, n: usize) -> Vec<u32> {
    (0..n).map(|k| rig.gpu_u32(HEAP_PDS_BASE + u64::from(off) + 4 * k as u64)).collect()
}

/// The words the fake generator gives for `streams` (data, code): what a
/// draw of them generating its own program would put.
fn fresh_vertex_program(streams: &[PvrPdsVertexStream]) -> (Vec<u32>, Vec<u32>) {
    let (mut data, mut code) = ([0u32; 256], [0u32; 64]);
    let mut info = PvrPdsRenderVertexInfo::default();
    // SAFETY: the fake writes 8 data and one code dword a stream, + 2.
    let rc = unsafe {
        pvr_pds_render_vertex_program_ids_base(
            0,
            0,
            streams.as_ptr(),
            streams.len() as u32,
            0,
            PVR_PDS_NO_ID_REG,
            PVR_PDS_NO_ID_REG,
            0,
            data.as_mut_ptr(),
            code.as_mut_ptr(),
            &mut info,
        )
    };
    assert_eq!(rc, 0);
    with_gen(|g| {
        g.streams.pop();
        g.vbases.pop();
    });
    (data[..info.data_size_dw as usize].to_vec(), code[..info.code_size_dw as usize].to_vec())
}

fn vertex_patches() -> u32 {
    VTX_PATCHES.load(core::sync::atomic::Ordering::Relaxed)
}

/// A vertex-fetch program is generated once per layout (the vertex program
/// and every stream but its address) and kept: 12 draws of one layout from
/// 12 buffers generate it once, put its code once a frame, and patch the
/// data segment 12 times; each draw's data words are those a program
/// generated for its own buffer would have. The next frame puts the code
/// again without generating. Another stride is another layout.
///
/// Revert check: generate the program at every draw and the first count is
/// 12, not 1.
#[test]
fn a_vertex_fetch_program_is_generated_once_a_layout_and_patched_per_draw() {
    let rig = Rig::new();
    with_gen(|g| g.patchable_vertex = true);
    let d = rig.draw(3);
    let more = GlesDraw { do_clear: false, ..d };
    let draws: Vec<GlesDraw> = (0..12u64)
        .map(|i| {
            let mut x = if i == 0 { d } else { more };
            x.attribs[0].buffer_gpu += 0x1_0000 * i;
            x
        })
        .collect();
    let p0 = vertex_patches();
    for x in &draws {
        assert_eq!(draw(x), 0);
    }
    assert!(rig.kicks().is_empty(), "one frame");
    let generated = rig.streams();
    assert_eq!(generated.len(), 1, "generated once");
    assert_eq!(vertex_patches() - p0, 12, "patched at every draw");
    let vtx = with_gen(|g| g.vtx_pds.clone());
    assert_eq!(vtx.len(), 12);
    let layout = generated[0][0];
    for (i, (x, &(data, code))) in draws.iter().zip(&vtx).enumerate() {
        let st = PvrPdsVertexStream { address: x.attribs[0].buffer_gpu + u64::from(x.attribs[0].offset), ..layout };
        let (want_data, want_code) = fresh_vertex_program(&[st]);
        assert_eq!(pds_words_at(&rig, data, want_data.len()), want_data, "draw {i}: the data of its own buffer");
        assert_eq!(pds_words_at(&rig, code, want_code.len()), want_code, "draw {i}");
        assert_eq!(code, vtx[0].1, "draw {i}: the frame's one copy of the code");
    }

    /* the next frame: the code is put again, nothing is generated */
    assert_eq!(pvr_backend_flush(), 0);
    let next = GlesDraw { do_clear: true, ..draws[5] };
    assert_eq!(draw(&next), 0);
    assert_eq!(rig.streams().len(), 1, "kept across frames");
    let (_, code) = *with_gen(|g| g.vtx_pds.clone()).last().unwrap();
    let st = PvrPdsVertexStream { address: next.attribs[0].buffer_gpu + u64::from(next.attribs[0].offset), ..layout };
    let want_code = fresh_vertex_program(&[st]).1;
    assert_eq!(pds_words_at(&rig, code, want_code.len()), want_code);

    /* another stride: another layout */
    let mut other = GlesDraw { do_clear: false, ..next };
    other.attribs[0].stride += 4;
    assert_eq!(draw(&other), 0);
    assert_eq!(rig.streams().len(), 2);
}

/// The real generator's words (tests/pvr_vertex_pds_patch.c, built here
/// with the driver's C and Mesa's PDS generator): for 544 programs of the
/// sweep, the data of a program generated for one set of stream addresses,
/// patched by [`patch_vertex_addresses`] to another set, equals the data
/// generated for that set, and the code and info do not depend on the
/// addresses. Every program names its streams' address words.
#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
#[test]
fn a_patched_vertex_program_equals_a_fresh_one() {
    let text = run_pds_generator("pvr_vertex_pds_patch.c");
    let mut programs = 0;
    for line in text.lines() {
        let field =
            |k: &str| line.split(' ').find_map(|f| f.strip_prefix(k)).unwrap_or_else(|| panic!("{k} in {line}"));
        let hex = |k: &str| -> Vec<u64> {
            field(k).split(',').filter(|v| !v.is_empty()).map(|v| u64::from_str_radix(v, 16).unwrap()).collect()
        };
        let n: usize = field("n=").parse().unwrap();
        assert_eq!(field("count=").parse::<usize>().unwrap(), n, "every stream named: {line}");
        assert_eq!(field("same="), "1", "the addresses are in the data only: {line}");
        let mut info = PvrPdsRenderVertexInfo { stream_addr_count: n as u32, ..Default::default() };
        for (d, v) in info.stream_addr_dw.iter_mut().zip(hex("dw=")) {
            *d = v as u16;
        }
        let mut data: Vec<u32> = hex("tmpl=").into_iter().map(|w| w as u32).collect();
        info.data_size_dw = data.len() as u32;
        assert!(vertex_program_patchable(&info, n), "{line}");
        patch_vertex_addresses(&mut data, &info, &hex("a="), &hex("b="));
        let fresh: Vec<u32> = hex("fresh=").into_iter().map(|w| w as u32).collect();
        assert_eq!(data, fresh, "{line}");
        programs += 1;
    }
    assert_eq!(programs, 544, "{text}");
}

/// Build `tests/<main_c>` with the driver's PDS generator and Mesa's, run
/// it, and give what it printed.
#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
fn run_pds_generator(main_c: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = root.to_str().unwrap();
    let mesa = "third_party/mesa-26.2.1";
    let img = format!("{mesa}/src/imagination");
    let dirs = [
        "driver/src".to_string(),
        "driver/compat".to_string(),
        "driver/src/pvr/generated".to_string(),
        format!("{mesa}/include"),
        format!("{mesa}/src"),
        img.clone(),
        format!("{img}/include"),
        format!("{img}/common"),
        format!("{img}/vulkan"),
        format!("{img}/vulkan/pds"),
        format!("{img}/vulkan/pds/pvr_pds_programs"),
    ];
    let dir = std::env::temp_dir().join(format!("yakogl-{main_c}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("pds_patch");
    let cc = std::process::Command::new("cc")
        .args(["-std=c11", "-O1"])
        .args(dirs.iter().map(|d| format!("-I{root}/{d}")))
        .arg(format!("{root}/tests/{main_c}"))
        .arg(format!("{root}/driver/src/pvr_pds_render_gen.c"))
        .arg(format!("{root}/driver/src/pvr_vdm_ppp_gen.c"))
        .arg(format!("{root}/driver/compat/pvr_mesa_pds.c"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("cc");
    assert!(cc.status.success(), "{}", String::from_utf8_lossy(&cc.stderr));
    let out = std::process::Command::new(&exe).output().expect("pds_patch");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(out.status.success());
    String::from_utf8(out.stdout).expect("text")
}

/// A draw that fails after putting a kept program's code gives the bytes
/// back, and the frame forgets the code with them: the next draw of that
/// layout puts its code again instead of pointing at what another program
/// put there. The kept words themselves stay (nothing is generated again).
#[test]
fn a_failed_draws_vertex_fetch_code_is_put_again() {
    let rig = Rig::new();
    with_gen(|g| g.patchable_vertex = true);
    let d = rig.draw(3);
    let more = GlesDraw { do_clear: false, ..d };
    let mut other = more;
    other.attribs[0].stride += 4;
    let mut third = more;
    third.attribs[0].stride += 8;
    assert_eq!(draw(&d), 0);
    with_gen(|g| g.refuse_ppp_block = true);
    assert_eq!(draw(&other), -E2BIG);
    with_gen(|g| g.refuse_ppp_block = false);
    assert_eq!(draw(&third), 0);
    assert_eq!(draw(&other), 0);
    assert_eq!(rig.streams().len(), 3, "each layout generated once");
    let vtx = with_gen(|g| g.vtx_pds.clone());
    assert_eq!(vtx.len(), 3);
    let streams = rig.streams();
    let code_of = |i: usize| fresh_vertex_program(&streams[i]).1;
    assert_eq!(pds_words_at(&rig, vtx[1].1, code_of(2).len()), code_of(2));
    assert_eq!(pds_words_at(&rig, vtx[2].1, code_of(1).len()), code_of(1), "the failed draw's code, put again");
    assert!(rig.kicks().is_empty(), "one frame");
}

/// The fake generator's words for `kicks` (data, code), as
/// [`fresh_vertex_program`].
fn fresh_dma_program(kicks: &[PvrPdsDmaKick]) -> (Vec<u32>, Vec<u32>) {
    let p = DmaShape::generate(kicks).expect("a program");
    with_gen(|g| {
        g.dma_kicks.pop();
        g.dma_words.pop();
    });
    (p.data[..p.info.data_size_dw as usize].to_vec(), p.code[..p.info.code_size_dw as usize].to_vec())
}

/// The kick a kept one-kick program at PDS offset `data` reads (the
/// patchable fake's three words).
fn dma_kick_at(rig: &Rig, data: u32) -> PvrPdsDmaKick {
    let w = pds_words_at(rig, data, 3);
    PvrPdsDmaKick { address: u64::from(w[2]) << 32 | u64::from(w[1]), dwords: w[0] & 0xffff, dest_offset: w[0] >> 16 }
}

/// Shaders that read `vs` and `fs` uniform dwords, for a draw to name.
fn uniform_shaders(rig: &Rig, vs: u16, fs: u16) -> (ShcShader, ShcShader) {
    let (mut fvs, mut ffs) = (*rig.fvs, *rig.ffs);
    (fvs.uniform_dwords, ffs.uniform_dwords) = (vs as _, fs as _);
    (fvs, ffs)
}

/// The common-store DMA programs (the fragment and the vertex uniforms) are
/// generated once a shape (kick count, dwords, destinations) and kept: 12
/// draws of one program with other uniform values each generate two, put
/// each one's code once a frame, and each draw's data words are the
/// generator's for its own snapshot. The next frame puts the code again
/// without generating. Another dword count is another shape.
///
/// Revert check: generate at every draw and the first count is 24, not 2.
#[test]
fn a_dma_program_is_generated_once_a_shape_and_patched_per_draw() {
    let rig = Rig::new();
    with_gen(|g| g.patchable_dma = true);
    let (fvs, ffs) = uniform_shaders(&rig, 8, 12);
    let values: Vec<[u32; 16]> = (0..14u32).map(|i| core::array::from_fn(|k| i << 8 | k as u32)).collect();
    let with_values = |i: usize, clear: bool| {
        let mut d = rig.draw(3);
        (d.vs, d.fs) = (&fvs, &ffs);
        (d.vs_uniform_dwords, d.fs_uniform_dwords) = (8, 12);
        d.vs_uniform_cpu = values[i].as_ptr() as *const c_void;
        d.fs_uniform_cpu = values[i].as_ptr() as *const c_void;
        d.do_clear = clear;
        d
    };
    let programs = || with_gen(|g| (g.vs_dma_pds.clone(), g.fs_dma_pds.clone()));
    /* what draw `i` points at: the generator's words for the kick it holds,
     * and that kick at this draw's own values */
    let check = |i: usize, (data, code): (u32, u32), dwords: u32| {
        let k = dma_kick_at(&rig, data);
        assert_eq!((k.dwords, k.dest_offset), (dwords, 0), "draw {i}");
        let (want_data, want_code) = fresh_dma_program(&[k]);
        assert_eq!(pds_words_at(&rig, data, want_data.len()), want_data, "draw {i}");
        assert_eq!(pds_words_at(&rig, code, want_code.len()), want_code, "draw {i}");
        for w in 0..dwords {
            assert_eq!(rig.gpu_u32(k.address + 4 * u64::from(w)), values[i][w as usize], "draw {i}: its own uniforms");
        }
    };

    for i in 0..12 {
        assert_eq!(draw(&with_values(i, i == 0)), 0);
    }
    assert!(rig.kicks().is_empty(), "one frame");
    assert_eq!(rig.dma_kicks().len(), 2, "generated once a shape");
    let (vs, fs) = programs();
    assert_eq!((vs.len(), fs.len()), (12, 12));
    for i in 0..12 {
        check(i, vs[i], 8);
        check(i, fs[i], 12);
        assert_eq!((vs[i].1, fs[i].1), (vs[0].1, fs[0].1), "draw {i}: the frame's one copy of the code");
    }

    /* the next frame, in another set's arena: put again, not generated */
    assert_eq!(pvr_backend_flush(), 0);
    assert!(rig.b().dma_shapes.iter().any(|s| s.code_end != 0));
    assert_eq!(draw(&with_values(12, true)), 0);
    assert_eq!(rig.dma_kicks().len(), 2, "kept across frames");
    let (vs, fs) = programs();
    let base = heap_off_of(rig.b().pds.mem.gpu);
    let arena = base..base + rig.b().pds.bump;
    assert!(arena.contains(&vs[12].1) && arena.contains(&fs[12].1), "the code is in the open frame's arena");
    check(12, vs[12], 8);
    check(12, fs[12], 12);

    /* another dword count: another shape */
    let mut other = with_values(13, false);
    other.vs_uniform_dwords = 4;
    let short = uniform_shaders(&rig, 4, 12).0;
    other.vs = &short;
    assert_eq!(draw(&other), 0);
    assert_eq!(rig.dma_kicks().len(), 3);
    check(13, programs().0[13], 4);
}

/// Every part of the key is compared: the kick count, and each kick's
/// dwords and destination. Only the addresses may differ. No kick at all is
/// no program, and an empty slot holds none.
#[test]
fn a_dma_shape_is_its_kick_count_dwords_and_destinations() {
    let _rig = Rig::new();
    with_gen(|g| g.patchable_dma = true);
    let k = |address, dwords, dest_offset| PvrPdsDmaKick { address, dwords, dest_offset };
    let kept = DmaShape::generate(&[k(0x1000, 4, 0), k(0x2000, 8, 4)]).expect("a program");
    assert!(kept.patchable());
    assert!(kept.holds(&[k(0x9_0000_0000, 4, 0), k(0x30, 8, 4)]));
    for other in [
        &[k(0x1000, 5, 0), k(0x2000, 8, 4)][..],
        &[k(0x1000, 4, 0), k(0x2000, 9, 4)],
        &[k(0x1000, 4, 1), k(0x2000, 8, 4)],
        &[k(0x1000, 4, 0), k(0x2000, 8, 5)],
        &[k(0x2000, 8, 4), k(0x1000, 4, 0)],
        &[k(0x1000, 4, 0)],
        &[k(0x1000, 4, 0), k(0x2000, 8, 4), k(0x3000, 1, 12)],
        &[],
    ] {
        assert!(!kept.holds(other));
    }
    assert!(!DmaShape::ZERO.holds(&[]) && DmaShape::generate(&[]).is_none());
    /* a program whose addresses the generator did not name is not kept */
    with_gen(|g| g.patchable_dma = false);
    assert!(!DmaShape::generate(&[k(0x1000, 4, 0)]).expect("a program").patchable());
}

/// A draw that fails after putting a kept DMA program's code gives the
/// bytes back, and the frame forgets the code with them
/// (`pds_once_forget`): the next draw of that shape puts its code again
/// instead of pointing at what another shape's draw put there. The kept
/// words themselves stay.
///
/// Revert check: leave `dma_shapes` out of `pds_once_forget` and the last
/// draw points at the third one's code.
#[test]
fn a_failed_draws_dma_code_is_put_again() {
    let rig = Rig::new();
    with_gen(|g| g.patchable_dma = true);
    let values = [7u32; 16];
    let shaders: Vec<(ShcShader, ShcShader)> = [4u16, 6, 9].iter().map(|&n| uniform_shaders(&rig, 0, n)).collect();
    let of = |i: usize, clear: bool| {
        let mut d = rig.draw(3);
        d.fs = &shaders[i].1;
        d.fs_uniform_dwords = shaders[i].1.uniform_dwords as _;
        d.fs_uniform_cpu = values.as_ptr() as *const c_void;
        d.do_clear = clear;
        d
    };
    assert_eq!(draw(&of(0, true)), 0);
    with_gen(|g| g.refuse_ppp_block = true);
    assert_eq!(draw(&of(1, false)), -E2BIG);
    with_gen(|g| g.refuse_ppp_block = false);
    assert_eq!(draw(&of(2, false)), 0);
    assert_eq!(draw(&of(1, false)), 0);
    assert_eq!(draw(&of(0, false)), 0);
    assert_eq!(rig.dma_kicks().len(), 3, "each shape generated once");
    let fs = with_gen(|g| g.fs_dma_pds.clone());
    assert_eq!(fs.len(), 4);
    for (&(data, code), dwords) in fs.iter().zip([4u32, 9, 6, 4]) {
        let k = dma_kick_at(&rig, data);
        assert_eq!(k.dwords, dwords);
        let want = fresh_dma_program(&[k]).1;
        assert_eq!(pds_words_at(&rig, code, want.len()), want, "{dwords} dwords");
    }
    assert_eq!(fs[3].1, fs[0].1, "code put before the failed draw stays");
    assert!(rig.kicks().is_empty(), "one frame");
}

/// The real generator's words (tests/pvr_dma_pds_patch.c, built here with
/// the driver's C and Mesa's PDS generator): for every kick count and every
/// dword count the DMA control word's size field holds, at every kick, the
/// data of a program generated for one set of addresses, patched by
/// [`DmaShape::data_for`] to another set, equals the data generated for
/// that set, and the code and info do not depend on the addresses.
#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
#[test]
fn a_patched_dma_program_equals_a_fresh_one() {
    let text = run_pds_generator("pvr_dma_pds_patch.c");
    let mut seen = std::collections::BTreeSet::new();
    for line in text.lines() {
        let field =
            |k: &str| line.split(' ').find_map(|f| f.strip_prefix(k)).unwrap_or_else(|| panic!("{k} in {line}"));
        let hex = |k: &str| -> Vec<u64> { field(k).split(',').map(|v| u64::from_str_radix(v, 16).unwrap()).collect() };
        let (dwords, dest, a, b) = (hex("dwords="), hex("dest="), hex("a="), hex("b="));
        let n = dwords.len();
        let kicks = |addr: &[u64]| -> Vec<PvrPdsDmaKick> {
            (0..n)
                .map(|k| PvrPdsDmaKick { address: addr[k], dwords: dwords[k] as u32, dest_offset: dest[k] as u32 })
                .collect()
        };
        assert_eq!(field("same="), "1", "the addresses are in the data only: {line}");
        let mut p = DmaShape { nkicks: n, ..DmaShape::ZERO };
        p.kicks[..n].copy_from_slice(&kicks(&a));
        p.info.addr_count = field("count=").parse().unwrap();
        for (d, v) in p.info.addr_dw.iter_mut().zip(hex("dw=")) {
            *d = v as u16;
        }
        let tmpl = hex("tmpl=");
        p.info.data_size_dw = tmpl.len() as u32;
        for (d, v) in p.data.iter_mut().zip(&tmpl) {
            *d = *v as u32;
        }
        let to = kicks(&b);
        assert!(p.patchable() && p.holds(&to), "{line}");
        let fresh: Vec<u32> = hex("fresh=").into_iter().map(|w| w as u32).collect();
        assert_eq!(p.data_for(&to)[..tmpl.len()], fresh, "{line}");
        for (k, &d) in dwords.iter().enumerate() {
            seen.insert((n, k, d));
        }
    }
    /* the sweep reached every (kick count, kick, dword count) */
    for n in 1..=DMA_KICKS {
        for k in 0..n {
            assert!((1..=0xfff).all(|d| seen.contains(&(n, k, d))), "{n} kicks, kick {k}");
        }
    }
}

/// Draws that change one input of the state words at a time, then go back:
/// (what changes, the draw). `values` is 16 uniform dwords a draw.
fn state_word_draws(rig: &Rig, shaders: &'static [ShcShader], values: &'static [[u32; 16]]) -> Vec<(String, GlesDraw)> {
    let [vs, vs_out, vs_flat, vs_short, fs, fs_w, fs_z, fs_discard, fs_short, fs_vary] = shaders else {
        unreachable!("state_word_shaders")
    };
    let mut base = rig.draw(3);
    (base.vs, base.fs) = (vs, fs);
    (base.vs_uniform_dwords, base.fs_uniform_dwords) = (8, 12);
    (base.depth_test, base.depth_write, base.depth_func) = (true, true, GLES_CMP_LEQUAL);
    base.do_clear = false;
    let mut stencil = base;
    stencil.stencil = true;
    (stencil.stencil_func, stencil.stencil_back_func) = (GLES_CMP_LESS, GLES_CMP_LESS);
    (stencil.stencil_cmp_mask, stencil.stencil_back_cmp_mask) = (0xf0, 0xf0);
    let mut lines = base;
    lines.prim = GLES_PRIM_LINES;
    let mut bias = base;
    bias.polygon_offset = true;
    let mut scissor = base;
    scissor.scissor = true;
    scissor.scissor_rect = [0, 0, 32, 32];

    type Change = (&'static str, GlesDraw, fn(&mut GlesDraw));
    let changes: &[Change] = &[
        ("primitive", base, |d| d.prim = GLES_PRIM_POINTS),
        ("line width", lines, |d| d.line_width = 3.0),
        ("depth test", base, |d| d.depth_test = false),
        ("depth function", base, |d| d.depth_func = GLES_CMP_GREATER),
        ("depth write", base, |d| d.depth_write = false),
        ("colour write", base, |d| d.color_write = false),
        ("blend", base, |d| d.blend = true),
        ("stencil function", stencil, |d| d.stencil_func = GLES_CMP_GREATER),
        ("stencil reference", stencil, |d| d.stencil_ref = 9),
        ("stencil compare mask", stencil, |d| d.stencil_cmp_mask = 1),
        ("stencil write mask", stencil, |d| d.stencil_write_mask = 3),
        ("stencil fail", stencil, |d| d.stencil_sfail = 1),
        ("stencil depth fail", stencil, |d| d.stencil_dpfail = 2),
        ("stencil pass", stencil, |d| d.stencil_dppass = 3),
        ("back stencil function", stencil, |d| d.stencil_back_func = GLES_CMP_GREATER),
        ("back stencil reference", stencil, |d| d.stencil_back_ref = 9),
        ("back stencil compare mask", stencil, |d| d.stencil_back_cmp_mask = 1),
        ("back stencil write mask", stencil, |d| d.stencil_back_write_mask = 3),
        ("back stencil fail", stencil, |d| d.stencil_back_sfail = 1),
        ("back stencil depth fail", stencil, |d| d.stencil_back_dpfail = 2),
        ("back stencil pass", stencil, |d| d.stencil_back_dppass = 3),
        ("depth bias units", bias, |d| d.polygon_offset_units = 2.0),
        ("depth bias units of -0", bias, |d| d.polygon_offset_units = -0.0),
        ("scissor box", scissor, |d| d.scissor_rect = [0, 0, 33, 32]),
        ("viewport", base, |d| d.viewport = [0, 0, 32, 64]),
        ("depth range", base, |d| d.depth_range = [0.0, 0.5]),
        /* -0 and 0 are equal floats and other words */
        ("depth range of -0", base, |d| d.depth_range = [-0.0, -0.0]),
        ("depth range of 0", base, |d| d.depth_range = [0.0, 0.0]),
        ("cull", base, |d| d.cull = GLES_CULL_CW),
        ("y flip", base, |d| d.flip_y = true),
        ("index count", base, |d| d.index_count = 6),
        ("instances", base, |d| d.instance_count = 4),
        ("vertex buffer", base, |d| d.attribs[0].buffer_gpu += 0x100),
        ("vertex stride", base, |d| d.attribs[0].stride = 32),
        ("vertex register", base, |d| d.attribs[0].vi_reg = 4),
        ("vertex program", base, |d| d.vs_usc_gpu += 0x40),
        ("fragment program", base, |d| d.fs_usc_gpu += 0x40),
    ];
    let mut draws = vec![("the first draw".to_string(), GlesDraw { do_clear: true, ..base })];
    let mut add = |what: &str, d: GlesDraw| {
        draws.push((what.to_string(), d));
    };
    for (what, from, change) in changes {
        let mut to = *from;
        change(&mut to);
        add(&format!("before: {what}"), *from);
        add(what, to);
        add(&format!("the same again: {what}"), to);
    }
    for (what, sh) in [("outputs", vs_out), ("a flat output", vs_flat)] {
        add("before", base);
        add(what, GlesDraw { vs: sh, ..base });
    }
    add("before", base);
    add("vertex uniforms", GlesDraw { vs: vs_short, vs_uniform_dwords: 4, ..base });
    add("before", base);
    add("no vertex uniforms", GlesDraw { vs: &*rig.fvs, vs_uniform_dwords: 0, ..base });
    for (what, sh) in [("1/w", fs_w), ("z", fs_z), ("discard", fs_discard), ("varyings", fs_vary)] {
        add("before", base);
        add(what, GlesDraw { fs: sh, ..base });
    }
    add("before", base);
    add("fragment uniforms", GlesDraw { fs: fs_short, fs_uniform_dwords: 4, ..base });
    add("before", base);
    add("no fragment uniforms", GlesDraw { fs: &*rig.ffs, fs_uniform_dwords: 0, ..base });
    /* another target: the frame ends and the next one starts */
    add("target size", GlesDraw { target_w: 128, target_gpu: base.target_gpu + 0x10_0000, do_clear: true, ..base });
    add("back to the first target", GlesDraw { do_clear: true, ..base });
    add("the same again", base);
    for (i, (_, d)) in draws.iter_mut().enumerate() {
        (d.vs_uniform_cpu, d.fs_uniform_cpu) = (values[i].as_ptr().cast(), values[i].as_ptr().cast());
    }
    draws
}

/// The programs of [`state_word_draws`], in the order it names them.
fn state_word_shaders() -> &'static [ShcShader] {
    let mut vs = ShcShader::ZERO;
    (vs.meta_off, vs.vs_psize_off) = (SHC_NO_META, SHC_NO_PSIZE);
    (vs.vs_output_size, vs.temps, vs.uniform_dwords) = (8, 2, 8);
    let mut fs = ShcShader::ZERO;
    (fs.meta_off, fs.num_outputs, fs.temps, fs.uniform_dwords) = (SHC_NO_META, 1, 3, 12);
    let (mut vs_out, mut vs_flat, mut vs_short) = (vs, vs, vs);
    vs_out.vs_output_size = 9;
    vs_flat.num_varyings = 1;
    (vs_flat.varyings[0].components, vs_flat.varyings[0].interp) = (4, 2);
    vs_short.uniform_dwords = 4;
    let (mut fs_w, mut fs_z, mut fs_discard, mut fs_short, mut fs_vary) = (fs, fs, fs, fs, fs);
    fs_w.uses_w = 1;
    fs_z.uses_z = 1;
    fs_discard.uses_discard = 1;
    fs_short.uniform_dwords = 4;
    fs_vary.num_varyings = 1;
    (fs_vary.varyings[0].components, fs_vary.varyings[0].vtxout_off) = (4, 4);
    Box::leak(Box::new([vs, vs_out, vs_flat, vs_short, fs, fs_w, fs_z, fs_discard, fs_short, fs_vary]))
}

/// The words each draw adds: its VDM stream, and the PPP and terminate
/// blocks it points at.
type StateWords = Vec<(String, Vec<u32>, Vec<u32>)>;

/// Draw the sequence on a fresh rig with the kept words on or off; also the
/// blocks built (PPP, terminate, PDS state, VDM state).
fn state_words(kept: bool) -> (StateWords, [u32; 4], usize) {
    let rig = Rig::new();
    with_gen(|g| (g.patchable_dma, g.patchable_vertex, g.patchable_state) = (true, true, true));
    let values: &'static [[u32; 16]] =
        Box::leak((0..200u32).map(|i| core::array::from_fn(|k| i << 8 | k as u32)).collect::<Vec<_>>().into());
    let draws = state_word_draws(&rig, state_word_shaders(), values);
    let (mut out, n) = (Vec::new(), draws.len());
    for (what, d) in draws {
        if !kept {
            /* only these: `pvr_backend_set_pds_once` would move the PDS
             * programs too */
            rig.b().kept = KeptState::ZERO;
        }
        let before = rig.b().vdm_dw;
        assert_eq!(draw(&d), 0, "{what}");
        let b = rig.b();
        let from = if b.vdm_dw > before && !d.do_clear { before } else { 0 };
        let stream = (from..b.vdm_dw).map(|i| rig.gpu_u32(b.vdm.gpu + 4 * u64::from(i))).collect();
        let ppp = b.term_gpu - 4 * u64::from(PPP_WORDS);
        out.push((what, stream, (0..PPP_WORDS + 3).map(|i| rig.gpu_u32(ppp + 4 * u64::from(i))).collect()));
    }
    (out, with_gen(|g| g.state_builds), n)
}

/// A sequence of draws that changes each input of the state words in turn
/// (state, programs, uniforms, buffers, the target) records the same VDM
/// stream and the same PPP and terminate blocks with the last draw's words
/// kept as with every block built for its draw; and the words are kept.
///
/// The fakes digest every argument. An input that only moves together with
/// another here is `every_input_of_a_state_block_is_in_its_key`'s to notice.
///
/// Revert check: leave the patch out of `KeptWords::copy_to` and a draw's
/// words differ.
#[test]
fn the_kept_state_words_are_the_built_ones_whatever_a_draw_changes() {
    let (on, built, n) = state_words(true);
    let (off, all, _) = state_words(false);
    for (a, b) in on.iter().zip(&off) {
        assert_eq!(a, b);
    }
    let n = n as u32;
    assert!(all.iter().all(|&c| c >= n - 1), "without them, one of each a draw: {all:?}");
    assert!(built.iter().zip(&all).all(|(k, a)| k < a), "kept: {built:?} of {all:?}");
    /* three draws a change, the third equal to the second */
    assert!(built[0] <= all[0] - 37 && built[1] <= 8 && built[2] <= 12 && built[3] <= 20, "{built:?} of {all:?}");
}

/// Every input a builder reads is in its block's key: each field of its
/// arguments changed alone gives another key, except the PDS data offset,
/// which is patched. The kept words are then not used.
#[test]
fn every_input_of_a_state_block_is_in_its_key() {
    /* the arguments as words: 4-byte fields (passtype is a byte of its own
     * word), the offset at `data`, the out pointer behind them left alone */
    fn changed<T: Copy, const K: usize>(zero: T, words: usize, data: Option<usize>, key: impl Fn(&T) -> [u32; K]) {
        let same = key(&zero);
        for w in 0..words {
            let mut v = zero;
            // SAFETY: word `w` is one of T's 4-byte integers.
            unsafe { (&mut v as *mut T).cast::<u8>().add(4 * w).write(1) };
            assert_eq!(key(&v) == same, data == Some(w), "{} word {w}", core::any::type_name::<T>());
        }
    }
    let (fi, st) = (PvrPppFragInputs::ZERO, PvrPppState::ZERO);
    changed(fi, 9, Some(2), |f| ppp_key(f, &st));
    changed(st, PPP_STATE_DWORDS, None, |s| ppp_key(&fi, s));
    changed(PvrVdmPdsState::default(), 5, Some(0), pds_state_key);
    changed(PvrVdmVsState::default(), 7, Some(0), vdm_state_key);

    let at = PvrOffsetWord { dw: 1, mask: !15 };
    let (mut kept, mut out) = (KeptWords::<2, 3>::ZERO, [0u32; 3]);
    assert_eq!(kept.copy_to(&[0, 0], 0, &mut out), None, "nothing kept");
    kept.keep(&[5, 6], &[1, 0x120, 3], at);
    assert_eq!(kept.copy_to(&[5, 6], 0x340, &mut out), Some(3));
    assert_eq!(out, [1, 0x340, 3]);
    assert_eq!(kept.copy_to(&[5, 7], 0x340, &mut out), None);
    assert_eq!(kept.copy_to(&[5, 6], 0x348, &mut out), None, "an offset the builder refuses");
}

/// A failed draw forgets the kept words, and a new frame starts without
/// them; a field refused after kept words were used still refuses its draw
/// and leaves the frame alone.
#[test]
fn a_failed_draw_and_a_new_frame_forget_the_kept_state_words() {
    let rig = Rig::new();
    with_gen(|g| g.patchable_state = true);
    let d = rig.draw(3);
    let more = GlesDraw { do_clear: false, ..d };
    let builds = || with_gen(|g| g.state_builds);
    assert_eq!(draw(&d), 0);
    let first = builds();
    assert_eq!(draw(&more), 0);
    assert_eq!(builds(), first, "the same inputs: kept");

    let frame = || {
        let b = rig.b();
        (b.pds.bump, b.gen.bump, b.ndraws, b.vdm_dw, b.term_gpu)
    };
    let before = frame();
    let mut other = more;
    other.depth_test = true;
    with_gen(|g| g.refuse_ppp_block = true);
    assert_eq!(draw(&other), -E2BIG);
    with_gen(|g| g.refuse_ppp_block = false);
    assert_eq!(frame(), before);
    assert_eq!(rig.b().kept.ppp.n + rig.b().kept.term.n + rig.b().kept.vdm.n, 0, "forgotten");
    /* the last block of the draw refused, after the others were kept */
    with_gen(|g| g.refuse_index_list = true);
    assert_eq!(draw(&more), -E2BIG);
    with_gen(|g| g.refuse_index_list = false);
    assert_eq!(frame(), before);
    assert_eq!(rig.b().kept.ppp.n + rig.b().kept.term.n + rig.b().kept.vdm.n, 0, "forgotten");
    assert!(rig.kicks().is_empty(), "a refusal submits nothing");
    assert_eq!(draw(&more), 0);

    let before = builds();
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(draw(&d), 0);
    let after = builds();
    assert!(after[0] > before[0] && after[1] > before[1] && after[3] > before[3], "{before:?} {after:?}");
}

/// The real builders' words (tests/pvr_state_words_patch.c, built here with
/// the driver's C and Mesa's csbgen): the block built for one PDS data
/// offset, kept and patched to another, equals the block built for that
/// one, for each bit of the offset and with the optional PPP words present
/// or not.
#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
#[test]
fn a_patched_state_block_equals_a_fresh_one() {
    let text = run_pds_generator("pvr_state_words_patch.c");
    let mut seen = std::collections::BTreeSet::new();
    for line in text.lines() {
        let mut f = line.split(' ');
        let mut next = || f.next().unwrap_or_else(|| panic!("{line}"));
        let block = next();
        let hex = |s: &str| u32::from_str_radix(s, 16).unwrap();
        let (dw, mask, to) = (hex(next()), hex(next()), hex(next()));
        let words = |s: &str| -> Vec<u32> { s.split(',').map(hex).collect() };
        let (kept_words, fresh) = (words(next()), words(next()));
        assert_eq!(mask, !15, "a 16-byte aligned 32-bit offset: {line}");
        let mut kept = KeptWords::<1, { PVR_PPP_BLOCK_MAX_DWORDS as usize }>::ZERO;
        kept.keep(&[0], &kept_words, PvrOffsetWord { dw, mask });
        let mut out = [0u32; PVR_PPP_BLOCK_MAX_DWORDS as usize];
        assert_eq!(kept.copy_to(&[0], to, &mut out), Some(fresh.len()), "{line}");
        assert_eq!(out[..fresh.len()], fresh, "{line}");
        seen.insert((block.to_string(), fresh.len(), to));
    }
    for bit in 4..32 {
        for (block, n) in [("ppp", 19), ("ppp", 20), ("ppp", 25), ("ppp", 28), ("pds", 3), ("vdm", 5)] {
            assert!(seen.contains(&(block.to_string(), n, 1 << bit)), "{block} of {n} dwords, bit {bit}");
        }
    }
}

/// A multisampled frame split in two (a full arena, the draw cap, glFinish)
/// must keep its samples: the GL's multisample buffer survives a flush. The
/// backend resolves a 4x frame on its end-of-tile store (PBE `downscale`)
/// and the next kick opens with the colour-load quad, which used to sample
/// the resolved target once per pixel and write that colour to all four
/// samples: a sample the frame's later draws leave uncovered held the
/// average, not its own colour. Correct is a reload of each sample from a
/// store of each sample: the load quad runs per sample.
#[test]
fn a_split_multisampled_frame_reloads_each_sample_not_the_resolved_colour() {
    let rig = Rig::new();
    with_platform(|p| p.kick_usc_rates.clear());
    let mut d = rig.draw(3);
    d.samples = 4;
    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    d.do_clear = false;
    assert_eq!(draw(&d), 0, "the frame goes on in a second kick");
    assert_eq!(pvr_backend_flush(), 0);
    let load = heap_off_of(rig.b().fbload_fs.gpu) as u64;
    let rates: Vec<u32> = with_platform(|p| p.kick_usc_rates.iter().filter(|r| r.0 == load).map(|r| r.1).collect());
    assert_eq!(rates, [PDS_DOUTU_SAMPLE_RATE_FULL], "the second kick's load quad");
}

/// PBE REG_WORD0.downscale (pbestate.xml:255): the emit resolves the samples.
const PBE_WORD0_DOWNSCALE: u64 = 1 << 56;

/// The sample rates the load program ran at, in kick order.
fn load_rates(rig: &Rig) -> Vec<u32> {
    let load = heap_off_of(rig.b().fbload_fs.gpu) as u64;
    with_platform(|p| p.kick_usc_rates.iter().filter(|r| r.0 == load).map(|r| r.1).collect())
}

/// The texture descriptor the most recent draw DMA'd (sh0..): the first
/// common-store kick, at destination 0, at least one descriptor long.
fn last_desc_word(rig: &Rig, dword: u64) -> u32 {
    let kicks = rig.dma_kicks();
    let last = kicks.last().expect("a draw with a common-store DMA");
    let (addr, _, _) =
        *last.iter().find(|k| k.2 == 0 && k.1 >= TEX_DESC_DWORDS).expect("a texture descriptor in the DMA");
    rig.gpu_u32(addr + 4 * dword)
}

/// A 4x frame flushed before more drawing (glReadPixels, glFinish) stores
/// its samples beside the resolved colour: the kick emits the attachment
/// twice, resolved (`downscale`) into the target and unresolved into the
/// sample store, from the same output registers, over the target's extent
/// and pitch. The next kick's load quad binds the store as the target's
/// multisampled image (TEXSTATE_IMAGE_WORD0 `smpcnt` = log2 4) with the
/// same program, at the full sample rate, and that kick stores the samples
/// again: the frame may go on once more.
#[test]
fn a_4x_kick_before_a_readback_stores_its_samples_and_the_next_kick_loads_them() {
    let rig = Rig::new();
    with_platform(|p| p.kick_usc_rates.clear());
    let mut d = rig.draw(3);
    d.samples = 4;
    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    let store = rig.b().ms.slot[0].mem.gpu;
    assert_ne!(store, 0, "the sample store was allocated");
    assert_eq!(rig.b().ms.slot[0].mem.size, 4 * 64 * 64 * 4, "four RGBA8 images' worth");
    let (k, _) = rig.kicks()[0].clone();
    assert_eq!(k.frag.num_rt, 2, "the resolved target and the samples");
    let e = rig.eot_emits()[0].clone();
    assert_eq!(emit_address(e[0], e[1]), d.target_gpu);
    assert_eq!(emit_address(e[2], e[3]), store);
    assert_eq!((e[3] >> 14) & 3, (e[1] >> 14) & 3, "the samples from the target's output registers");
    assert_eq!((e[3] >> 16) & 7, 1, "mrt_index 1");
    assert_eq!((e[3] >> 7) & 0x3f, (e[1] >> 7) & 0x3f, "the target's pack mode");
    assert_ne!(k.frag.pbe_word[0][0] & PBE_WORD0_DOWNSCALE, 0, "the target takes the resolved colour");
    assert_eq!(k.frag.pbe_word[1][0] & PBE_WORD0_DOWNSCALE, 0, "the store takes every sample");
    assert_eq!(k.frag.pbe_word[1][0], k.frag.pbe_word[0][0] & !PBE_WORD0_DOWNSCALE, "the same stride and layout");
    assert_eq!(k.frag.pbe_word[1][1], k.frag.pbe_word[0][1], "over the target's extent");
    assert!(rig.b().ms.holding(&d).is_some());
    /* the owner report claims the store's bytes too */
    let _ = rig.logs();
    let kib = pvr_backend_pool_owners();
    let live: usize = with_platform(|p| p.allocs.values().map(|a| a.size.div_ceil(4096) * 4096).sum());
    assert_eq!(kib as usize * 1024, live, "the backend owner lines do not balance: {:?}", rig.logs());

    /* the frame goes on: the store, bound as the target's 4x image */
    d.do_clear = false;
    assert_eq!(draw(&d), 0);
    let ld = rig.fbload().load_draw;
    assert_eq!(rig.b().frame_quads, 1, "the frame starts with the load quad");
    assert_eq!(ld.fs_usc_gpu, rig.b().fbload_fs.gpu, "the same load program");
    let t = ld.textures[0];
    assert_eq!((t.base_gpu, t.width, t.height, t.stride_texels), (store, 64, 64, 64));
    assert!(loads_samples(rig.b(), &ld));
    assert_eq!(last_desc_word(&rig, 1) >> 30, 2, "smpcnt: log2 of 4 samples");
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(load_rates(&rig), [PDS_DOUTU_SAMPLE_RATE_FULL], "each instance its own sample");
    assert_eq!(rig.kicks()[1].0.frag.num_rt, 2, "stored again: the frame may go on once more");
    assert!(rig.b().ms.holding(&d).is_some());

    /* a frame that clears does not read them, and holds them when it ends */
    let mut c = d;
    c.do_clear = true;
    assert_eq!(draw(&c), 0);
    assert_eq!(rig.b().frame_quads, 0, "no load quad");
    assert_eq!(pvr_backend_flush(), 0);
    assert!(rig.b().ms.holding(&d).is_some(), "the clear's kick stored its samples too");
}

/// A swap ends the frame: its kick stores the resolved colour only (the
/// samples would never be read), and a frame drawn into the surface after
/// it, without a clear, reloads that colour as before, once per pixel.
#[test]
fn a_swap_kick_keeps_no_samples_and_the_next_frame_reloads_the_resolved_colour() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.samples = 4;
    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    d.do_clear = false;
    assert_eq!(draw(&d), 0);
    assert_eq!(rig.fbload().load_draw.textures[0].base_gpu, rig.b().ms.slot[0].mem.gpu, "the split's reload");
    pvr_backend_surface_swapped(d.target_gpu);
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.kicks()[1].0.frag.num_rt, 1, "the swap's kick: the resolved colour alone");
    assert!(rig.b().ms.holding(&d).is_none(), "the samples are stale");
    with_platform(|p| p.kick_usc_rates.clear());
    assert_eq!(draw(&d), 0);
    assert_eq!(rig.fbload().load_draw.textures[0].base_gpu, d.target_gpu, "the resolved colour");
    assert_eq!(last_desc_word(&rig, 1) >> 30, 0, "a single-sampled image");
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(load_rates(&rig), [PDS_DOUTU_SAMPLE_RATE_INSTANCE]);
    /* a swap of another surface is not this frame's */
    assert_eq!(draw(&d), 0);
    pvr_backend_surface_swapped(d.target_gpu + 0x10_0000);
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(rig.kicks()[3].0.frag.num_rt, 2);
}

/// The split dEQP's 1024-draw frame hit (`a4f64950`): the draw past the
/// cap opens the next kick, which reloads each sample from the store the
/// first kick wrote. A 1x frame stores no samples and reloads as before.
#[test]
fn a_4x_frame_split_at_the_draw_cap_or_a_full_arena_keeps_its_samples() {
    let rig = Rig::new();
    with_platform(|p| p.kick_usc_rates.clear());
    let mut d = rig.draw(3);
    d.samples = 4;
    assert_eq!(draw(&d), 0);
    d.do_clear = false;
    for _ in 1..=MAX_DRAWS_PER_FRAME {
        assert_eq!(draw(&d), 0);
    }
    assert_eq!(rig.kicks().len(), 1, "the draw past the cap split the frame");
    assert_eq!(rig.kicks()[0].0.frag.num_rt, 2, "the first kick stored its samples");
    assert_eq!(rig.fbload().load_draw.textures[0].base_gpu, rig.b().ms.slot[0].mem.gpu);
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(load_rates(&rig), [PDS_DOUTU_SAMPLE_RATE_FULL]);

    /* a full general arena: 16 KiB, which the second staged index list of
     * 10000 u16 does not fit beside the first's pieces */
    restart_with_arenas(2, 16, 64);
    rig.reset_records();
    with_platform(|p| p.kick_usc_rates.clear());
    let idx: Vec<u16> = (0..10000u16).collect();
    let mut s = staged_index_draw(&rig, &idx);
    s.samples = 4;
    assert_eq!(draw(&s), 0);
    s.do_clear = false;
    assert_eq!(draw(&s), 0);
    assert!(!rig.kicks().is_empty(), "the arena split the frame");
    assert!(rig.kicks().iter().all(|(k, _)| k.frag.num_rt == 2), "every kick stored its samples");
    assert_eq!(pvr_backend_flush(), 0);
    let rates = load_rates(&rig);
    assert!(!rates.is_empty() && rates.iter().all(|&r| r == PDS_DOUTU_SAMPLE_RATE_FULL), "{rates:?}");

    /* 1x: the path as it was */
    restart_with_arenas(4, 1024, 768);
    rig.reset_records();
    with_platform(|p| p.kick_usc_rates.clear());
    let mut one = rig.draw(3);
    assert_eq!(draw(&one), 0);
    assert_eq!(pvr_backend_flush(), 0);
    one.do_clear = false;
    assert_eq!(draw(&one), 0);
    assert_eq!(pvr_backend_flush(), 0);
    assert!(rig.kicks().iter().all(|(k, _)| k.frag.num_rt == 1));
    assert_eq!(rig.fbload().load_draw.textures[0].base_gpu, one.target_gpu);
    assert_eq!(load_rates(&rig), [PDS_DOUTU_SAMPLE_RATE_INSTANCE]);
}

/* ---- integer render targets (docs/es3/pvr-formats.md 2.3, 5) -------------- */

/// A 64x64 integer target of `format` for [`Rig::draw`]'s draw: one
/// attachment, nothing cleared yet.
fn int_target(d: &mut GlesDraw, format: u8) {
    d.target_format = format;
    d.num_targets = 1;
    d.targets[0] = GlesDrawTarget { gpu: d.target_gpu, w: 64, h: 64, format, out_shift: 0 };
}

/// A clear of an integer target is a quad through the clear-attach program
/// of the target's dwords (one for RGBA8UI, two for RGBA16I, four for
/// RGBA32UI), its uniform the raw values packed for the target
/// (`clear_uniform`), and the end-of-tile emit is the integer pack mode,
/// not normalised, 8 per channel, from output register 0.
#[test]
fn an_integer_target_is_cleared_by_a_quad_of_its_packed_dwords() {
    for (format, dwords, packed, packmode) in [
        (GLES_SURF_RGBA8UI, 1u16, [0x0403_0201u32, 0, 0, 0], csb::ROGUE_PBESTATE_PACKMODE_U8U8U8U8),
        (GLES_SURF_RGBA16I, 2, [0x0002_0001, 0x0004_0003, 0, 0], csb::ROGUE_PBESTATE_PACKMODE_S16S16S16S16),
        (GLES_SURF_RGBA32UI, 4, [1, 2, 3, 4], csb::ROGUE_PBESTATE_PACKMODE_U32U32U32U32),
    ] {
        let rig = Rig::new();
        let mut d = rig.draw(0);
        int_target(&mut d, format);
        d.clear_rgba = [1u32, 2, 3, 4].map(f32::from_bits);
        assert_eq!(draw(&d), 0, "{}", gles_surf_name(format));
        let (b, fl) = (rig.b(), rig.fbload());
        let ld = &fl.load_draw;
        let want_gpu = match dwords {
            1 => b.clear_fs.gpu,
            2 => b.clear_fs2.gpu,
            _ => b.clear_fs4.gpu,
        };
        assert_eq!(
            (ld.fs_usc_gpu, ld.fs_uniform_dwords),
            (want_gpu, dwords),
            "{}: the program",
            gles_surf_name(format)
        );
        assert!(ld.color_write && ld.num_textures == 0, "{}: a colour quad", gles_surf_name(format));
        assert_eq!(fl.clear_pack, packed, "{}: the packed colour", gles_surf_name(format));
        // SAFETY: the uniform pointer is the clear's packed block, `dwords` long.
        let uni = unsafe { core::slice::from_raw_parts(ld.fs_uniform_cpu as *const u32, dwords as usize) };
        assert_eq!(uni, &packed[..dwords as usize]);
        assert_eq!(pvr_backend_flush(), 0);
        let emits = rig.eot_emits();
        let w1 = emits.last().expect("an end-of-tile program")[1] as u64;
        assert_eq!((w1 >> 7) & 0x3f, u64::from(packmode), "{}: packmode", gles_surf_name(format));
        assert_eq!((w1 >> 13) & 1, 0, "{}: not normalised", gles_surf_name(format));
        assert_eq!((w1 >> 14) & 3, 0, "{}: from output register 0", gles_surf_name(format));
        assert_eq!(
            (w1 >> 19) & 1,
            u64::from(csb::ROGUE_PBESTATE_SOURCE_FORMAT_8_PER_CHANNEL),
            "{}: 8 per channel",
            gles_surf_name(format)
        );
    }
}

/// A two-attachment frame of `formats` for [`Rig::draw`]'s draw, the
/// second attachment 1 MiB past the first.
fn two_targets(d: &mut GlesDraw, formats: [u8; 2]) {
    int_target(d, formats[0]);
    d.num_targets = 2;
    d.targets[1] = GlesDrawTarget { gpu: d.target_gpu + 0x10_0000, w: 64, h: 64, format: formats[1], out_shift: 0 };
}

/// The background clear of the kick a frame was flushed as: the kick, the
/// four dwords the background colour DMA uploads, and whether the kick
/// program is the frame set's own one-dword one.
fn background_clear(rig: &Rig) -> (PvrRenderKick, [u32; 4], bool) {
    let (bg, one) = (rig.b().bg_color.gpu, rig.b().bg_kick_off);
    assert_eq!(pvr_backend_flush(), 0);
    let (k, _) = rig.kicks().last().cloned().expect("a kick");
    let col = core::array::from_fn(|i| rig.gpu_u32(bg + 4 * i as u64));
    let kick = (k.frag.pds_bgnd[0] & 0xffff_ffff) as u32;
    (k, col, kick == one)
}

/// A full clear of two attachments, some or all integer, is the background
/// object's ([`mrt_clear_dwords`]), not a load and a quad per attachment:
/// the frame loads nothing, the background colour upload and the USC clear
/// registers hold each attachment's own packed dwords ([`clear_uniform`] for
/// its format) at the register the end-of-tile emit stores it from, the
/// kick program is the two-dword one, and the emit reads attachment 1 from
/// register 1 in its integer pack mode. Attachment 0 keeps its clear quad
/// when it is integer ([`clears_by_quad`]); an RGBA8 attachment 0 beside an
/// integer one has none.
#[test]
fn a_clear_of_two_integer_attachments_writes_each_ones_packed_dwords() {
    let raw = [1u32, 2, 3, 4].map(f32::from_bits);
    let rgba8 = pack_rgba8(&raw);
    for (formats, regs, quads) in [
        ([GLES_SURF_RGBA8UI, GLES_SURF_RGBA8UI], [0x0403_0201u32, 0x0403_0201, 0, 0], 1u32),
        ([GLES_SURF_R32UI, GLES_SURF_RG16UI], [1, 0x0002_0001, 0, 0], 1),
        ([GLES_SURF_RGBA8888, GLES_SURF_RGBA8UI], [rgba8, 0x0403_0201, 0, 0], 0),
    ] {
        let name = format!("{} + {}", gles_surf_name(formats[0]), gles_surf_name(formats[1]));
        let rig = Rig::new();
        let mut d = rig.draw(0);
        two_targets(&mut d, formats);
        d.clear_rgba = raw;
        assert_eq!(draw(&d), 0, "{name}");
        let b = rig.b();
        assert_eq!(mrt_clear_dwords(b), 2, "{name}: the two-dword background clear");
        assert_eq!(mrt_clear_registers(b), regs, "{name}: each attachment's dwords at its register");
        assert!(!b.frame_loads_color, "{name}: the frame loads nothing");
        assert_eq!(b.frame_quads, quads, "{name}: attachment 0's clear quad alone");
        assert!(rig.fbload().loads.iter().all(|l| l.tex.base_gpu == 0), "{name}: no attachment load");
        let two = b.bg_kick2_off;
        let (k, col, one) = background_clear(&rig);
        assert_eq!(col, regs, "{name}: the background colour upload");
        assert_eq!(k.frag.usc_clear_register, regs, "{name}: the USC clear registers");
        assert!(!one, "{name}: not the one-dword program");
        assert_eq!((k.frag.pds_bgnd[0] & 0xffff_ffff) as u32, two, "{name}: the two-dword kick program");
        assert_eq!(k.frag.num_rt, 2, "{name}");
        let emits = rig.eot_emits();
        let e = emits.last().expect("an end-of-tile program");
        assert_eq!(e[..2], pbe_emit_words(d.target_gpu, formats[0], 0, 0), "{name}: attachment 0's emit");
        assert_eq!(e[2..4], pbe_emit_words(d.targets[1].gpu, formats[1], 1, 1), "{name}: attachment 1 from register 1");
        assert_eq!((u64::from(e[3]) >> 13) & 1, 0, "{name}: attachment 1 not normalised");
        assert!(
            !rig.logs().iter().any(|l| l.contains("refused") || l.contains("not cleared")),
            "{name}: {:?}",
            rig.logs()
        );
    }
}

/// RGBA8UI beside RGBA16UI: the two-dword attachment starts on the even
/// register after the one-dword one, as the emit lays them out, so the
/// clear writes four registers with register 1 left 0. On a four-pair
/// backend (the GL core's draw-target count 4, `backend_draws_targets`)
/// that is the four-dword background program; a three-pair backend (the
/// count 3: a `report-es2` build's own) has no kick for it, so the clear is
/// the per-attachment quads over the frame's load
/// ([`clear_by_target_quads`]), attachment 1's quad writing registers 2 and
/// 3. The count is set either way, so both arms run whatever
/// `backend::DRAW_TARGETS` the build has.
#[test]
fn a_clear_of_an_aligned_integer_attachment_pair_fills_four_registers_or_falls_back() {
    for four in [false, true] {
        let rig = Rig::new();
        rig.gl.backend_draws_targets(if four { 4 } else { 3 });
        restart_with_arenas(4, 1024, 768);
        assert_eq!(rig.b().eot_pairs, if four { 4 } else { 3 }, "the backend's pairs");
        let mut d = rig.draw(0);
        two_targets(&mut d, [GLES_SURF_RGBA8UI, GLES_SURF_RGBA16UI]);
        d.clear_rgba = [1u32, 2, 3, 4].map(f32::from_bits);
        assert_eq!(draw(&d), 0, "four pairs {four}");
        let b = rig.b();
        let regs = [0x0403_0201u32, 0, 0x0002_0001, 0x0004_0003];
        assert_eq!(attachment_out_reg(b, 1), Some(2), "attachment 1 on the even pair");
        if four {
            assert_eq!(mrt_clear_dwords(b), 4, "the four-dword background clear");
            assert_eq!(mrt_clear_registers(b), regs);
            assert!(!b.frame_loads_color && b.frame_quads == 1, "no load; attachment 0's clear quad");
            let four_kick = b.bg_kick4_off;
            assert_ne!(four_kick, 0, "the four-dword kick was built");
            let (k, col, _) = background_clear(&rig);
            assert_eq!(col, regs, "the background colour upload");
            assert_eq!(k.frag.usc_clear_register, regs, "the USC clear registers");
            assert_eq!((k.frag.pds_bgnd[0] & 0xffff_ffff) as u32, four_kick, "the four-dword kick program");
        } else {
            assert_eq!(mrt_clear_dwords(b), 0, "no four-dword kick on a three-pair backend");
            assert!(b.frame_loads_color, "the frame loads every attachment");
            let fl = rig.fbload();
            assert_eq!(fl.loads[1].tex.base_gpu, d.targets[1].gpu, "attachment 1 loaded");
            assert_eq!((b.frame_quads, b.ndraws), (2, 4), "two loads, then two clear quads");
            assert_eq!(fl.clear_pack, [0x0002_0001, 0x0004_0003, 0, 0], "attachment 1's quad: its dwords");
            assert_eq!(fl.load_draw.fs_usc_gpu, b.clear_fs_at[1][1].gpu, "the two-dword program moved to register 2");
            assert!(!b.frame_cleared, "the quads carry the colour, not the background object");
            let (_, _, one) = background_clear(&rig);
            assert!(one, "the one-dword background program");
        }
        let emits = rig.eot_emits();
        let e = emits.last().expect("an end-of-tile program");
        assert_eq!(e[2..4], pbe_emit_words(d.targets[1].gpu, GLES_SURF_RGBA16UI, 2, 1), "attachment 1 from register 2");
    }
}

/// A glClear fused into a draw of two integer attachments of one layout
/// (dEQP's executor clears, then draws): the draw is drawn
/// (`int_targets_drawn`) with the frame's background clear carrying
/// both attachments' values, no load. A clear under a colour mask that keeps
/// channels stays refused with the draw, by name.
#[test]
fn a_draw_fused_with_a_full_clear_of_two_integer_targets_is_drawn() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    two_targets(&mut d, [GLES_SURF_R32UI, GLES_SURF_R32UI]);
    d.clear_rgba = [7u32, 8, 9, 10].map(f32::from_bits);
    let mut fs = ShcShader::ZERO;
    fs.meta_off = SHC_NO_META;
    fs.temps = 3;
    fs.num_outputs = 2;
    fs.blend_key = shaderc::shc_blend_key_int_rt(shaderc::ShcIntRt { channels: 1, bits: 32, signed: false });
    d.fs = &fs;
    assert!(d.do_clear && d.clear_color_mask == 0xf, "the rig's draw clears every channel");
    assert!(int_targets_drawn(&d, Some(&fs)).is_ok(), "a full clear fused into the draw");
    let masked = GlesDraw { clear_color_mask: 0b0011, ..d };
    assert!(int_targets_drawn(&masked, Some(&fs)).is_err(), "a masked clear");
    assert_eq!(draw(&masked), -util::ENOTSUP);
    assert!(rig.logs().iter().any(|l| l.contains("integer colour attachment beside")), "{:?}", rig.logs());

    assert_eq!(draw(&d), 0);
    let b = rig.b();
    assert!(!b.frame_loads_color, "no load");
    assert_eq!(b.frame_quads, 1, "attachment 0's clear quad");
    assert_eq!(b.ndraws, 2, "the quad and the draw");
    assert_eq!(mrt_clear_registers(b), [7, 7, 0, 0], "the red value for each attachment");
    let (k, col, _) = background_clear(&rig);
    assert_eq!(col, [7, 7, 0, 0]);
    assert_eq!(k.frag.usc_clear_register, [7, 7, 0, 0]);
    assert_eq!(k.frag.num_rt, 2);
}

/// A frame into an integer target that does not clear it first loads the
/// pixels back raw: the integer load program for the target's dwords over
/// the target bound as an unsigned texel of its size, NEAREST, one level,
/// whose descriptor is the TPU's U8/U16/U32/U32U32/U32U32U32U32 with no
/// pack format.
#[test]
fn a_frame_into_an_integer_target_loads_its_bits_back_raw() {
    for (format, idx, texfmt, tpu, bytes) in [
        (GLES_SURF_R8I, 0usize, PVR_TEXFMT_RAW8, csb::ROGUE_TEXSTATE_FORMAT_U8, 1u32),
        (GLES_SURF_RG8UI, 0, PVR_TEXFMT_RAW16, csb::ROGUE_TEXSTATE_FORMAT_U16, 2),
        (GLES_SURF_RGB10_A2UI, 0, PVR_TEXFMT_RAW32, csb::ROGUE_TEXSTATE_FORMAT_U32, 4),
        (GLES_SURF_RGBA16UI, 1, PVR_TEXFMT_RAW64, csb::ROGUE_TEXSTATE_FORMAT_U32U32, 8),
        (GLES_SURF_RGBA32I, 2, PVR_TEXFMT_RAW128, csb::ROGUE_TEXSTATE_FORMAT_U32U32U32U32, 16),
    ] {
        let rig = Rig::new();
        let mut d = rig.draw(3);
        d.do_clear = false;
        int_target(&mut d, format);
        assert_eq!(draw(&d), 0, "{}", gles_surf_name(format));
        let (b, fl) = (rig.b(), rig.fbload());
        assert_eq!(b.frame_quads, 1, "{}: the frame starts with the load quad", gles_surf_name(format));
        let ld = &fl.load_draw;
        assert_eq!(ld.fs_usc_gpu, b.fbload_fs_int[idx].gpu, "{}: the integer load", gles_surf_name(format));
        assert!(core::ptr::eq(ld.fs, &fl.fs_int_sh[idx]));
        assert_eq!(fl.fs_int_sh[idx].num_outputs as u32, surf_out_dwords(format), "{}", gles_surf_name(format));
        let t = ld.textures[0];
        assert_eq!((t.format, t.base_gpu, t.mip_levels), (texfmt, d.target_gpu, 1), "{}", gles_surf_name(format));
        let mut w = [0u32; TEX_DESC_DWORDS as usize];
        build_tex_desc(&mut w, &t, &mut 0);
        assert_eq!((w[0] >> 27) | ((w[1] & 3) << 5), tpu, "{}: the TPU format", gles_surf_name(format));
        assert_eq!(w[4], t.stride_texels * t.height * bytes, "{}: the layer", gles_surf_name(format));
        assert_eq!(w[7], 0x1f, "{}: no pack format", gles_surf_name(format));
    }
}

/// The program a frame load bound at `gpu`, `row`'s length ([`FBLOAD_ROWS`]),
/// read back from the platform's memory.
fn load_program(rig: &Rig, gpu: u64, row: usize) -> Vec<u32> {
    let n = internal(FBLOAD_ROWS[row]).usc_dw as u64;
    (0..n).map(|k| rig.gpu_u32(gpu + 4 * k)).collect()
}

/// The pixel output registers `words` writes, in order, as the online
/// compiler's decoder reads them: the destinations in the bank the
/// program's last group writes (it ends on its last output write), at
/// index 32 + register. Also checks that the groups end on the last byte.
#[cfg(feature = "shaderc-online")]
fn decoded_pixel_outputs(words: &[u32]) -> Vec<(usize, u32)> {
    use crate::shaderc::online::powervr::decode::decode_group;
    use crate::shaderc::online::powervr::operands::dsts;
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let mut dst = Vec::new();
    let mut off = 0;
    while off < bytes.len() {
        let g = decode_group(&bytes, off).unwrap_or_else(|e| panic!("the group at {off} does not decode: {e:?}"));
        dst.push((off, g.dst.as_ref().and_then(|d| dsts(d)[0]).map(|o| (o.bank, o.index))));
        off += g.total;
    }
    assert_eq!(off, bytes.len(), "the groups end on the last byte");
    let (_, Some((bank, _))) = *dst.last().expect("a program") else { panic!("ends without a destination") };
    dst.iter().filter_map(|&(off, d)| d.filter(|&(b, i)| b == bank && i >= 32).map(|(_, i)| (off, i - 32))).collect()
}

/// [`pixel_output_bytes`] finds exactly the pixel output writes the decoder
/// reads in every frame load program, outputs 0.. in order, and a copy with
/// them moved up by `reg` ([`fbload_program_at`]) decodes to the same
/// program writing outputs `reg`.. instead.
#[cfg(feature = "shaderc-online")]
#[test]
fn the_frame_load_programs_pixel_output_writes_are_found_and_moved() {
    for (row, &r) in FBLOAD_ROWS.iter().enumerate() {
        let words = internal_words(internal(r));
        let (at, n) = pixel_output_bytes(words).unwrap_or_else(|| panic!("row {row}: its output writes"));
        assert_eq!(n as u32, surf_dwords_of_row(row), "row {row}: one write per output dword");
        let want: Vec<(usize, u32)> = (0..n).map(|k| (at[k] - 7, k as u32)).collect();
        assert_eq!(decoded_pixel_outputs(words), want, "row {row}");
        for reg in 1..=PVR_BACKEND_MAX_OUT_REGS - n as u32 {
            let mut moved = words.to_vec();
            for &i in &at[..n] {
                moved[i / 4] += reg << (i % 4 * 8);
            }
            let want: Vec<(usize, u32)> = (0..n).map(|k| (at[k] - 7, k as u32 + reg)).collect();
            assert_eq!(decoded_pixel_outputs(&moved), want, "row {row} moved to register {reg}");
        }
    }
}

/// Two integer attachments of one layout (dEQP's shader executor, drawn by
/// `int_targets_drawn`, which never clears, so every such frame
/// loads): the frame load restores each attachment, not attachment 0 alone.
/// One load object per attachment, each reading its own attachment raw
/// through the R32UI layout's load program, and attachment 1's program
/// writing pixel output 1 -- the register the end-of-tile emit stores
/// attachment 1 from -- and nothing else.
#[test]
fn a_frame_into_several_integer_targets_loads_each_back_raw() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.do_clear = false;
    int_target(&mut d, GLES_SURF_R32UI);
    d.num_targets = 2;
    d.targets[1] =
        GlesDrawTarget { gpu: d.target_gpu + 0x10_0000, w: 64, h: 64, format: GLES_SURF_R32UI, out_shift: 0 };
    let mut fs = ShcShader::ZERO;
    fs.meta_off = SHC_NO_META;
    fs.temps = 3;
    fs.num_outputs = 2;
    fs.blend_key = shaderc::shc_blend_key_int_rt(shaderc::ShcIntRt { channels: 1, bits: 32, signed: false });
    d.fs = &fs;
    assert!(int_targets_drawn(&d, Some(&fs)).is_ok());
    assert_eq!(draw(&d), 0);
    let (b, fl) = (rig.b(), rig.fbload());
    assert_eq!(b.frame_quads, 2, "one load per attachment");
    let row = fbload_row(GLES_SURF_R32UI);
    assert_eq!(FBLOAD_ROWS[row], PVR_INTERNAL_FBLOAD_U32);
    for i in 0..2 {
        let l = fl.loads[i];
        assert_eq!(l.tex.base_gpu, d.targets[i].gpu, "attachment {i}: its own texture");
        assert_eq!((l.tex.width, l.tex.height, l.tex.mip_levels), (64, 64, 1), "attachment {i}");
        assert_eq!(l.tex.format, PVR_TEXFMT_RAW32, "attachment {i}: read raw");
        assert_eq!((l.row, l.out_reg), (row, i as u32), "attachment {i}: the R32UI load at output {i}");
    }
    assert_eq!(fl.loads[0].fs_usc_gpu, b.fbload_fs_int[0].gpu);
    assert_eq!(fl.loads[1].fs_usc_gpu, b.fbload_fs_at[row][0].gpu);
    assert!(core::ptr::eq(fl.load_draw.fs, &fl.fs_int_sh[0]), "the R32UI program's descriptor");
    assert!(!fl.load_draw.depth_test && !fl.load_draw.stencil && fl.load_draw.color_write);
    /* in submission order: neither load hides the other */
    assert_eq!(with_gen(|g| g.passtypes[..2].to_vec()), [PVR_PPP_PASSTYPE_TRANSLUCENT; 2]);
    /* attachment 1's program is the R32UI row with its one output write
     * moved from register 0 to 1 */
    let words = internal_words(internal(PVR_INTERNAL_FBLOAD_U32));
    let moved = load_program(&rig, fl.loads[1].fs_usc_gpu, row);
    let (at, n) = pixel_output_bytes(words).expect("the row's output write");
    assert_eq!(n, 1);
    let diff: Vec<usize> = (0..words.len() * 4)
        .filter(|&k| moved[k / 4] >> (k % 4 * 8) & 0xff != words[k / 4] >> (k % 4 * 8) & 0xff)
        .collect();
    assert_eq!(diff, [at[0]], "only the output write's destination differs");
    assert_eq!(moved[at[0] / 4] >> (at[0] % 4 * 8) & 0xff, 0x21, "special 33: pixel output 1");
    #[cfg(feature = "shaderc-online")]
    assert_eq!(decoded_pixel_outputs(&moved).iter().map(|&(_, r)| r).collect::<Vec<_>>(), [1]);
    /* the emit stores attachment 1 from that register */
    assert_eq!(pvr_backend_flush(), 0);
    let emits = rig.eot_emits();
    let e = emits.last().expect("an end-of-tile program");
    assert_eq!(((e[1] >> 14) & 3, (e[3] >> 14) & 3), (0, 1), "source_pos of attachments 0 and 1");
}

/// Float attachments go through the same load: two RGBA8 attachments load
/// as two RGBA8 objects, the second writing output 1; RGBA8 beside RGBA16F
/// loads the second through the RGBA16F program, writing its two halves to
/// the even pair 2, 3 the emit reads it from.
#[test]
fn a_frame_into_several_float_targets_loads_each_back() {
    for (second, row, reg) in [(GLES_SURF_RGBA8888, 0usize, 1u32), (GLES_SURF_RGBA16F, 1, 2)] {
        let rig = Rig::new();
        let mut d = rig.draw(3);
        d.do_clear = false;
        d.target_format = GLES_SURF_RGBA8888;
        d.num_targets = 2;
        d.targets[0] = GlesDrawTarget { gpu: d.target_gpu, w: 64, h: 64, format: GLES_SURF_RGBA8888, out_shift: 0 };
        d.targets[1] = GlesDrawTarget { gpu: d.target_gpu + 0x10_0000, w: 32, h: 32, format: second, out_shift: 0 };
        let fs = (second != GLES_SURF_RGBA8888).then(|| mixed_fs(&d));
        if let Some(f) = fs.as_ref() {
            d.fs = f;
        }
        assert_eq!(draw(&d), 0, "{}", gles_surf_name(second));
        let (b, fl) = (rig.b(), rig.fbload());
        assert_eq!(b.frame_quads, 2, "{}: one load per attachment", gles_surf_name(second));
        let (l0, l1) = (fl.loads[0], fl.loads[1]);
        assert_eq!((l0.tex.base_gpu, l0.row, l0.out_reg, l0.fs_usc_gpu), (d.target_gpu, 0, 0, b.fbload_fs.gpu));
        assert_eq!(
            (l1.tex.base_gpu, l1.tex.width, l1.tex.stride_texels, l1.tex.format),
            (d.targets[1].gpu, 32, 32, gles_surf_texfmt(second)),
            "{}: its own texture",
            gles_surf_name(second)
        );
        assert_eq!((l1.row, l1.out_reg), (row, reg), "{}", gles_surf_name(second));
        assert_eq!(l1.fs_usc_gpu, b.fbload_fs_at[row][reg as usize - 1].gpu, "{}", gles_surf_name(second));
        let moved = load_program(&rig, l1.fs_usc_gpu, row);
        let (at, n) = pixel_output_bytes(internal_words(internal(FBLOAD_ROWS[row]))).expect("its output writes");
        let regs: Vec<u32> = at[..n].iter().map(|&i| (moved[i / 4] >> (i % 4 * 8) & 0xff) - 0x20).collect();
        let want: Vec<u32> = (reg..reg + surf_out_dwords(second)).collect();
        assert_eq!(regs, want, "{}: the registers it writes", gles_surf_name(second));
        #[cfg(feature = "shaderc-online")]
        assert_eq!(decoded_pixel_outputs(&moved).iter().map(|&(_, r)| r).collect::<Vec<_>>(), want);
        assert_eq!(pvr_backend_flush(), 0);
        let e = rig.eot_emits().last().expect("an end-of-tile program").clone();
        assert_eq!((e[3] >> 14) & 3, reg, "{}: the emit's source_pos", gles_surf_name(second));
    }
}

/// What the PowerVR cannot do with an integer target is refused by name:
/// a clear whose colour mask keeps some of its channels (of one attachment,
/// and of two integer ones, whose full clear the background object carries),
/// and an integer attachment beside another one.
#[test]
fn integer_targets_refuse_partial_masks_and_company() {
    let rig = Rig::new();
    let mut d = rig.draw(0);
    int_target(&mut d, GLES_SURF_RGBA8UI);
    d.clear_quad = true;
    d.clear_color_mask = 0b0011;
    assert_eq!(draw(&d), -util::ENOTSUP);
    let masked = "colour mask that keeps some channels of a RGBA8UI";
    assert!(rig.logs().iter().any(|l| l.contains(masked)), "{:?}", rig.logs());
    /* the same mask over two integer attachments: the same refusal (logged
     * once per cause), not the integer-beside-another one */
    let mut pair = rig.draw(0);
    two_targets(&mut pair, [GLES_SURF_RGBA8UI, GLES_SURF_RGBA8UI]);
    pair.clear_quad = true;
    pair.clear_color_mask = 0b0011;
    assert_eq!(draw(&pair), -util::ENOTSUP);
    assert!(!rig.logs().iter().any(|l| l.contains("integer colour attachment beside")), "{:?}", rig.logs());
    /* R8UI has only red: a mask leaving red on writes it whole */
    let mut r = rig.draw(0);
    int_target(&mut r, GLES_SURF_R8UI);
    r.clear_quad = true;
    r.clear_color_mask = 0b0001;
    assert_eq!(draw(&r), 0);
    let mut m = rig.draw(3);
    m.num_targets = 2;
    m.targets[0] = GlesDrawTarget { gpu: m.target_gpu, w: 64, h: 64, format: GLES_SURF_RGBA8888, out_shift: 0 };
    m.targets[1] =
        GlesDrawTarget { gpu: m.target_gpu + 0x10_0000, w: 64, h: 64, format: GLES_SURF_R32UI, out_shift: 0 };
    assert_eq!(draw(&m), -util::ENOTSUP);
    assert!(rig.logs().iter().any(|l| l.contains("integer colour attachment beside")), "{:?}", rig.logs());

    /* the same RGBA8 + R32UI draw under the program of its mixed key is
     * drawn; under blending or a colour mask that keeps some channels (the
     * mixed key carries neither) it is refused by name, and so is an sRGB
     * attachment in the mix */
    use super::super::target_keys::*;
    let mut fs = ShcShader::ZERO;
    fs.meta_off = SHC_NO_META;
    fs.temps = 3;
    fs.num_outputs = 2;
    fs.blend_key = super::super::target_keys::draw_mixed_key(&m).expect("a mix");
    m.fs = &fs;
    m.do_clear = false;
    assert_eq!(int_targets_drawn(&m, Some(&fs)), Ok(()));
    for (why, d) in
        [(REFUSE_MIX_BLEND, GlesDraw { blend: true, ..m }), (REFUSE_MIX_MASK, GlesDraw { color_mask: 0b0111, ..m })]
    {
        assert_eq!(int_targets_drawn(&d, Some(&fs)), Err(why));
        assert_eq!(draw(&d), -util::ENOTSUP, "{why}");
        assert!(rig.logs().iter().any(|l| l == why), "{why}: {:?}", rig.logs());
    }
    /* a clear under a mask that keeps channels, fused in: refused by its
     * own line where the mask keeps some channels of an attachment past
     * the first (here RGBA8 beside an integer attachment 0); RGBA8's red
     * and green over its masked program, R32UI's red whole, is drawn
     * (a_mix_cleared_then_drawn_clears_each_attachment_in_its_class) */
    let masked = GlesDraw { do_clear: true, clear_color_mask: 0b0011, ..m };
    assert_eq!(int_targets_drawn(&masked, Some(&fs)), Ok(()));
    let mut im = masked;
    two_targets(&mut im, [GLES_SURF_R32UI, GLES_SURF_RGBA8888]);
    let ifs_masked = ShcShader { blend_key: super::super::target_keys::draw_mixed_key(&im).expect("a mix"), ..fs };
    assert_eq!(int_targets_drawn(&im, Some(&ifs_masked)), Err(REFUSE_MIX_CLEAR_MASK));
    assert_eq!(draw(&im), -util::ENOTSUP);
    assert!(rig.logs().iter().any(|l| l == REFUSE_MIX_CLEAR_MASK), "{:?}", rig.logs());
    /* every channel off is the ISP's: nothing of the mask reaches the program */
    let off = GlesDraw { color_write: false, color_mask: 0, ..m };
    assert_eq!(int_targets_drawn(&off, Some(&fs)), Ok(()));
    /* a mix past the pixel's four registers (RGBA8 beside RGBA32UI): the
     * second attachment is stored to tile buffer 0 (`eot2_tb1`). Under
     * another list's program the draw is refused; the program of its own
     * mixed key, which spans RGBA8's one register and stores one target, is
     * accepted, and one that stores nothing is not */
    {
        let mut w = m;
        two_targets(&mut w, [GLES_SURF_RGBA8888, GLES_SURF_RGBA32UI]);
        assert_eq!(int_targets_drawn(&w, Some(&fs)), Err(REFUSE_NOT_A_MIX));
        assert_eq!(draw(&w), -util::ENOTSUP);
        let key = super::super::target_keys::draw_mixed_key(&w).expect("a mix");
        let own = ShcShader { blend_key: key, num_outputs: 1, num_tile_buffers: 1, ..fs };
        assert_eq!(int_targets_drawn(&w, Some(&own)), Ok(()));
        let stores_nothing = ShcShader { num_tile_buffers: 0, ..own };
        assert_eq!(int_targets_drawn(&w, Some(&stores_nothing)), Err(REFUSE_NOT_A_MIX));
    }
    /* two RGBA32UI, one layout past the four registers: the second is
     * stored to a tile buffer (tests/pvr_int_spill.rs), so the list is
     * refused here only for its program, `fs` being another list's */
    {
        let mut w = m;
        two_targets(&mut w, [GLES_SURF_RGBA32UI, GLES_SURF_RGBA32UI]);
        assert_eq!(int_targets_drawn(&w, Some(&fs)), Err(REFUSE_NOT_A_MIX));
        assert_eq!(draw(&w), -util::ENOTSUP);
    }
    /* an integer attachment 0: `blend` is off for it whatever GL_BLEND is
     * (ES 3.0 4.1.8), so the factors decide; the replace is drawn */
    let mut ib = m;
    two_targets(&mut ib, [GLES_SURF_R32UI, GLES_SURF_RGBA8888]);
    let ifs = ShcShader { blend_key: super::super::target_keys::draw_mixed_key(&ib).expect("a mix"), ..fs };
    let (one, zero) = (shaderc::SHC_BF_ONE as u8, shaderc::SHC_BF_ZERO as u8);
    let replace =
        GlesDraw { blend_src_rgb: one, blend_dst_rgb: zero, blend_src_alpha: one, blend_dst_alpha: zero, ..ib };
    assert_eq!(int_targets_drawn(&replace, Some(&ifs)), Ok(()));
    let alpha = GlesDraw { blend_src_rgb: shaderc::SHC_BF_SRC_ALPHA as u8, ..replace };
    assert_eq!(int_targets_drawn(&alpha, Some(&ifs)), Err(REFUSE_MIX_BLEND), "a factor");
    let min = GlesDraw { blend_eq_alpha: shaderc::SHC_BLEND_MIN as u8, ..replace };
    assert_eq!(int_targets_drawn(&min, Some(&ifs)), Err(REFUSE_MIX_BLEND), "an equation");
    assert_eq!(draw(&m), 0, "the mix under its program");
    assert_eq!(rig.b().num_targets, 2);
}

/// The registers a mix's per-target keys lay its outputs at
/// (`shc_mixed_out_layout`, the compiler's walk) are the ones the
/// end-of-tile emit and the frame load use for each attachment
/// ([`attachment_out_reg`], [`surf_out_dwords`]): every colour format that
/// has a per-target key takes as many registers either way, RGB10_A2's own
/// key (`target_key::SHC_TARGET_KEY_RGB10A2`, two dwords of halves)
/// included.
#[test]
fn a_mixs_target_keys_take_the_emits_registers() {
    use crate::target_key::{gles_surf_target_key, shc_target_key_dwords, SHC_TARGET_KEY_RGB10A2};
    assert_eq!(gles_surf_target_key(GLES_SURF_RGB10_A2), Some(SHC_TARGET_KEY_RGB10A2));
    let mut keyed = 0;
    for fmt in 0..=u8::MAX {
        if let Some(k) = gles_surf_target_key(fmt) {
            keyed += 1;
            assert_eq!(shc_target_key_dwords(k), Some(surf_out_dwords(fmt)), "{}", gles_surf_name(fmt));
        }
    }
    assert!(keyed > 20, "{keyed} keyed formats");
}

/// A frame of a mix (drawn under its mixed key, no clear, so it loads):
/// each attachment is loaded by its own layout's program writing the
/// registers the compiler wrote it at (`shc_mixed_out_layout`'s starts)
/// and the end-of-tile emit stores it from: R32I + RG32I at 0 and 2 (1 is
/// a hole), RGBA16F + R32UI + RGBA8 at 0, 2 and 3.
#[test]
fn a_frame_of_a_mix_loads_each_attachment_at_its_compiled_registers() {
    use crate::target_key::{gles_surf_target_key, shc_mixed_out_layout};
    let mixes: [(&[u8], &[u32]); 2] = [
        (&[GLES_SURF_R32I, GLES_SURF_RG32I], &[0, 2]),
        (&[GLES_SURF_RGBA16F, GLES_SURF_R32UI, GLES_SURF_RGBA8888], &[0, 2, 3]),
    ];
    for (formats, starts) in mixes {
        let name = formats.iter().map(|&f| gles_surf_name(f)).collect::<Vec<_>>().join(" + ");
        let rig = Rig::new();
        let mut d = rig.draw(3);
        d.do_clear = false;
        int_target(&mut d, formats[0]);
        d.num_targets = formats.len() as u8;
        for (i, &f) in formats.iter().enumerate().skip(1) {
            d.targets[i] =
                GlesDrawTarget { gpu: d.target_gpu + 0x10_0000 * i as u64, w: 64, h: 64, format: f, out_shift: 0 };
        }
        let keys: Vec<u32> = formats.iter().map(|&f| gles_surf_target_key(f).unwrap()).collect();
        let (compiled, span) = shc_mixed_out_layout(&keys).expect("a layout");
        assert_eq!(compiled[..formats.len()].iter().map(|&s| u32::from(s)).collect::<Vec<_>>(), starts, "{name}");
        let mut fs = ShcShader::ZERO;
        fs.meta_off = SHC_NO_META;
        fs.temps = 3;
        fs.num_outputs = span;
        fs.blend_key = super::super::target_keys::draw_mixed_key(&d).expect("a mix");
        d.fs = &fs;
        assert_eq!(int_targets_drawn(&d, Some(&fs)), Ok(()), "{name}");
        assert_eq!(draw(&d), 0, "{name}");
        let (b, fl) = (rig.b(), rig.fbload());
        assert_eq!(b.frame_quads, formats.len() as u32, "{name}: one load per attachment");
        for (i, (&f, &reg)) in formats.iter().zip(starts).enumerate() {
            assert_eq!(attachment_out_reg(b, i), Some(reg), "{name}: attachment {i}");
            let l = fl.loads[i];
            assert_eq!(l.tex.base_gpu, d.targets[i].gpu, "{name}: attachment {i}: its own texture");
            assert_eq!((l.row, l.out_reg), (fbload_row(f), reg), "{name}: attachment {i}: its layout's load");
            let moved = load_program(&rig, l.fs_usc_gpu, l.row);
            let (at, n) = pixel_output_bytes(internal_words(internal(FBLOAD_ROWS[l.row]))).expect("its output writes");
            let regs: Vec<u32> = at[..n].iter().map(|&k| (moved[k / 4] >> (k % 4 * 8) & 0xff) - 0x20).collect();
            let want: Vec<u32> = (reg..reg + surf_out_dwords(f)).collect();
            assert_eq!(regs, want, "{name}: attachment {i}: the registers its load writes");
            #[cfg(feature = "shaderc-online")]
            assert_eq!(decoded_pixel_outputs(&moved).iter().map(|&(_, r)| r).collect::<Vec<_>>(), want);
        }
        assert_eq!(pvr_backend_flush(), 0);
        let e = rig.eot_emits().last().expect("an end-of-tile program").clone();
        for (i, &reg) in starts.iter().enumerate() {
            assert_eq!((e[2 * i + 1] >> 14) & 3, reg, "{name}: attachment {i}: the emit's source_pos");
        }
    }
}

/// The end-of-tile emit of a drawn mix (docs/notes/pvr-int-mixed-targets.md
/// sections 3 and 6.2): per attachment, PBE STATE_WORD1 (`& !0x3f`, the low
/// bits are the address) is the word tests/pvr_pbe_mixed_words.rs derives
/// from Mesa -- `source_pos` at `shc_mixed_out_layout`'s start, `mrt_index`
/// the attachment, the attachment's own pack mode, `norm` and source format.
/// A: RGBA8 + R32UI at 0, 1; B: two integer layouts, R32UI + RG32UI (dEQP
/// modf's uint beside uvec2) at 0, 2; C: RGBA16F + R32UI + RGBA8 at 0, 2, 3.
#[test]
fn a_mixs_pbe_words_follow_its_layout() {
    use crate::target_key::{gles_surf_target_key, shc_mixed_out_layout};
    /// (name, formats, register starts, STATE_WORD1 & !0x3f per attachment)
    type Mix = (&'static str, &'static [u8], &'static [u32], &'static [u32]);
    let mixes: [Mix; 3] = [
        ("A", &[GLES_SURF_RGBA8888, GLES_SURF_R32UI], &[0, 1], &[0x0008_2000, 0x0009_5A00]),
        /* R32UI: 1<<19 | 0x34<<7, at 0 */
        ("B", &[GLES_SURF_R32UI, GLES_SURF_RG32UI], &[0, 2], &[0x0008_1A00, 0x0009_9400]),
        (
            "C",
            &[GLES_SURF_RGBA16F, GLES_SURF_R32UI, GLES_SURF_RGBA8888],
            &[0, 2, 3],
            &[0x0000_0500, 0x0009_9A00, 0x000A_E000],
        ),
    ];
    for (name, formats, starts, words) in mixes {
        let rig = Rig::new();
        let mut d = rig.draw(3);
        d.do_clear = false;
        int_target(&mut d, formats[0]);
        d.num_targets = formats.len() as u8;
        for (i, &f) in formats.iter().enumerate().skip(1) {
            d.targets[i] =
                GlesDrawTarget { gpu: d.target_gpu + 0x10_0000 * i as u64, w: 64, h: 64, format: f, out_shift: 0 };
        }
        let keys: Vec<u32> = formats.iter().map(|&f| gles_surf_target_key(f).unwrap()).collect();
        let (compiled, span) = shc_mixed_out_layout(&keys).expect("a layout");
        assert_eq!(compiled[..formats.len()].iter().map(|&s| u32::from(s)).collect::<Vec<_>>(), starts, "{name}");
        let mut fs = ShcShader::ZERO;
        fs.meta_off = SHC_NO_META;
        fs.temps = 3;
        fs.num_outputs = span;
        fs.blend_key = super::super::target_keys::draw_mixed_key(&d).expect("a mix");
        d.fs = &fs;
        assert_eq!(draw(&d), 0, "mix {name}");
        assert!(!rig.logs().iter().any(|l| l.contains("draw refused")), "mix {name}: {:?}", rig.logs());
        assert_eq!(rig.b().num_targets, formats.len() as u8, "mix {name}");
        assert_eq!(pvr_backend_flush(), 0);
        let e = rig.eot_emits().last().expect("an end-of-tile program").clone();
        for (i, (&reg, &word)) in starts.iter().zip(words).enumerate() {
            let w1 = e[2 * i + 1];
            assert_eq!((w1 >> 14) & 3, reg, "mix {name}: attachment {i}: source_pos");
            assert_eq!((w1 >> 16) & 7, i as u32, "mix {name}: attachment {i}: mrt_index");
            assert_eq!(w1 & !0x3f, word, "mix {name}: attachment {i}: STATE_WORD1 {w1:#010x}");
        }
    }
}

/// A 64x64 draw of `count` vertices into the attachments `formats` (each
/// past the first 1 MiB after the one before) under the program of their
/// mixed key, `fs` (as the GL core links it: `shc_mixed_out_layout`'s span
/// of outputs); a glClear of every channel fused in, as [`Rig::draw`] gives.
fn mix_draw(rig: &Rig, formats: &[u8], fs: &mut ShcShader, count: u32) -> GlesDraw {
    use crate::target_key::{gles_surf_target_key, shc_mixed_out_layout};
    let mut d = rig.draw(count);
    int_target(&mut d, formats[0]);
    d.num_targets = formats.len() as u8;
    for (i, &f) in formats.iter().enumerate().skip(1) {
        d.targets[i] =
            GlesDrawTarget { gpu: d.target_gpu + 0x10_0000 * i as u64, w: 64, h: 64, format: f, out_shift: 0 };
    }
    let keys: Vec<u32> = formats.iter().map(|&f| gles_surf_target_key(f).unwrap()).collect();
    *fs = ShcShader::ZERO;
    fs.meta_off = SHC_NO_META;
    fs.temps = 3;
    fs.num_outputs = shc_mixed_out_layout(&keys).expect("a layout").1;
    fs.blend_key = super::super::target_keys::draw_mixed_key(&d).expect("a mix");
    d.fs = fs;
    d
}

/// The USC offsets of the fragment programs the frame's objects ran, in
/// order, from the kick programs built since the last
/// [`forget_frame_programs`] (each object of a frame builds its own: the
/// programs differ).
fn frame_programs() -> Vec<u64> {
    with_platform(|p| p.kick_usc_rates.iter().map(|r| r.0).collect())
}

fn forget_frame_programs() {
    with_platform(|p| p.kick_usc_rates.clear());
    with_gen(|g| {
        g.dma_kicks.clear();
        g.dma_words.clear();
    });
}

/// The uniform blocks of the clear quads recorded since the last
/// [`forget_frame_programs`], in order: the common-store DMA programs of one
/// kick at shared register 0 (a frame load's carries its texture descriptor
/// and its `u_flip` too).
fn clear_uniforms() -> Vec<Vec<u32>> {
    with_gen(|g| {
        g.dma_kicks
            .iter()
            .zip(&g.dma_words)
            .filter(|(k, _)| k.len() == 1 && k[0].2 == 0)
            .map(|(_, w)| w[0].clone())
            .collect()
    })
}

/// A glClear then a draw into a mix (the dEQP fragment_out / fbo.color
/// order: clear, then draw), each attachment cleared in its own class at the
/// registers the end-of-tile emit stores it from:
///
/// - RGBA8 + R32UI, the clear fused into the draw: the background object
///   carries both (`mrt_clear_dwords` 2), RGBA8's packed bytes at register 0
///   and the clear's red bits, raw, at register 1; no load, no quad.
/// - RGBA16F + R32UI + RGBA8, fused: past what the background object
///   carries (a float-class attachment), so the frame loads every
///   attachment and a quad per attachment clears it -- RGBA16F's halves
///   through the two-dword program at 0, R32UI's bits through the one-dword
///   program moved to register 2, RGBA8's bytes moved to register 3 -- then
///   the draw.
/// - RGBA8 + R32UI under a scissor (a clear quad, alone, before the draw):
///   both attachments, attachment 1 by a quad of its own at register 1
///   within the box; the quad wrote attachment 0 alone before.
/// - RGBA8 + R32UI under a mask of red and green: RGBA8 through its masked
///   program, R32UI's one channel whole.
///
/// None logs a refusal or an attachment left uncleared.
#[test]
fn a_mix_cleared_then_drawn_clears_each_attachment_in_its_class() {
    let c = [1.0f32, 0.5, 0.25, 1.0];
    let (rgba8, bits) = (pack_rgba8(&c), 1.0f32.to_bits());
    assert_eq!((rgba8, bits), (0xff40_80ff, 0x3f80_0000));
    let quiet = |rig: &Rig, what: &str| {
        let logs = rig.logs();
        assert!(
            !logs.iter().any(|l| l.contains("refused") || l.contains("not cleared") || l.contains("not restored")),
            "{what}: {logs:?}"
        );
    };

    /* RGBA8 + R32UI, fused: the background object */
    {
        let rig = Rig::new();
        let mut fs = ShcShader::ZERO;
        let mut d = mix_draw(&rig, &[GLES_SURF_RGBA8888, GLES_SURF_R32UI], &mut fs, 3);
        d.clear_rgba = c;
        assert_eq!(int_targets_drawn(&d, Some(&fs)), Ok(()));
        forget_frame_programs();
        assert_eq!(draw(&d), 0);
        let b = rig.b();
        assert!(b.frame_cleared && !b.frame_loads_color, "the background clear, no load");
        assert_eq!((b.frame_quads, b.ndraws), (0, 1), "the draw alone");
        assert_eq!(mrt_clear_dwords(b), 2);
        let regs = [rgba8, bits, 0, 0];
        assert_eq!(mrt_clear_registers(b), regs, "RGBA8's bytes at 0, R32UI's bits at 1");
        assert_eq!(frame_programs(), [heap_off_of(d.fs_usc_gpu) as u64], "the draw's program alone");
        let (k, col, _) = background_clear(&rig);
        assert_eq!((col, k.frag.usc_clear_register), (regs, regs));
        assert_eq!(k.frag.num_rt, 2);
        let e = rig.eot_emits().last().expect("an end-of-tile program").clone();
        assert_eq!(((e[1] >> 14) & 3, (e[3] >> 14) & 3), (0, 1), "the emit reads them there");
        quiet(&rig, "RGBA8 + R32UI");
    }

    /* RGBA16F + R32UI + RGBA8, fused: a load and a quad per attachment */
    {
        let formats = [GLES_SURF_RGBA16F, GLES_SURF_R32UI, GLES_SURF_RGBA8888];
        let rig = Rig::new();
        let mut fs = ShcShader::ZERO;
        let mut d = mix_draw(&rig, &formats, &mut fs, 3);
        d.clear_rgba = c;
        assert_eq!(int_targets_drawn(&d, Some(&fs)), Ok(()));
        assert!(clear_by_target_quads(rig.b(), &d), "past the background object");
        forget_frame_programs();
        assert_eq!(draw(&d), 0);
        let (b, fl) = (rig.b(), rig.fbload());
        assert!(b.frame_loads_color && !b.frame_cleared, "the frame loads; the quads clear");
        assert_eq!((b.frame_quads, b.ndraws), (3, 7), "three loads, three clear quads, the draw");
        for (i, (&f, reg)) in formats.iter().zip([0u32, 2, 3]).enumerate() {
            assert_eq!(attachment_out_reg(b, i), Some(reg));
            assert_eq!((fl.loads[i].tex.base_gpu, fl.loads[i].out_reg), (d.targets[i].gpu, reg), "load {i}");
            assert_eq!(fl.loads[i].row, fbload_row(f), "load {i}: its class's program");
        }
        let off = |g: u64| heap_off_of(g) as u64;
        let loads: Vec<u64> = (0..3).map(|i| off(fl.loads[i].fs_usc_gpu)).collect();
        let clears = [off(b.clear_fs2.gpu), off(b.clear_fs_at[0][1].gpu), off(b.clear_fs_at[0][2].gpu)];
        let want: Vec<u64> = loads.iter().chain(&clears).copied().chain([off(d.fs_usc_gpu)]).collect();
        assert_eq!(frame_programs(), want, "loads, the clear quads at 0, 2 and 3, then the draw");
        let halves = clear_uniform(GLES_SURF_RGBA16F, &c);
        assert_eq!(halves[..2], [0x3800_3c00, 0x3c00_3400], "RGBA16F: (1, .5) and (.25, 1) as halves");
        assert_eq!(clear_uniforms(), [halves[..2].to_vec(), vec![bits], vec![rgba8]], "each in its own class");
        /* the moved one-dword clear writes the register it was moved to,
         * and differs from the program in that byte alone */
        let (at, cnt) = clear_output_bytes(&PVR_INTERNAL_CLEAR_ATTACH1).expect("its output write");
        assert_eq!(cnt, 1);
        for (k, reg) in [(1usize, 2u32), (2, 3)] {
            let gpu = b.clear_fs_at[0][k].gpu;
            let n = PVR_INTERNAL_CLEAR_ATTACH1.len();
            let words: Vec<u32> = (0..n as u64).map(|j| rig.gpu_u32(gpu + 4 * j)).collect();
            let byte = |w: &[u32], i: usize| w[i / 4] >> (i % 4 * 8) & 0xff;
            let diff: Vec<usize> =
                (0..n * 4).filter(|&i| byte(&words, i) != byte(&PVR_INTERNAL_CLEAR_ATTACH1, i)).collect();
            assert_eq!(diff, [at[0]], "only the output write's destination differs");
            assert_eq!(byte(&words, at[0]), 0x20 | reg, "pixel output {reg}");
        }
        assert_eq!(pvr_backend_flush(), 0);
        let e = rig.eot_emits().last().expect("an end-of-tile program").clone();
        for (i, reg) in [0u32, 2, 3].into_iter().enumerate() {
            assert_eq!((e[2 * i + 1] >> 14) & 3, reg, "attachment {i}: the emit's source_pos");
        }
        quiet(&rig, "RGBA16F + R32UI + RGBA8");
    }

    /* RGBA8 + R32UI, a scissored clear (a quad of its own), then the draw */
    {
        let rig = Rig::new();
        let mut fs = ShcShader::ZERO;
        let d = mix_draw(&rig, &[GLES_SURF_RGBA8888, GLES_SURF_R32UI], &mut fs, 3);
        let clear = GlesDraw {
            index_count: 0,
            clear_quad: true,
            clear_rgba: c,
            scissor: true,
            scissor_rect: [8, 8, 16, 16],
            ..d
        };
        forget_frame_programs();
        assert_eq!(draw(&clear), 0);
        let (b, fl) = (rig.b(), rig.fbload());
        assert_eq!(frame_int_beside_another(b), 0b11);
        assert!(b.frame_loads_color, "the frame loads both");
        assert_eq!((b.frame_quads, b.ndraws), (2, 4), "two loads, two clear quads");
        let ld = &fl.load_draw;
        assert!(ld.scissor && ld.scissor_rect == [8, 8, 16, 16], "attachment 1's quad keeps the box");
        assert_eq!(draw(&GlesDraw { do_clear: false, ..d }), 0);
        let off = |g: u64| heap_off_of(g) as u64;
        let want =
            [fl.loads[0].fs_usc_gpu, fl.loads[1].fs_usc_gpu, b.clear_fs.gpu, b.clear_fs_at[0][0].gpu, d.fs_usc_gpu]
                .map(off);
        assert_eq!(frame_programs(), want, "loads, RGBA8's quad, R32UI's at register 1, the draw");
        assert_eq!(clear_uniforms(), [vec![rgba8], vec![bits]]);
        quiet(&rig, "scissored RGBA8 + R32UI");
    }

    /* RGBA8 + R32UI under a red-and-green mask, fused */
    {
        let rig = Rig::new();
        let mut fs = ShcShader::ZERO;
        let mut d = mix_draw(&rig, &[GLES_SURF_RGBA8888, GLES_SURF_R32UI], &mut fs, 3);
        d.clear_rgba = c;
        d.clear_color_mask = 0b0011;
        assert!(!mix_clear_refused(&d, PVR_BACKEND_MAX_RT));
        assert_eq!(int_targets_drawn(&d, Some(&fs)), Ok(()));
        forget_frame_programs();
        assert_eq!(draw(&d), 0);
        let (b, fl) = (rig.b(), rig.fbload());
        assert_eq!((b.frame_quads, b.ndraws), (2, 5), "two loads, two clear quads, the draw");
        let masked = clear_masked_index(0, 0b0011).expect("RGBA8's masked program");
        let off = |g: u64| heap_off_of(g) as u64;
        let want = [
            fl.loads[0].fs_usc_gpu,
            fl.loads[1].fs_usc_gpu,
            b.clear_mask_fs[masked].gpu,
            b.clear_fs_at[0][0].gpu,
            d.fs_usc_gpu,
        ]
        .map(off);
        assert_eq!(frame_programs(), want, "loads, RGBA8's masked quad, R32UI's whole, the draw");
        assert_eq!(clear_uniforms().last().cloned(), Some(vec![bits]), "R32UI's bits");
        quiet(&rig, "masked RGBA8 + R32UI");
    }
}

/// What a clear of a mix cannot do stays refused by name
/// ([`REFUSE_MIX_CLEAR_MASK`]), the clear alone, as a quad or fused into a
/// draw, before anything of it is recorded: a colour mask that keeps some
/// channels of an attachment past the first (RGBA8 beside an integer
/// attachment 0, RGBA8UI beside RGBA8), or of an integer attachment 0.
/// The same mask over attachments of one integer layout keeps its own line.
#[test]
fn a_mix_clear_that_keeps_some_channels_of_an_attachment_is_refused_by_name() {
    for formats in [
        [GLES_SURF_R32UI, GLES_SURF_RGBA8888],
        [GLES_SURF_RGBA8888, GLES_SURF_RGBA8UI],
        [GLES_SURF_RGBA8UI, GLES_SURF_RGBA8888],
    ] {
        let name = format!("{} + {}", gles_surf_name(formats[0]), gles_surf_name(formats[1]));
        let rig = Rig::new();
        let mut fs = ShcShader::ZERO;
        let mut d = mix_draw(&rig, &formats, &mut fs, 3);
        d.clear_color_mask = 0b0011;
        assert!(mix_clear_refused(&d, PVR_BACKEND_MAX_RT), "{name}");
        assert_eq!(int_targets_drawn(&d, Some(&fs)), Err(REFUSE_MIX_CLEAR_MASK), "{name}");
        for (what, x) in [
            ("fused", d),
            ("alone", GlesDraw { index_count: 0, ..d }),
            ("a quad", GlesDraw { index_count: 0, clear_quad: true, scissor: true, scissor_rect: [0, 0, 8, 8], ..d }),
        ] {
            assert_eq!(draw(&x), -util::ENOTSUP, "{name}: {what}");
            assert!(!rig.b().frame_open, "{name}: {what}: nothing recorded");
        }
        assert!(rig.logs().iter().any(|l| l == REFUSE_MIX_CLEAR_MASK), "{name}: {:?}", rig.logs());
        /* the full mask is drawn */
        assert_eq!(draw(&GlesDraw { clear_color_mask: 0xf, ..d }), 0, "{name}: the full mask");
    }
    let rig = Rig::new();
    let mut pair = rig.draw(0);
    two_targets(&mut pair, [GLES_SURF_RGBA8UI, GLES_SURF_RGBA8UI]);
    pair.clear_color_mask = 0b0011;
    assert!(!mix_clear_refused(&pair, PVR_BACKEND_MAX_RT), "one integer layout is not a mix");
}

/// A mix drawn into a frame that loads its colour (a frame after the one
/// that cleared it, as dEQP's next draw into the same framebuffer): every
/// attachment is loaded back in its own class at the registers the emit
/// stores it from -- RGBA8 through the RGBA8 load at 0, R32UI read raw
/// (`PVR_TEXFMT_RAW32`, the bits as they are) through the integer load moved
/// to register 1; RGBA16F + R32UI + RGBA8 at 0, 2 and 3 -- each from its own
/// attachment's memory. A glClear after that frame's draw opens the next
/// frame rather than joining one that began by loading.
#[test]
fn a_mix_drawn_into_a_frame_that_loads_reloads_every_attachment_in_its_class() {
    type Mix = (&'static [u8], &'static [u32]);
    let mixes: [Mix; 2] = [
        (&[GLES_SURF_RGBA8888, GLES_SURF_R32UI], &[0, 1]),
        (&[GLES_SURF_RGBA16F, GLES_SURF_R32UI, GLES_SURF_RGBA8888], &[0, 2, 3]),
    ];
    for (formats, regs) in mixes {
        let name = formats.iter().map(|&f| gles_surf_name(f)).collect::<Vec<_>>().join(" + ");
        let rig = Rig::new();
        let mut fs = ShcShader::ZERO;
        let d = mix_draw(&rig, formats, &mut fs, 3);
        assert_eq!(draw(&d), 0, "{name}: the clearing frame");
        assert_eq!(pvr_backend_flush(), 0);
        let kicks = rig.kicks().len();
        forget_frame_programs();
        let next = GlesDraw { do_clear: false, ..d };
        assert_eq!(draw(&next), 0, "{name}: the loading frame");
        let (b, fl) = (rig.b(), rig.fbload());
        assert!(b.frame_loads_color && !b.frame_cleared, "{name}");
        assert_eq!(b.frame_quads, formats.len() as u32, "{name}: one load per attachment");
        for (i, (&f, &reg)) in formats.iter().zip(regs).enumerate() {
            let l = fl.loads[i];
            let texfmt = if gles_surf_is_integer(f) { int_load_texfmt(f) } else { gles_surf_texfmt(f) };
            assert_eq!(l.tex.base_gpu, d.targets[i].gpu, "{name}: attachment {i}: its own memory");
            assert_eq!(l.tex.format, texfmt, "{name}: attachment {i}: its class's texel");
            assert_eq!((l.row, l.out_reg), (fbload_row(f), reg), "{name}: attachment {i}");
            let moved = load_program(&rig, l.fs_usc_gpu, l.row);
            let (at, n) = pixel_output_bytes(internal_words(internal(FBLOAD_ROWS[l.row]))).expect("its output writes");
            let wrote: Vec<u32> = at[..n].iter().map(|&k| (moved[k / 4] >> (k % 4 * 8) & 0xff) - 0x20).collect();
            assert_eq!(wrote, (reg..reg + surf_out_dwords(f)).collect::<Vec<_>>(), "{name}: attachment {i}");
        }
        assert_eq!(fl.loads[1].tex.format, PVR_TEXFMT_RAW32, "{name}: R32UI read raw");
        let off = |g: u64| heap_off_of(g) as u64;
        let mut want: Vec<u64> = (0..formats.len()).map(|i| off(fl.loads[i].fs_usc_gpu)).collect();
        want.push(off(d.fs_usc_gpu));
        assert_eq!(frame_programs(), want, "{name}: the loads, then the draw");
        assert_eq!(clear_uniforms(), Vec::<Vec<u32>>::new(), "{name}: no clear quad");
        /* a glClear now: the background clear opens the next frame (the
         * load would paint over it); the per-attachment quads join this one,
         * drawn over its loads */
        let ndraws = rig.b().ndraws;
        assert_eq!(draw(&d), 0, "{name}: clear and draw again");
        if formats.len() == 2 {
            assert_eq!(rig.kicks().len(), kicks + 1, "{name}: the loading frame went out");
            assert!(rig.b().frame_cleared && !rig.b().frame_loads_color, "{name}");
        } else {
            assert_eq!(rig.kicks().len(), kicks, "{name}: the same frame");
            assert_eq!(rig.b().ndraws, ndraws + 4, "{name}: three clear quads and the draw");
        }
        let logs = rig.logs();
        assert!(!logs.iter().any(|l| l.contains("refused") || l.contains("not restored")), "{name}: {logs:?}");
    }
}

/// The STATE_WORD1 (`& !0x3f`) the end-of-tile emit gives an attachment:
/// the source format bit (19), `mrt_index` (16), `source_pos` (14), `norm`
/// (13) and the pack mode (7), pbestate.xml's fields.
fn pbe_word1(source_8: bool, mrt: u32, pos: u32, norm: bool, packmode: u32) -> u32 {
    u32::from(source_8) << 19 | mrt << 16 | pos << 14 | u32::from(norm) << 13 | packmode << 7
}

/// A mixed integer + unorm framebuffer, drawn and continued (RC1, plan #325
/// item mrt-backend): the words of each attachment pinned at both ends of
/// the frame.
///
/// - RGBA8 + RGBA16I: RGBA8 at register 0, RGBA16I (two dwords) on the even
///   pair 2, 3 (register 1 a hole); R32I + RGBA8: the integer attachment
///   first, at 0, RGBA8 at 1.
/// - The end-of-tile emit: each attachment's own pack mode and `norm`
///   (U8U8U8U8 normalised; S16S16S16S16 and S32 raw), `source_pos` at its
///   register, `mrt_index` its slot.
/// - The frame that continues it (no clear): each attachment loaded from its
///   own memory by its own class's program (the integer one read raw, the
///   two-dword row for RGBA16I), writing the registers the emit stores it
///   from, then the draw.
#[test]
fn a_mixed_integer_and_unorm_framebuffer_pins_its_emit_and_load_words() {
    use csb::{
        ROGUE_PBESTATE_PACKMODE_S16S16S16S16 as S16X4, ROGUE_PBESTATE_PACKMODE_S32 as S32,
        ROGUE_PBESTATE_PACKMODE_U8U8U8U8 as U8X4,
    };
    /// (formats, register starts, STATE_WORD1 & !0x3f per attachment)
    type Mix = (&'static [u8], &'static [u32], [u32; 2]);
    let mixes: [Mix; 2] = [
        (
            &[GLES_SURF_RGBA8888, GLES_SURF_RGBA16I],
            &[0, 2],
            [pbe_word1(true, 0, 0, true, U8X4), pbe_word1(true, 1, 2, false, S16X4)],
        ),
        (
            &[GLES_SURF_R32I, GLES_SURF_RGBA8888],
            &[0, 1],
            [pbe_word1(true, 0, 0, false, S32), pbe_word1(true, 1, 1, true, U8X4)],
        ),
    ];
    /* the literal words, so a change of the helper cannot move both sides */
    assert_eq!(mixes[0].2, [0x0008_2000, 0x0009_8480]);
    assert_eq!(mixes[1].2, [0x0008_1A80, 0x0009_6000]);
    for (formats, regs, words) in mixes {
        let name = formats.iter().map(|&f| gles_surf_name(f)).collect::<Vec<_>>().join(" + ");
        let rig = Rig::new();
        let mut fs = ShcShader::ZERO;
        let d = GlesDraw { do_clear: false, ..mix_draw(&rig, formats, &mut fs, 3) };
        assert_eq!(int_targets_drawn(&d, Some(&fs)), Ok(()), "{name}");
        assert_eq!(draw(&d), 0, "{name}: the first frame");
        assert_eq!(pvr_backend_flush(), 0);
        let e = rig.eot_emits().last().expect("an end-of-tile program").clone();
        assert_eq!(rig.kicks().last().expect("a kick").0.frag.num_rt, 2, "{name}");
        for (i, (&reg, &word)) in regs.iter().zip(&words).enumerate() {
            assert_eq!(e[2 * i + 1] & !0x3f, word, "{name}: attachment {i}: STATE_WORD1 {:#010x}", e[2 * i + 1]);
            assert_eq!(attachment_out_reg(rig.b(), i), Some(reg), "{name}: attachment {i}");
        }
        /* the frame that continues it */
        forget_frame_programs();
        assert_eq!(draw(&d), 0, "{name}: the continued frame");
        let (b, fl) = (rig.b(), rig.fbload());
        assert!(b.frame_loads_color && !b.frame_cleared, "{name}");
        assert_eq!(b.frame_quads, 2, "{name}: one load per attachment");
        for (i, (&f, &reg)) in formats.iter().zip(regs).enumerate() {
            let l = fl.loads[i];
            let texfmt = if gles_surf_is_integer(f) { int_load_texfmt(f) } else { gles_surf_texfmt(f) };
            assert_eq!(l.tex.base_gpu, d.targets[i].gpu, "{name}: attachment {i}: its own memory");
            assert_eq!(l.tex.format, texfmt, "{name}: attachment {i}: its class's texel");
            assert_eq!((l.row, l.out_reg), (fbload_row(f), reg), "{name}: attachment {i}");
            let moved = load_program(&rig, l.fs_usc_gpu, l.row);
            let (at, n) = pixel_output_bytes(internal_words(internal(FBLOAD_ROWS[l.row]))).expect("its output writes");
            let wrote: Vec<u32> = at[..n].iter().map(|&k| (moved[k / 4] >> (k % 4 * 8) & 0xff) - 0x20).collect();
            assert_eq!(wrote, (reg..reg + surf_out_dwords(f)).collect::<Vec<_>>(), "{name}: attachment {i}");
        }
        let int_slot = formats.iter().position(|&f| gles_surf_is_integer(f)).unwrap();
        assert_ne!(fl.loads[int_slot].tex.format, gles_surf_texfmt(formats[int_slot]), "{name}: read raw");
        let off = |g: u64| heap_off_of(g) as u64;
        assert_eq!(
            frame_programs(),
            [off(fl.loads[0].fs_usc_gpu), off(fl.loads[1].fs_usc_gpu), off(d.fs_usc_gpu)],
            "{name}: the loads, then the draw"
        );
        assert_eq!(pvr_backend_flush(), 0);
        let e2 = rig.eot_emits().last().expect("an end-of-tile program").clone();
        assert_eq!(
            e2[..4].iter().map(|w| w & !0x3f).collect::<Vec<_>>(),
            e[..4].iter().map(|w| w & !0x3f).collect::<Vec<_>>()
        );
        let logs = rig.logs();
        assert!(!logs.iter().any(|l| l.contains("refused") || l.contains("not restored")), "{name}: {logs:?}");
    }
}

/// A frame of a mix split mid-way (the draw table full: the next draw opens
/// a new kick, `draw_part`) continues in the next kick, which reloads every
/// attachment -- not attachment 0 alone -- each in its class at its
/// registers, before the draw that did not fit.
#[test]
fn a_mix_frame_split_mid_way_reloads_every_attachment() {
    let formats = [GLES_SURF_RGBA8888, GLES_SURF_R32UI];
    let rig = Rig::new();
    let mut fs = ShcShader::ZERO;
    let d = GlesDraw { do_clear: false, ..mix_draw(&rig, &formats, &mut fs, 3) };
    let mut drawn = 0;
    while rig.kicks().is_empty() {
        assert_eq!(draw(&d), 0, "draw {drawn}");
        drawn += 1;
        assert!(drawn <= MAX_DRAWS_PER_FRAME + 1, "no split after {drawn} draws");
    }
    assert_eq!(rig.kicks().len(), 1, "the split's kick");
    assert_eq!(rig.kicks()[0].0.frag.num_rt, 2);
    let (b, fl) = (rig.b(), rig.fbload());
    assert!(b.frame_loads_color && !b.frame_cleared, "the continued frame loads");
    assert_eq!(b.ndraws, 3, "two loads, then the draw that did not fit");
    assert_eq!(b.frame_quads, 2, "one load per attachment");
    for (i, (&f, reg)) in formats.iter().zip([0, 1]).enumerate() {
        let l = fl.loads[i];
        assert_eq!(l.tex.base_gpu, d.targets[i].gpu, "attachment {i}: its own memory");
        assert_eq!((l.row, l.out_reg), (fbload_row(f), reg), "attachment {i}");
    }
    assert_eq!(fl.loads[1].tex.format, PVR_TEXFMT_RAW32, "R32UI read raw");
    assert_eq!(pvr_backend_flush(), 0);
    let k = rig.kicks();
    assert_eq!(k.len(), 2);
    assert_eq!(k[1].0.frag.num_rt, 2, "the continued kick stores both attachments");
    let logs = rig.logs();
    assert!(!logs.iter().any(|l| l.contains("refused") || l.contains("not restored")), "{logs:?}");
}

/// `surf_out_dwords`, the registers the emit reads an attachment from, holds
/// the per-format counts tests/target_key_dwords_pin.rs pins for the
/// compiler's side (`shc_target_key_dwords`), row for row.
#[test]
fn surf_out_dwords_holds_the_pinned_target_key_counts() {
    const PINNED: &[(u8, u32)] = &[
        (GLES_SURF_RGBA8888, 1),
        (GLES_SURF_XRGB8888, 1),
        (GLES_SURF_RGB565, 1),
        (GLES_SURF_RGBA16F, 2),
        (GLES_SURF_R16F, 1),
        (GLES_SURF_R32F, 1),
        (GLES_SURF_R8I, 1),
        (GLES_SURF_R8UI, 1),
        (GLES_SURF_R16I, 1),
        (GLES_SURF_R16UI, 1),
        (GLES_SURF_R32I, 1),
        (GLES_SURF_R32UI, 1),
        (GLES_SURF_RG8I, 1),
        (GLES_SURF_RG8UI, 1),
        (GLES_SURF_RG16I, 1),
        (GLES_SURF_RG16UI, 1),
        (GLES_SURF_RG32I, 2),
        (GLES_SURF_RG32UI, 2),
        (GLES_SURF_RGBA8I, 1),
        (GLES_SURF_RGBA8UI, 1),
        (GLES_SURF_RGBA16I, 2),
        (GLES_SURF_RGBA16UI, 2),
        (GLES_SURF_RGBA32I, 4),
        (GLES_SURF_RGBA32UI, 4),
        (GLES_SURF_RGB10_A2UI, 1),
        /* its halves, as Mesa's R10G10B10A2_UNORM (pco_nir_pvfio.c:103-104) */
        (GLES_SURF_RGB10_A2, 2),
    ];
    for &(fmt, dwords) in PINNED {
        assert_eq!(surf_out_dwords(fmt), dwords, "{}", gles_surf_name(fmt));
    }
    let keyed = (0..=u8::MAX).filter(|&f| crate::target_key::gles_surf_target_key(f).is_some()).count();
    assert_eq!(keyed, PINNED.len(), "every keyed format has a pinned row");
}

/* ---- sRGB render targets (docs/es3/srgb.md 4) ------------------------------ */

/// A 64x64 sRGB target for [`Rig::draw`]'s draw: one attachment.
fn srgb_target(d: &mut GlesDraw) {
    d.target_format = GLES_SURF_SRGB8_A8;
    d.num_targets = 1;
    d.targets[0] = GlesDrawTarget { gpu: d.target_gpu, w: 64, h: 64, format: GLES_SURF_SRGB8_A8, out_shift: 0 };
}

/// A frame into an sRGB target: cleared by a quad through the two-dword
/// clear program with the linear colour as clamped halves; the background
/// object takes the two-dword program; the end-of-tile emit is U8U8U8U8,
/// normalised, F16 per channel, and the PBE register word carries `gamma`
/// (bit 4), so the PBE encodes the linear accumulation on store.
#[test]
fn an_srgb_frame_clears_linear_halves_and_the_pbe_encodes_them() {
    let rig = Rig::new();
    let mut d = rig.draw(0);
    srgb_target(&mut d);
    d.clear_rgba = [0.2, 1.5, -0.5, 1.0];
    assert_eq!(draw(&d), 0);
    let (b, fl) = (rig.b(), rig.fbload());
    let ld = &fl.load_draw;
    assert_eq!((ld.fs_usc_gpu, ld.fs_uniform_dwords), (b.clear_fs2.gpu, 2), "the two-dword clear");
    let h = |v: f32| super::f32_to_f16_bits(v);
    assert_eq!(fl.clear_pack, [h(0.2) | h(1.0) << 16, h(0.0) | h(1.0) << 16, 0, 0], "clamped linear halves");
    let bg2 = b.bg_kick2_off;
    assert_eq!(pvr_backend_flush(), 0);
    let emits = rig.eot_emits();
    let w1 = emits.last().expect("an end-of-tile program")[1] as u64;
    assert_eq!((w1 >> 7) & 0x3f, u64::from(csb::ROGUE_PBESTATE_PACKMODE_U8U8U8U8), "packmode");
    assert_eq!((w1 >> 13) & 1, 1, "normalised");
    assert_eq!((w1 >> 19) & 1, u64::from(csb::ROGUE_PBESTATE_SOURCE_FORMAT_F16_PER_CHANNEL), "F16 source");
    let (k, _) = rig.kicks().last().cloned().expect("a kick");
    assert_eq!((k.frag.pbe_word[0][0] >> 4) & 1, 1, "REG_WORD0 gamma");
    assert_eq!((k.frag.pds_bgnd[0] & 0xffff_ffff) as u32, bg2, "the two-dword background program");
}

/// A frame into an RGB10_A2 target: the sRGB target's frame without the
/// gamma -- cleared by a quad through the two-dword clear program with the
/// colour as clamped halves, the two-dword background program, and the
/// end-of-tile emit A2R10B10G10 (Mesa's FORMAT(R10G10B10A2_UNORM,
/// A2R10B10G10, F16), pvr_arch_formats.c:223), normalised, F16 per channel,
/// with no `gamma` in REG_WORD0.
#[test]
fn an_rgb10a2_frame_clears_halves_and_the_pbe_packs_a2r10b10g10() {
    let rig = Rig::new();
    let mut d = rig.draw(0);
    d.target_format = GLES_SURF_RGB10_A2;
    d.num_targets = 1;
    d.targets[0] = GlesDrawTarget { gpu: d.target_gpu, w: 64, h: 64, format: GLES_SURF_RGB10_A2, out_shift: 0 };
    d.clear_rgba = [0.2, 1.5, -0.5, 1.0];
    assert_eq!(draw(&d), 0);
    let (b, fl) = (rig.b(), rig.fbload());
    let ld = &fl.load_draw;
    assert_eq!((ld.fs_usc_gpu, ld.fs_uniform_dwords), (b.clear_fs2.gpu, 2), "the two-dword clear");
    let h = |v: f32| super::f32_to_f16_bits(v);
    assert_eq!(fl.clear_pack, [h(0.2) | h(1.0) << 16, h(0.0) | h(1.0) << 16, 0, 0], "clamped halves");
    let bg2 = b.bg_kick2_off;
    assert_eq!(pvr_backend_flush(), 0);
    let emits = rig.eot_emits();
    let w1 = emits.last().expect("an end-of-tile program")[1] as u64;
    assert_eq!((w1 >> 7) & 0x3f, u64::from(csb::ROGUE_PBESTATE_PACKMODE_A2R10B10G10), "packmode");
    assert_eq!((w1 >> 13) & 1, 1, "normalised");
    assert_eq!((w1 >> 19) & 1, u64::from(csb::ROGUE_PBESTATE_SOURCE_FORMAT_F16_PER_CHANNEL), "F16 source");
    let (k, _) = rig.kicks().last().cloned().expect("a kick");
    assert_eq!((k.frag.pbe_word[0][0] >> 4) & 1, 0, "no gamma");
    assert_eq!((k.frag.pds_bgnd[0] & 0xffff_ffff) as u32, bg2, "the two-dword background program");
}

/// A frame into an RGB10_A2 target that does not clear it loads the pixels
/// through the RGBA16F load program from a texture of the RGB10A2 class
/// (the TPU's A2R10B10G10 decode). Beside another attachment it is drawn
/// only by the program of the draw's mixed key (`int_targets_drawn`; the
/// rig's program is not one, so the draw is refused as not a mix). Beside
/// an sRGB attachment it is the same mix: the sRGB slot is keyed as RGBA8
/// (`target_key::gles_surf_mixed_target_key`), so the list has a mixed key
/// and the rig's program is refused the same way, not as
/// [`REFUSE_RGB10A2_MRT`].
#[test]
fn an_rgb10a2_frame_loads_it_and_is_drawn_alone() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.do_clear = false;
    d.target_format = GLES_SURF_RGB10_A2;
    d.num_targets = 1;
    d.targets[0] = GlesDrawTarget { gpu: d.target_gpu, w: 64, h: 64, format: GLES_SURF_RGB10_A2, out_shift: 0 };
    assert_eq!(draw(&d), 0);
    let (b, fl) = (rig.b(), rig.fbload());
    assert_eq!(b.frame_quads, 1, "the frame starts with the load quad");
    let ld = &fl.load_draw;
    assert_eq!(ld.fs_usc_gpu, b.fbload_fs_rt[0].gpu, "RGBA16F's load");
    assert_eq!(ld.textures[0].format, GLES_TEXFMT_RGB10A2);
    assert_eq!(pvr_backend_flush(), 0);
    let mut m = d;
    m.num_targets = 2;
    m.targets[1] =
        GlesDrawTarget { gpu: d.target_gpu + 0x10_0000, w: 64, h: 64, format: GLES_SURF_RGBA8888, out_shift: 0 };
    assert_eq!(draw(&m), -util::ENOTSUP);
    assert!(rig.logs().iter().any(|l| l == crate::pvr::target_keys::REFUSE_NOT_A_MIX), "{:?}", rig.logs());
    assert!(!rig.logs().iter().any(|l| l == REFUSE_RGB10A2_MRT), "{:?}", rig.logs());
    m.targets[1].format = GLES_SURF_SRGB8_A8;
    assert!(crate::pvr::target_keys::draw_mixed_key(&m).is_ok(), "sRGB is keyed as RGBA8 in a mix");
    assert_eq!(draw(&m), -util::ENOTSUP);
    assert!(!rig.logs().iter().any(|l| l == REFUSE_RGB10A2_MRT), "{:?}", rig.logs());
}

/// A frame into an sRGB target that does not clear it loads the pixels
/// through the RGBA16F load program from a texture of the sRGB class, whose
/// descriptor has the TPU's gamma: the accumulation gets linear colour back.
#[test]
fn a_frame_into_an_srgb_target_loads_it_decoded() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    d.do_clear = false;
    srgb_target(&mut d);
    assert_eq!(draw(&d), 0);
    let (b, fl) = (rig.b(), rig.fbload());
    assert_eq!(b.frame_quads, 1, "the frame starts with the load quad");
    let ld = &fl.load_draw;
    assert_eq!(ld.fs_usc_gpu, b.fbload_fs_rt[0].gpu, "RGBA16F's load");
    assert!(core::ptr::eq(ld.fs, &fl.fs_rt_sh[0]));
    let t = ld.textures[0];
    assert_eq!(t.format, GLES_TEXFMT_SRGB8_A8);
    let mut w = [0u32; TEX_DESC_DWORDS as usize];
    build_tex_desc(&mut w, &t, &mut 0);
    assert_eq!((w[0] >> 3) & 1, 1, "the TPU decodes");
}

/// A masked clear of an sRGB target takes RGBA16F's masked program (it
/// reads the linear pixel back for the channels left off) and its float
/// uniform is the clear colour clamped to [0, 1].
#[test]
fn a_masked_srgb_clear_takes_the_f16x4_program_and_a_clamped_colour() {
    let rig = Rig::new();
    let mut first = rig.draw(3);
    first.do_clear = false;
    srgb_target(&mut first);
    assert_eq!(draw(&first), 0);
    let mut cq = rig.draw(0);
    srgb_target(&mut cq);
    cq.clear_quad = true;
    cq.do_clear = true;
    cq.clear_rgba = [2.0, 0.5, -1.0, 1.0];
    cq.clear_color_mask = 0b0011;
    assert_eq!(draw(&cq), 0);
    let fl = rig.fbload();
    let i = clear_masked_index(crate::shaderc::SHC_RT_F16X4, 0b0011).expect("a partial mask");
    assert_eq!(fl.load_draw.fs, &fl.clear_mask_sh[i] as *const ShcShader, "RGBA16F's form");
    assert!(i >= 14, "past the RGBA8 forms");
    // SAFETY: the uniform pointer is the backend's own four floats.
    let u = unsafe { core::slice::from_raw_parts(fl.load_draw.fs_uniform_cpu as *const f32, 4) };
    assert_eq!(u, [1.0, 0.5, 0.0, 1.0]);
}

/// An sRGB attachment beside an RGBA8 one is drawn as RGBA8 whose PBE
/// state encodes, per render target (`srgb_beside_other_as_rgba8`): U8
/// sources, REG_WORD0 `gamma` on the sRGB slot alone, the background clear
/// the linear colour's bytes (the PBE encodes them), and the next frame's
/// load of the sRGB attachment decodes (TPU gamma). With the sRGB
/// attachment as draw buffer 0, a program of the sRGB class (it encodes or
/// writes halves for every output) is refused by name.
#[test]
fn an_srgb_attachment_beside_another_encodes_its_own_target() {
    let rig = Rig::new();
    let mut m = rig.draw(3);
    m.num_targets = 2;
    m.clear_rgba = [0.5, 0.25, 0.0, 1.0];
    m.targets[0] = GlesDrawTarget { gpu: m.target_gpu, w: 64, h: 64, format: GLES_SURF_RGBA8888, out_shift: 0 };
    m.targets[1] =
        GlesDrawTarget { gpu: m.target_gpu + 0x10_0000, w: 64, h: 64, format: GLES_SURF_SRGB8_A8, out_shift: 0 };
    assert_eq!(draw(&m), 0, "{:?}", rig.logs());
    let bg = rig.b().bg_color.gpu;
    assert_eq!(pvr_backend_flush(), 0);
    let (k, _) = rig.kicks()[0];
    assert_eq!(k.frag.num_rt, 2);
    let want = u32::from_le_bytes([128, 64, 0, 255]);
    let col: Vec<u32> = (0..2).map(|i| rig.gpu_u32(bg + 4 * i)).collect();
    assert_eq!(col, [want, want], "the linear clear colour's bytes, once per attachment");
    let emits = rig.eot_emits();
    let e = emits.last().expect("an end-of-tile program");
    for i in 0..2 {
        let a = m.targets[i].gpu;
        assert_eq!(e[2 * i..2 * i + 2], pbe_emit_words(a, GLES_SURF_RGBA8888, i as u32, i as u32), "attachment {i}");
        assert_eq!((k.frag.pbe_word[i][0] >> 4) & 1, i as u64, "attachment {i}: PBE gamma");
    }

    /* the next frame loads both: attachment 1 through the TPU's gamma */
    let mut l = m;
    l.do_clear = false;
    assert_eq!(draw(&l), 0, "{:?}", rig.logs());
    assert!(rig.b().frame_loads_color, "the frame loads its colour");
    let fl = rig.fbload();
    assert_eq!(fl.loads[1].tex.base_gpu, m.targets[1].gpu, "attachment 1 loaded");
    assert_eq!(fl.loads[1].tex.format, GLES_TEXFMT_SRGB8_A8, "decoded by the TPU");
    assert_eq!(pvr_backend_flush(), 0);

    let mut s = m;
    s.target_format = GLES_SURF_SRGB8_A8;
    s.targets[0].format = GLES_SURF_SRGB8_A8;
    s.targets[1].format = GLES_SURF_RGBA8888;
    // SAFETY: the rig's fragment record outlives the draw.
    let enc = ShcShader { blend_key: shaderc::SHC_BLEND_KEY_SRGB_ENCODED, ..unsafe { *s.fs } };
    s.fs = &enc;
    assert_eq!(draw(&s), -util::ENOTSUP);
    assert!(rig.logs().iter().any(|l| l.contains("SRGB8_ALPHA8 draw buffer 0 beside")), "{:?}", rig.logs());
}

/// An sRGB attachment beside an integer one (the mixed key's sRGB slot,
/// `target_key::SHC_TARGET_KEY_SRGB`) is drawn as it is, not as RGBA8
/// (`srgb_slot_in_int_mix`): its halves on the even pair after the integer
/// attachment, its clear its own quad of the linear colour's clamped halves
/// through the two-dword clear program moved to register 2 (the background
/// object cannot carry the mix, `clear_by_target_quads`), its load decoded
/// by the TPU, and its end-of-tile emit the SRGB8_ALPHA8 one (F16 source)
/// with the PBE's `gamma` on its slot alone.
#[test]
fn an_srgb_attachment_beside_an_integer_one_clears_and_stores_its_own_halves() {
    let rig = Rig::new();
    let mut d = rig.draw(0);
    two_targets(&mut d, [GLES_SURF_R32UI, GLES_SURF_SRGB8_A8]);
    d.clear_rgba = [0.2, 1.5, -0.5, 1.0];
    assert_eq!(draw(&d), 0, "{:?}", rig.logs());
    let b = rig.b();
    assert_eq!((b.draw_gamma, b.frame_gamma), (0, 0), "no attachment drawn as RGBA8 with gamma");
    assert_eq!(b.targets[1].format, GLES_SURF_SRGB8_A8, "the attachment kept as it is");
    assert_eq!(attachment_out_reg(b, 1), Some(2), "the halves on the even pair");
    assert!(b.frame_loads_color && !b.frame_cleared, "per-attachment quads over the frame's load");
    let fl = rig.fbload();
    assert_eq!(fl.loads[1].tex.base_gpu, d.targets[1].gpu, "attachment 1 loaded");
    assert_eq!(fl.loads[1].tex.format, GLES_TEXFMT_SRGB8_A8, "decoded by the TPU");
    let h = |v: f32| super::f32_to_f16_bits(v);
    assert_eq!(fl.clear_pack, [h(0.2) | h(1.0) << 16, h(0.0) | h(1.0) << 16, 0, 0], "attachment 1's clamped halves");
    assert_eq!(fl.load_draw.fs_usc_gpu, b.clear_fs_at[1][1].gpu, "the two-dword program moved to register 2");
    assert_eq!(pvr_backend_flush(), 0);
    let (k, _) = rig.kicks().last().cloned().expect("a kick");
    assert_eq!(k.frag.num_rt, 2);
    let emits = rig.eot_emits();
    let e = emits.last().expect("an end-of-tile program");
    assert_eq!(e[2..4], pbe_emit_words(d.targets[1].gpu, GLES_SURF_SRGB8_A8, 2, 1), "attachment 1 from register 2");
    for i in 0..2 {
        assert_eq!((k.frag.pbe_word[i][0] >> 4) & 1, i as u64, "attachment {i}: PBE gamma");
    }
    assert!(!rig.logs().iter().any(|l| l.contains("refused") || l.contains("not cleared")), "{:?}", rig.logs());
}

/// `n` sRGB attachments, the first the rig's target, each 64x64.
fn srgb_targets(d: &mut GlesDraw, n: usize) {
    d.target_format = GLES_SURF_SRGB8_A8;
    d.num_targets = n as u8;
    for i in 0..n {
        let gpu = if i == 0 { d.target_gpu } else { HEAP_GENERAL_BASE + 0x2100_0000 + i as u64 * 0x10_0000 };
        d.targets[i] = GlesDrawTarget { gpu, w: 64, h: 64, format: GLES_SURF_SRGB8_A8, out_shift: 0 };
    }
}

/// Three sRGB attachments (`fragment_out.array.fixed.srgb8_alpha8_*`
/// draws three) are drawn as RGBA8 attachments whose bytes are already
/// encoded: by the shader (its key `SHC_BLEND_KEY_SRGB_ENCODED`), one output
/// register each, and for the background clear here, the colour's encoded
/// bytes once per attachment. The end-of-tile emits are RGBA8888's (U8
/// sources, no PBE gamma); with halves, three would need six registers.
#[test]
fn three_srgb_attachments_are_drawn_as_encoded_rgba8_bytes() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    // SAFETY: the rig's fragment record outlives the draw.
    let enc = ShcShader { blend_key: shaderc::SHC_BLEND_KEY_SRGB_ENCODED, ..unsafe { *d.fs } };
    d.fs = &enc;
    d.clear_rgba = [0.5, 0.2, 1.5, 0.25];
    srgb_targets(&mut d, 3);
    assert_eq!(draw(&d), 0);
    let bg = rig.b().bg_color.gpu;
    assert_eq!(pvr_backend_flush(), 0);
    let (k, _) = rig.kicks()[0];
    assert_eq!(k.frag.num_rt, 3);
    let srgb = |x: f32| crate::gl::srgb::encode(x);
    let want = u32::from_le_bytes([srgb(0.5), srgb(0.2), 255, 64]);
    assert_eq!((srgb(0.5), srgb(0.2)), (188, 124), "the curve's bytes");
    let col: Vec<u32> = (0..4).map(|i| rig.gpu_u32(bg + 4 * i)).collect();
    assert_eq!(col, [want, want, want, 0], "the encoded clear colour, once per attachment");
    let emits = rig.eot_emits();
    let e = emits.last().expect("an end-of-tile program");
    for i in 0..3 {
        let a = d.targets[i].gpu;
        assert_eq!(e[2 * i..2 * i + 2], pbe_emit_words(a, GLES_SURF_RGBA8888, i as u32, i as u32), "attachment {i}");
        assert_eq!((k.frag.pbe_word[i][0] >> 4) & 1, 0, "attachment {i}: no PBE gamma");
    }
}

/// A program that does not encode -- the one-target sRGB variant a blend or
/// a colour mask asks for, which writes halves -- is refused by name with
/// several sRGB attachments, and so is a scissored or masked colour clear
/// (its quad writes pixel output 0 alone). The full clear is drawn.
#[test]
fn several_srgb_attachments_refuse_halves_and_a_clear_quad_by_name() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    let halves = shaderc::SHC_BLEND_KEY_REPLACE | shaderc::shc_blend_key_target(shaderc::SHC_RT_SRGB, 0b0001);
    // SAFETY: the rig's fragment record outlives the draw.
    let masked = ShcShader { blend_key: halves, ..unsafe { *d.fs } };
    d.fs = &masked;
    srgb_targets(&mut d, 2);
    assert_eq!(draw(&d), -util::ENOTSUP);
    assert!(rig.logs().iter().any(|l| l.contains("several SRGB8_ALPHA8 attachments with a blend")), "{:?}", rig.logs());

    let mut cq = rig.draw(0);
    srgb_targets(&mut cq, 2);
    cq.clear_quad = true;
    cq.do_clear = true;
    assert_eq!(draw(&cq), -util::ENOTSUP);
    assert!(rig.logs().iter().any(|l| l.contains("masked colour clear of several SRGB8_ALPHA8")), "{:?}", rig.logs());
    cq.clear_quad = false;
    assert_eq!(draw(&cq), 0, "the background object clears every attachment");
}

/// Two sRGB attachments whose list starts at attachment 1 (`out_shift` 1:
/// glDrawBuffers({GL_NONE, ATT1, ATT2})) are not drawn: the encoding
/// program's output registers are laid out from output 0, so the PowerVR
/// refuses the shift by name before the sRGB path, never storing output 0.
#[test]
fn shifted_srgb_attachments_are_refused_by_name() {
    let rig = Rig::new();
    let mut d = rig.draw(3);
    // SAFETY: the rig's fragment record outlives the draw.
    let enc = ShcShader { blend_key: shaderc::SHC_BLEND_KEY_SRGB_ENCODED, ..unsafe { *d.fs } };
    d.fs = &enc;
    srgb_targets(&mut d, 2);
    d.targets[0].out_shift = 1;
    assert_eq!(draw(&d), -util::ENOTSUP);
    assert!(rig.logs().iter().any(|l| l.contains("draw buffer 0 is GL_NONE")), "{:?}", rig.logs());
    d.targets[0].out_shift = 0;
    assert_eq!(draw(&d), 0, "unshifted: drawn");
    assert_eq!(pvr_backend_flush(), 0);
}

/* ---- glGenerateMipmap on the GPU ------------------------------------------ */

/// The binding the GL core hands `generate_mipmap` for a `w` x `h` RGBA8 2D
/// texture at `base` whose level 0 rows are `stride` texels apart
/// (`gl::draw::texture_bind_2d`), under a mipmap filter.
fn mip_bind(base: u64, w: u32, h: u32, stride: u32, levels: u8) -> GlesTextureBind {
    GlesTextureBind {
        unit: 0,
        format: GLES_TEXFMT_RGBA8,
        type_: GLES_TEXTYPE_2D,
        layers: 1,
        base_gpu: base,
        width: w,
        height: h,
        stride_texels: stride,
        bytes: stride * h * 4,
        linear_filter: 1,
        min_linear: 1,
        mip_filter: 2,
        mip_levels: levels,
        content_gen: 7,
        ..GlesTextureBind::ZERO
    }
}

fn generate(b: &GlesTextureBind, levels: u32) -> i32 {
    // SAFETY: a valid binding for the call.
    unsafe { pvr_generate_mipmap(b, levels) }
}

fn chain_back(b: &GlesTextureBind, levels: u32) {
    // SAFETY: a valid binding for the call.
    unsafe { pvr_return_mipmap_chain(b, levels) }
}

/// (made, refused) since the backend started.
fn mip_counts() -> (u32, u32) {
    let (mut made, mut refused) = (0u32, 0u32);
    // SAFETY: two valid u32 out-pointers.
    unsafe { pvr_backend_mip_chains(&mut made, &mut refused) };
    (made, refused)
}

/// The level draws of the chain: per kick (its width, height, the
/// attachment's emit address, the PBE register words), per draw (the texture
/// descriptor's words and the two uniform floats it DMA'd), and the fragment
/// program each kick ran.
struct LevelDraws {
    kicks: Vec<(u32, u32, u64, [u64; 2])>,
    descs: Vec<Vec<u32>>,
    scales: Vec<[f32; 2]>,
    fs: Vec<u64>,
}

fn level_draws(rig: &Rig) -> LevelDraws {
    let kicks = rig
        .kicks()
        .iter()
        .zip(rig.eot_emits())
        .map(|((k, _), e)| (k.width, k.height, emit_address(e[0], e[1]), k.frag.pbe_word[0]))
        .collect();
    let mut descs = Vec::new();
    let mut scales = Vec::new();
    for (dk, words) in rig.dma_kicks().iter().zip(with_gen(|g| g.dma_words.clone())) {
        let desc = dk.iter().position(|k| k.2 == 0 && k.1 == TEX_DESC_DWORDS).expect("one descriptor at sh0");
        descs.push(words[desc].clone());
        let uni = dk.iter().position(|k| k.2 == TEX_DESC_DWORDS && k.1 == 2).expect("the two-float block after it");
        scales.push([f32::from_bits(words[uni][0]), f32::from_bits(words[uni][1])]);
    }
    let fs = with_platform(|p| p.kick_usc_rates.iter().map(|r| r.0).collect());
    LevelDraws { kicks, descs, scales, fs }
}

/// The descriptor the backend builds for level `(w, h)` at `base`, `pitch`
/// texels a row, bound as the quad's source: one level, linear filters,
/// CLAMP_TO_EDGE.
fn source_desc(base: u64, w: u32, h: u32, pitch: u32) -> Vec<u32> {
    let b = GlesTextureBind {
        unit: 0,
        format: GLES_TEXFMT_RGBA8,
        type_: GLES_TEXTYPE_2D,
        layers: 1,
        base_gpu: base,
        width: w,
        height: h,
        stride_texels: pitch,
        linear_filter: 1,
        min_linear: 1,
        mip_filter: 0,
        mip_levels: 1,
        wrap_s: GLES_WRAP_CLAMP_TO_EDGE,
        wrap_t: GLES_WRAP_CLAMP_TO_EDGE,
        ..GlesTextureBind::ZERO
    };
    let mut w = vec![0u32; TEX_DESC_DWORDS as usize];
    let mut warned = 0;
    build_tex_desc(&mut w, &b, &mut warned);
    w
}

/// A 64x64 RGBA8 chain of seven levels: six kicks, one per level above 0,
/// each a frame into that level -- its own width and height, its address
/// level 0's plus the levels before it (64x64, 32x32, ... each 4 bytes a
/// texel, the TPU's walk), its PBE line stride the level's own pitch (the
/// 1x1 tail one texel a row) -- holding one six-vertex quad and no load
/// quad (the frame begins with a background clear), drawn with the quad
/// vertex program and the mipmap fragment program, the level above bound
/// alone as a one-level linear CLAMP_TO_EDGE source and 1 / the level's
/// size as the two uniform floats. Every kick is submitted before the call
/// returns, the frame is closed, and the chain's last fence is remembered.
#[test]
fn a_64x64_chain_is_drawn_level_by_level_into_the_storage() {
    let rig = Rig::new();
    with_platform(|p| p.kick_usc_rates.clear());
    let base = HEAP_GENERAL_BASE + 0x3000_0000;
    let b = mip_bind(base, 64, 64, 64, 7);
    assert_eq!(generate(&b, 7), 1);
    assert!(!rig.b().frame_open, "the chain's last frame was submitted");
    assert_eq!(rig.b().last_fence, 6);
    assert_eq!(rig.b().mip_fence, 6);
    assert_eq!(mip_counts(), (1, 0));
    let got = level_draws(&rig);
    /* level l: (64 >> l)^2 texels, 4 bytes each, straight after level l-1 */
    let sizes = [64u32, 32, 16, 8, 4, 2, 1];
    let mut off = [0u64; 7];
    for l in 1..7 {
        off[l] = off[l - 1] + u64::from(sizes[l - 1] * sizes[l - 1] * 4);
    }
    assert_eq!(off, [0, 16384, 20480, 21504, 21760, 21824, 21840]);
    assert_eq!(got.kicks.len(), 6);
    for l in 1..7 {
        let (w, h, addr, pbe) = got.kicks[l - 1];
        let s = sizes[l];
        /* every level kick declares level 1's size (one render-target set for
         * the chain); the level's own extent is the PBE's clip, below */
        assert_eq!((w, h), (32, 32), "kick {} renders level {l} on level 1's target size", l - 1);
        assert_eq!(addr, base + off[l], "level {l}'s address");
        assert_eq!(pbe, pbe_reg_words(GLES_SURF_RGBA8888, false, s, s, s, false, false), "level {l}'s PBE words");
        assert_eq!(got.descs[l - 1], source_desc(base + off[l - 1], sizes[l - 1], sizes[l - 1], sizes[l - 1]));
        assert_eq!(got.scales[l - 1], [1.0 / s as f32, 1.0 / s as f32], "level {l}'s u_scale");
    }
    let mipgen = heap_off_of(rig.b().mipgen_fs.gpu) as u64;
    assert_eq!(got.fs, vec![mipgen; 6], "every kick ran the mipmap fragment program");
    /* one object per kick: the quad; no load quad ahead of it */
    let il = rig.index_lists();
    assert_eq!(il.len(), 6);
    assert!(il.iter().all(|&l| l == (PVR_VDM_TOPOLOGY_TRI_LIST, rig.b().seq_idx.gpu, 6, 0)), "{il:?}");
    assert!(rig.streams().iter().all(|s| s[0].address == rig.b().fbload_quad.gpu), "the quad's six vertices");
    assert!(
        rig.logs().iter().any(|l| l.contains("the GPU made levels 1..=6 of the 7-level chain of a 64x64 texture")),
        "{:?}",
        rig.logs()
    );
}

/// glmark2's terrain: an 800x600 chain (ten levels, GL's floor at every
/// step), laid out as the 1024x1024 chain it sits in (gl::texture
/// pot_chain_layout: level l is 1024 >> l texels a row, 1024 >> l rows,
/// each level straight after the last). Each kick renders the GL extent of
/// its level into the top-left of that physical level, at the physical
/// pitch, and samples the GL extent of the level above at its pitch.
#[test]
fn an_800x600_chain_is_drawn_as_the_power_of_two_chain_it_is_laid_out_in() {
    let rig = Rig::new();
    let base = HEAP_GENERAL_BASE + 0x2000_0000;
    let b = mip_bind(base, 800, 600, 1024, 10);
    assert_eq!(generate(&b, 10), 1);
    let got = level_draws(&rig);
    /* (GL width, GL height, physical pitch = rows) per level, by the rules */
    let lv: [(u32, u32, u32); 10] = [
        (800, 600, 1024),
        (400, 300, 512),
        (200, 150, 256),
        (100, 75, 128),
        (50, 37, 64),
        (25, 18, 32),
        (12, 9, 16),
        (6, 4, 8),
        (3, 2, 4),
        (1, 1, 2),
    ];
    let mut off = [0u64; 10];
    for l in 1..10 {
        off[l] = off[l - 1] + u64::from(lv[l - 1].2 * lv[l - 1].2 * 4);
    }
    assert_eq!(off[1], 4 * 1024 * 1024);
    assert_eq!(off[9], 5_592_384);
    assert_eq!(got.kicks.len(), 9);
    for l in 1..10 {
        let (w, h, addr, pbe) = got.kicks[l - 1];
        let (lw, lh, pitch) = lv[l];
        assert_eq!((w, h), (400, 300), "level {l} on level 1's target size");
        assert_eq!(addr, base + off[l], "level {l}'s address");
        assert_eq!(pbe, pbe_reg_words(GLES_SURF_RGBA8888, false, lw, lh, pitch, false, false), "level {l}'s PBE words");
        let (sw, sh, sp) = lv[l - 1];
        assert_eq!(got.descs[l - 1], source_desc(base + off[l - 1], sw, sh, sp), "level {l} samples level {}", l - 1);
        assert_eq!(got.scales[l - 1], [1.0 / lw as f32, 1.0 / lh as f32]);
    }
    /* the GL core's layout of the same chain: the same offsets and pitches */
    let (gl_off, gl_levels, _, _) =
        crate::gl::texture::chain_layout_npot(800, 600, 1, 4, false, 0, true, true).unwrap();
    assert_eq!(gl_levels, 10);
    assert_eq!(gl_off[..10].iter().map(|&o| u64::from(o)).collect::<Vec<_>>(), off);
    for (l, &(_, _, pitch)) in lv.iter().enumerate() {
        assert_eq!(crate::gl::context::pot_chain_level_pitch(800, l as u32), pitch, "level {l}'s pitch");
    }
}

/// The same chain with the CPU tail on (`mip_cpu_tail`, off by default since
/// its board run; MIP_CPU_TAIL_TEXELS): the levels over 64x64
/// texels alone are drawn -- 400x300, 200x150 and 100x75, three kicks, not
/// nine -- the last of them is waited for, and the answer is 2 + 3: the GL
/// core filters levels 4.. from level 3. A 256x256 chain draws level 1
/// alone (2 + 1); a chain whose levels are all large (2x2, two levels) is
/// drawn whole and not waited for, as before.
#[test]
fn a_chain_with_small_levels_draws_the_large_ones_and_waits_for_them() {
    let rig = Rig::new();
    rig.b().mip_cpu_tail = true;
    with_platform(|p| p.hold_completion = true);
    let base = HEAP_GENERAL_BASE + 0x2000_0000;
    let b = mip_bind(base, 800, 600, 1024, 10);
    assert_eq!(generate(&b, 10), 2 + 3);
    let got = level_draws(&rig);
    assert_eq!(
        got.kicks.iter().map(|k| k.3).collect::<Vec<_>>(),
        [(400, 300, 512), (200, 150, 256), (100, 75, 128)].map(|(w, h, p)| pbe_reg_words(
            GLES_SURF_RGBA8888,
            false,
            w,
            h,
            p,
            false,
            false
        )),
        "levels 1 ..= 3"
    );
    assert_eq!(rig.b().mip_fence, 3);
    assert_eq!(with_platform(|p| p.waits.last().copied()), Some(3), "the chain's last kick was waited for");
    assert!(!rig.b().frame_open);
    assert_eq!(mip_counts(), (1, 0));
    assert!(rig.logs().iter().any(|l| l.contains("levels 1..=3 of the 10-level chain")), "{:?}", rig.logs());

    let square = mip_bind(base, 256, 256, 256, 9);
    assert_eq!(generate(&square, 9), 2 + 1);
    assert_eq!(rig.kicks().len(), 3 + 1, "128x128 alone");
    assert_eq!(with_platform(|p| p.waits.last().copied()), Some(4));

    let waits = with_platform(|p| p.waits.len());
    let two = mip_bind(base, 2, 2, 2, 2);
    assert_eq!(generate(&two, 2), 1, "level 1 is the whole chain");
    assert_eq!(rig.kicks().len(), 3 + 1 + 1);
    assert_eq!(with_platform(|p| p.waits.len()), waits, "no wait");
}

/// A tall chain is drawn up to its first 1-wide level with rows under it
/// (32x64: level 5, 1x2), by a kick a level, and the last is waited for
/// before the answer 2 + 4: the GL core filters levels 5 and 6.
#[test]
fn a_tall_chain_is_drawn_up_to_its_one_wide_levels_and_waited_for() {
    let rig = Rig::new();
    with_platform(|p| p.hold_completion = true);
    let tall = mip_bind(HEAP_GENERAL_BASE + 0x2000_0000, 32, 64, 32, 7);
    assert_eq!(generate(&tall, 7), 2 + 4);
    assert_eq!(rig.kicks().len(), 4, "levels 1 ..= 4");
    assert_eq!(with_platform(|p| p.waits.last().copied()), Some(4), "the chain's last kick was waited for");
    assert_eq!(mip_counts(), (1, 0));
}

/// The chain layout the backend walks is the GL core's, size for size
/// (`gl::texture::chain_layout_npot` with the PowerVR's flags: a packed
/// chain, a non-power-of-two size as its power-of-two extent): the offsets
/// and the pitch of every level, power-of-two and not, square and not, and
/// the 1-wide and 1-high tails.
#[test]
fn the_chain_layout_is_the_gl_cores_for_every_shape() {
    let sizes = [
        (64, 64),
        (800, 600),
        (1600, 1200),
        (255, 255),
        (32, 64),
        (64, 32),
        (1, 64),
        (64, 1),
        (2, 2),
        (6, 5),
        (128, 32),
        (3, 1000),
    ];
    for (w, h) in sizes {
        let (off, levels, _, pitch0) = crate::gl::texture::chain_layout_npot(w, h, 1, 4, false, 0, true, true).unwrap();
        assert_eq!(pitch0, 0, "no chain pitch on the PowerVR");
        let is_pot = w.is_power_of_two() && h.is_power_of_two();
        let stride = if is_pot {
            crate::gl::context::one_wide_level_pitch(w, w, true)
        } else {
            crate::gl::context::pot_chain_level_pitch(w, 0)
        };
        let mut lv = [MipLevel::default(); CAP_MIP_LEVELS];
        let n = mip_chain_layout(w, h, stride, u32::from(levels), &mut lv).unwrap_or_else(|| panic!("{w}x{h}"));
        assert_eq!(n, usize::from(levels), "{w}x{h}");
        for l in 0..n {
            assert_eq!(lv[l].off, off[l], "{w}x{h} level {l}'s offset");
            let pitch = if is_pot {
                crate::gl::context::one_wide_level_pitch(w, crate::gl::context::pot_level_side(w, l as u32), true)
            } else {
                crate::gl::context::pot_chain_level_pitch(w, l as u32)
            };
            assert_eq!(lv[l].pitch, pitch, "{w}x{h} level {l}'s pitch");
            assert_eq!(
                (lv[l].w, lv[l].h),
                (crate::gl::context::pot_level_side(w, l as u32), crate::gl::context::pot_level_side(h, l as u32)),
                "{w}x{h} level {l}'s extent"
            );
        }
        /* a stride that is not level 0's pitch is a layout this backend did
         * not ask for */
        assert!(mip_chain_layout(w, h, stride + 2, u32::from(levels), &mut lv).is_none(), "{w}x{h}");
    }
    let mut lv = [MipLevel::default(); CAP_MIP_LEVELS];
    assert!(mip_chain_layout(64, 64, 64, 1, &mut lv).is_none(), "one level is no chain");
    assert!(mip_chain_layout(0, 64, 64, 2, &mut lv).is_none());
    assert!(mip_chain_layout(64, 64, 64, CAP_MIP_LEVELS as u32 + 1, &mut lv).is_none());
}

/// What stays the GL core's CPU filter, each refused before any kick and
/// counted, the first one logged with its reason: another format, a
/// B,G,R,A image, a cube face stack, an address outside the heap, one
/// level, a stride that is not the layout's, and a chain whose level 1
/// already is 1 wide with rows under it (2x128: 1x64 at one texel a row,
/// which the PBE, writing pixel pairs, cannot be pointed at). A 64x1 chain
/// has no such level (its 1-high tail is wide) and is made.
#[test]
fn chains_the_gpu_cannot_make_are_left_to_the_cpu_by_name() {
    let rig = Rig::new();
    let base = HEAP_GENERAL_BASE + 0x2000_0000;
    let mut l8 = mip_bind(base, 64, 64, 64, 7);
    l8.format = GLES_TEXFMT_L8;
    let mut bgra = mip_bind(base, 64, 64, 64, 7);
    bgra.bgra = 1;
    let mut cube = mip_bind(base, 64, 64 * 6, 64, 7);
    cube.type_ = GLES_TEXTYPE_CUBE;
    cube.layers = 6;
    let outside = mip_bind(0x1000, 64, 64, 64, 7);
    let one = mip_bind(base, 64, 64, 64, 1);
    let stride = mip_bind(base, 64, 64, 66, 7);
    let narrow = mip_bind(base, 2, 128, 2, 8);
    let cases: [(&str, &GlesTextureBind, u32); 7] = [
        ("l8", &l8, 7),
        ("bgra", &bgra, 7),
        ("cube", &cube, 7),
        ("outside", &outside, 7),
        ("one level", &one, 1),
        ("stride", &stride, 7),
        ("2x128", &narrow, 8),
    ];
    for (i, (what, b, levels)) in cases.iter().enumerate() {
        assert_eq!(generate(b, *levels), 0, "{what}");
        assert!(rig.kicks().is_empty(), "{what}: no kick");
        assert!(!rig.b().frame_open, "{what}: no frame");
        assert_eq!(mip_counts(), (0, i as u32 + 1), "{what}");
    }
    let lines = rig.logs();
    let said: Vec<&String> = lines.iter().filter(|l| l.contains("is left to the CPU")).collect();
    assert_eq!(said.len(), 1, "the first refusal alone is logged: {lines:?}");
    assert!(said[0].contains("64x64 texture (format 8)") && said[0].contains("not a plain RGBA8"), "{}", said[0]);
    /* a wide 1-high tail is drawn: 64x1, 32x1, ... 1x1 at pitches 64 .. 1 */
    let wide = mip_bind(base, 64, 1, 64, 7);
    assert_eq!(generate(&wide, 7), 1);
    let got = level_draws(&rig);
    assert_eq!(
        got.kicks.iter().map(|k| (k.0, k.1)).collect::<Vec<_>>(),
        [(32, 1); 6],
        "every level kick on level 1's target size"
    );
    assert_eq!(got.kicks[5].2, base + (64 + 32 + 16 + 8 + 4 + 2) * 4, "the 1x1 tail right after the 2x1");
    assert_eq!(mip_counts(), (1, 7));
    /* the pool's top region, where every texture over 256 KiB sits: heap
     * offsets from 1 GiB up to the heap's 4 GiB of u32 offsets are inside
     * (the first board run refused glmark2's every chain under a 1 GiB
     * window); the first byte past them is not */
    let top = mip_bind(HEAP_GENERAL_BASE + 0xC000_0000, 64, 64, 64, 7);
    assert_eq!(generate(&top, 7), 1, "3 GiB into the heap");
    let past = mip_bind(HEAP_GENERAL_BASE + 0x1_0000_0000, 64, 64, 64, 7);
    assert_eq!(generate(&past, 7), 0, "4 GiB into the heap");
    assert_eq!(mip_counts(), (2, 8));
}

/// The GL core about to read or write a GPU-made chain's levels on the CPU
/// (`return_mipmap_chain`): the chain's last kick is waited for, once; a
/// chain already complete, or none made, waits for nothing.
#[test]
fn asking_the_chain_back_waits_for_its_last_kick() {
    let _rig = Rig::new();
    with_platform(|p| p.hold_completion = true);
    let base = HEAP_GENERAL_BASE + 0x2000_0000;
    let b = mip_bind(base, 64, 64, 64, 7);
    chain_back(&b, 7);
    assert!(with_platform(|p| p.waits.is_empty()), "nothing made yet: nothing to wait for");
    assert_eq!(generate(&b, 7), 1);
    /* the frame sets (four) are reused as the chain's six kicks go out: the
     * waits so far are for those, not for the chain's end */
    let before = with_platform(|p| p.waits.clone());
    assert!(before.iter().all(|&f| f < 6), "{before:?}");
    chain_back(&b, 7);
    let waits = with_platform(|p| p.waits.clone());
    assert_eq!(waits.last(), Some(&6), "{waits:?}");
    assert_eq!(waits.len(), before.len() + 1);
    chain_back(&b, 7);
    assert_eq!(with_platform(|p| p.waits.len()), waits.len(), "complete: no second wait");
}

/// A chain whose kicks cannot be submitted is left to the CPU: 0, with every
/// kick recorded so far waited for (the CPU filter rewrites the levels they
/// write), the frame closed, and the refusal counted and logged.
#[test]
fn a_chain_whose_kick_does_not_submit_is_left_to_the_cpu() {
    let rig = Rig::new();
    with_platform(|p| p.fail_submit = true);
    let base = HEAP_GENERAL_BASE + 0x2000_0000;
    let b = mip_bind(base, 64, 64, 64, 7);
    assert_eq!(generate(&b, 7), 0);
    assert!(!rig.b().frame_open);
    assert_eq!(rig.b().mip_fence, 0, "no chain made");
    assert_eq!(mip_counts(), (0, 1));
    assert!(rig.logs().iter().any(|l| l.contains("is left to the CPU")), "{:?}", rig.logs());
    with_platform(|p| p.fail_submit = false);
    /* the next chain is made as usual */
    assert_eq!(generate(&b, 7), 1);
    assert_eq!(mip_counts(), (1, 1));
}

/// A chain asked for while a frame into level 0 is still open (glmark2's
/// terrain renders into the texture, then asks for its chain): that frame
/// is submitted first, and the level kicks follow it in order.
#[test]
fn a_chain_asked_for_during_a_frame_into_level_0_follows_that_frames_kick() {
    let rig = Rig::new();
    let base = HEAP_GENERAL_BASE + 0x2000_0000;
    let mut d = rig.draw(3);
    d.target_gpu = base;
    assert_eq!(draw(&d), 0);
    assert!(rig.b().frame_open);
    let b = mip_bind(base, 64, 64, 64, 7);
    assert_eq!(generate(&b, 7), 1);
    let kicks = rig.kicks();
    assert_eq!(kicks.len(), 7, "the frame into level 0, then six levels");
    assert_eq!((kicks[0].0.width, kicks[0].0.height), (64, 64));
    assert_eq!((kicks[1].0.width, kicks[1].0.height), (32, 32));
    assert_eq!(rig.b().mip_fence, 7);
    /* the levels' store clip is theirs alone: the next frame into the
     * texture stores its whole target again */
    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    let kicks = rig.kicks();
    assert_eq!(kicks.len(), 8);
    assert_eq!(kicks[7].0.frag.pbe_word[0], pbe_reg_words(GLES_SURF_RGBA8888, false, 64, 64, 64, false, false));
    assert_eq!(kicks[6].0.frag.pbe_word[0], pbe_reg_words(GLES_SURF_RGBA8888, false, 1, 1, 1, false, false));
}

/// A level draw that fails before it opens its frame (here the open frame
/// into level 0 does not submit, so `draw_one` returns from the flush) leaves
/// no store clip behind: the next unrelated frame clips nothing and stores
/// its whole target.
#[test]
fn a_failed_level_draw_leaves_no_clip_on_the_next_frame() {
    let rig = Rig::new();
    let base = HEAP_GENERAL_BASE + 0x2000_0000;
    let mut d = rig.draw(3);
    d.target_gpu = base;
    assert_eq!(draw(&d), 0);
    assert!(rig.b().frame_open);
    with_platform(|p| p.fail_submit = true);
    let b = mip_bind(base, 64, 64, 64, 7);
    assert_eq!(generate(&b, 7), 0, "level 1's draw is refused");
    assert_eq!(mip_counts(), (0, 1));
    assert_eq!(rig.b().mip_clip, (0, 0), "the level's clip did not outlive its draw");
    with_platform(|p| p.fail_submit = false);
    let n = rig.kicks().len();
    /* an unrelated frame: another 64x64 target */
    let mut other = rig.draw(3);
    other.target_gpu = base + 0x10_0000;
    assert_eq!(draw(&other), 0);
    assert!(rig.b().frame_open);
    assert_eq!(rig.b().frame_clip, (0, 0), "the frame clips nothing");
    assert_eq!(pvr_backend_flush(), 0);
    let kicks = rig.kicks();
    assert!(kicks.len() > n, "the frame was kicked");
    assert_eq!(
        kicks.last().unwrap().0.frag.pbe_word[0],
        pbe_reg_words(GLES_SURF_RGBA8888, false, 64, 64, 64, false, false),
        "the whole target is stored"
    );
}

/* ---- the partial render's frag_pr block (PVR_BACKEND_OPT_PARTIAL_RENDER;
 * docs/notes/pvr-pr-bgload.md 5, docs/notes/pvr-pr-spm-const.md) ---- */

/// One 800x600 RGBA8 frame of a triangle, flushed; its kick.
fn pr_frame(rig: &Rig, knob: u32) -> PvrRenderKick {
    pvr_backend_set_option(PVR_BACKEND_OPT_PARTIAL_RENDER, knob);
    let mut d = rig.draw(3);
    (d.target_w, d.target_h) = (800, 600);
    d.viewport = [0, 0, 800, 600];
    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    rig.kicks().last().expect("a kick").0
}

fn frag_pr_is_zero(p: &PvrRenderFragPr) -> bool {
    p.spm_scratch_gpu == 0
        && p.spm_scratch_bytes == 0
        && p.reserved == 0
        && p.pbe_word.iter().all(|w| *w == [0, 0])
        && p.eot_pds_data == 0
        && p.eot_pds_data_bytes == 0
        && p.pds_pr_bgnd == [0; 3]
        && p.isp_zlsctl == 0
}

/// With the option off a kick's frag_pr block is zero and the backend
/// builds nothing for the partial render (no allocation, no PDS program, no
/// second end-of-tile program); with it on the frame's own words (geom,
/// frag) are the same bytes: only frag_pr differs.
#[test]
fn pr_knob_off_frag_pr_zero_and_words_unchanged() {
    let rig = Rig::new();
    let off = pr_frame(&rig, 0);
    assert!(frag_pr_is_zero(&off.frag_pr), "{:?}", off.frag_pr);
    assert!(!rig.b().pr.tried, "nothing built for the partial render with the option off");
    assert_eq!(rig.eot_emits().len(), 1, "one end-of-tile program, the frame's");
    assert!(rig.b().pr.mems().all(|m| m.impl_.is_null()));

    let on = pr_frame(&rig, 1);
    assert!(!frag_pr_is_zero(&on.frag_pr));
    let mut on_cleared = on;
    on_cleared.frag_pr = PvrRenderFragPr::default();
    let mut off_cleared = off;
    /* the two frames ran on different frame sets: their arena addresses */
    off_cleared.geom.vdm_ctrl_stream_base = on.geom.vdm_ctrl_stream_base;
    off_cleared.frag.isp_dbias_base = on.frag.isp_dbias_base;
    off_cleared.frag.isp_scissor_base = on.frag.isp_scissor_base;
    off_cleared.frag.event_pixel_pds_data = on.frag.event_pixel_pds_data;
    off_cleared.frag.pds_bgnd[0] = on.frag.pds_bgnd[0];
    off_cleared.frag.pds_bgnd[1] = on.frag.pds_bgnd[1];
    assert_eq!(kick_bytes(&on_cleared), kick_bytes(&off_cleared), "the option adds frag_pr and changes nothing else");
}

/// pds_pr_bgnd is non-zero only with the option, and only for a frame a
/// shipped load shader can reload (one attachment of one output dword at
/// one sample or 4x, or of two at one sample: super::spm::spm_load_for).
#[test]
fn pr_pds_pr_bgnd_only_with_the_option() {
    let rig = Rig::new();
    assert_eq!(pr_frame(&rig, 0).frag_pr.pds_pr_bgnd, [0; 3]);
    let on = pr_frame(&rig, 1).frag_pr.pds_pr_bgnd;
    assert!(on.iter().all(|&w| w != 0), "{on:x?}");
    /* a two-dword target (RGBA16F) and a 4x frame: their own load shaders
     * (pr_frag_pr_for_the_2dw_and_msaa4_loads); at 2x no shipped load
     * shader covers the frame, so no partial-render state */
    let mut d = rig.draw(3);
    d.samples = 2;
    assert_eq!(draw(&d), 0);
    assert_eq!(pvr_backend_flush(), 0);
    let k = rig.kicks().last().unwrap().0;
    assert_eq!(k.samples, 2);
    assert!(frag_pr_is_zero(&k.frag_pr));
}

/// The two-dword (RGBA16F) and 4x (RGBA8) frames with the option: each
/// reloaded by its own load shader (spm_load_2dw_blob, spm_load_msaa4_blob,
/// built on first use in the PR page after the scratches' DMA data), over a
/// scratch of Mesa's size for its dwords and samples, with the PR PBE words
/// of spm.rs and the image words of its R32G32_UINT or 4-sample R32_UINT
/// view. With the option off neither frame has a block.
#[test]
fn pr_frag_pr_for_the_2dw_and_msaa4_loads() {
    let rig = Rig::new();
    let frame = |fmt: u8, samples: u32, knob: u32| {
        pvr_backend_set_option(PVR_BACKEND_OPT_PARTIAL_RENDER, knob);
        let mut d = rig.draw(3);
        (d.target_w, d.target_h) = (800, 600);
        d.viewport = [0, 0, 800, 600];
        d.target_format = fmt;
        d.samples = samples as u8;
        assert_eq!(draw(&d), 0);
        assert_eq!(pvr_backend_flush(), 0);
        pvr_backend_set_option(PVR_BACKEND_OPT_PARTIAL_RENDER, 0);
        rig.kicks().last().expect("a kick").0
    };
    for (fmt, samples) in [(GLES_SURF_RGBA16F, 1), (GLES_SURF_RGBA8888, 4)] {
        assert!(frag_pr_is_zero(&frame(fmt, samples, 0).frag_pr), "knob off: {fmt} x{samples}");
    }
    assert!(!rig.b().pr.tried, "nothing built for the partial render with the option off");

    for (fmt, samples, load, v, bytes, img0, rate) in [
        /* 800 x 600 x 4 B x 2 dwords; U32U32 (35) at bit 27, swizzle
         * X, Y, 0, 1; INSTANCE */
        (GLES_SURF_RGBA16F, 1u32, SpmLoad::TwoDwords, 0usize, 3_840_000u32, 0x0257_0c7d_1800_0d84u64, 0u32),
        /* 800 x 600 x 4 B x 4 samples; U32, smpcnt log2(4) = 2 at bit 62;
         * FULL (sample shading) */
        (GLES_SURF_RGBA8888, 4, SpmLoad::OneDwordMsaa4, 1, 7_680_000, 0x8257_0c7c_c000_2d84, 2),
    ] {
        let k = frame(fmt, samples, 1);
        assert_eq!(k.samples, samples);
        let b = rig.b();
        let p = &k.frag_pr;
        assert!(!frag_pr_is_zero(p), "{load:?}: {p:?}");
        assert_eq!(p.spm_scratch_bytes, bytes, "{load:?}");
        assert_eq!(p.spm_scratch_bytes as u64, load.scratch_size(800, 600));
        let s = p.spm_scratch_gpu;
        assert_eq!(with_platform(|pl| pl.allocs.get(&s).map(|a| a.size)), Some(bytes as usize));
        let pbe = crate::pvr::spm::pbe_state(800, 600, load.output_dwords(), 0, samples, s).unwrap();
        assert_eq!(p.pbe_word[0], [pbe.reg[0], pbe.reg[1]]);
        assert!(p.pbe_word[1..].iter().all(|w| *w == [0, 0]));
        assert_eq!(&rig.eot_emits().last().unwrap()[..2], &pbe.state, "{load:?}: the PR emit");
        assert_eq!(*rig.eot_doutus().last().unwrap(), 0x1001, "{load:?}: the one-target DOUTU");
        assert_eq!(p.eot_pds_data, b.eot_pr_data_off);

        /* the load: this variant's kick, in its place of the PR page */
        let page = heap_off_of(b.pr.pds.gpu);
        let kick = page + PDS_ALIGN * (2 + PR_SCRATCH_SLOTS as u32 + v as u32);
        assert_eq!(b.pr.variant_kick_off[v], kick);
        let i = b.pr.scratch.iter().position(|x| x.mem.gpu == s).unwrap();
        assert_eq!(b.pr.scratch[i].load, load);
        assert_eq!(p.pds_pr_bgnd, pr_bgnd_words(&b.pr, i));
        let bg0 = csb_pack!(
            ROGUE_CR_PDS_BGRND0_BASE_pack,
            2,
            csb::ROGUE_CR_PDS_BGRND0_BASE {
                shader_addr: dev_addr(kick as u64),
                texunicode_addr: dev_addr((page + PDS_ALIGN) as u64)
            }
        );
        assert_eq!(p.pds_pr_bgnd[0], dw64(bg0));
        let usc = heap_off_of(b.pr.variant_fs[v].gpu) as u64;
        let (words, _, temps, _) = spm_load_blob(load);
        assert_eq!(rig.gpu_u32(b.pr.variant_fs[v].gpu), words[0]);
        assert!(with_platform(
            |pl| pl.kick_usc_temps.contains(&(usc, temps)) && pl.kick_usc_rates.contains(&(usc, rate))
        ));
        assert_eq!(rig.gpu_u32(b.pr.pds.gpu + (kick - page) as u64), usc as u32, "the fake kick's first data dword");

        /* the constants: the one-dword sampler, the image of this view */
        let c = b.pr.scratch[i].consts.gpu;
        let got: Vec<u32> = (0..8).map(|j| rig.gpu_u32(c + 4 * j)).collect();
        let a = s >> 2;
        let want = [
            0x0000_0fff,
            0x0002_2400,
            0,
            0,
            img0 as u32,
            (img0 >> 32) as u32,
            0x0000_031f | ((a & 0xffff) << 16) as u32,
            0x1000_0000 | (a >> 16) as u32,
        ];
        assert_eq!(got, want, "{load:?}: {got:08x?}");
    }
    /* the one-dword frame still takes the one-dword load at its old place */
    let k = pr_frame(&rig, 1);
    let b = rig.b();
    let page = heap_off_of(b.pr.pds.gpu);
    assert_eq!(b.pr.kick_off, page);
    let i = b.pr.scratch.iter().position(|x| x.mem.gpu == k.frag_pr.spm_scratch_gpu).unwrap();
    assert_eq!(b.pr.scratch[i].load, SpmLoad::OneDword);
    assert_eq!(k.frag_pr.spm_scratch_bytes, 1_920_000);
    pvr_backend_set_option(PVR_BACKEND_OPT_PARTIAL_RENDER, 0);
}

/// The frag_pr block of an 800x600 RGBA8 frame: the scratch (Mesa's size,
/// 1.92 MB), the PR PBE words of spm.rs over it, the PR end-of-tile data
/// in its own slot built from the PR PBE state, and the background load
/// (the load shader's kick, the 8-dword constants DMA, the sizes).
#[test]
fn pr_frag_pr_for_800x600_rgba8() {
    let rig = Rig::new();
    let k = pr_frame(&rig, 1);
    let b = rig.b();
    let p = &k.frag_pr;

    /* the scratch: align(800, 2) x 600 x 4 B x 1 sample x 1 dword */
    assert_eq!(p.spm_scratch_bytes, 1_920_000);
    assert_eq!(p.spm_scratch_bytes as u64, crate::pvr::spm::scratch_size(800, 600, 1, 1, 0));
    let s = p.spm_scratch_gpu;
    assert!((HEAP_GENERAL_BASE..HEAP_GENERAL_BASE + HEAP_WINDOW).contains(&s));
    assert_eq!(with_platform(|pl| pl.allocs.get(&s).map(|a| a.size)), Some(1_920_000));
    assert_eq!(p.reserved, 0);

    /* the PR PBE words: slot 0 the scratch's, the others zero */
    let pbe = crate::pvr::spm::pbe_state(800, 600, 1, 0, 1, s).unwrap();
    assert_eq!(p.pbe_word[0], [pbe.reg[0], pbe.reg[1]]);
    assert!(p.pbe_word[1..].iter().all(|w| *w == [0, 0]));

    /* the PR end-of-tile: its own slot, not the frame's, built from the PR
     * PBE state with the one-target DOUTU */
    assert_eq!(p.eot_pds_data, b.eot_pr_data_off);
    assert_ne!(p.eot_pds_data, k.frag.event_pixel_pds_data);
    assert_eq!(p.eot_pds_data_bytes, 16, "the fake generator's 4 data dwords");
    let emits = rig.eot_emits();
    let pr_emit = emits.last().unwrap();
    assert_eq!(&pr_emit[..2], &pbe.state);
    assert!(pr_emit[2..].iter().all(|&w| w == 0));
    assert_eq!(*rig.eot_doutus().last().unwrap(), 0x1001);
    assert_eq!(rig.gpu_u32(HEAP_PDS_BASE + b.eot_pr_data_off as u64), pbe.state[0]);

    /* the background load: the three words as pr_bgnd_words packs them,
     * pointing into the PR page, not at the clear's programs */
    assert_eq!(p.pds_pr_bgnd, pr_bgnd_words(&b.pr, 0));
    assert_ne!(p.pds_pr_bgnd[0], k.frag.pds_bgnd[0]);
    assert_ne!(p.pds_pr_bgnd[1], k.frag.pds_bgnd[1]);
    let page = heap_off_of(b.pr.pds.gpu);
    assert_eq!(b.pr.kick_off, page);
    assert_eq!(b.pr.dma_code_off, page + PDS_ALIGN);
    assert_eq!(b.pr.scratch[0].dma_data_off, page + 2 * PDS_ALIGN);
    let bg0 = csb_pack!(
        ROGUE_CR_PDS_BGRND0_BASE_pack,
        2,
        csb::ROGUE_CR_PDS_BGRND0_BASE {
            shader_addr: dev_addr(page as u64),
            texunicode_addr: dev_addr((page + PDS_ALIGN) as u64)
        }
    );
    assert_eq!(p.pds_pr_bgnd[0], dw64(bg0));
    /* SIZEINFO: 8 constants dwords -> 1 (16s), 3 DMA data dwords -> 1 (4s,
     * Mesa's aligned count, not the clear's 3), 1 temp -> 1 (4s) */
    let size = csb_pack!(
        ROGUE_CR_PDS_BGRND3_SIZEINFO_pack,
        2,
        csb::ROGUE_CR_PDS_BGRND3_SIZEINFO {
            usc_sharedsize: 1,
            pds_texturestatesize: 1,
            pds_tempsize: 1,
            ..Default::default()
        }
    );
    assert_eq!(p.pds_pr_bgnd[2], dw64(size));

    /* the load kick: the load shader's USC offset, its 6 temps, INSTANCE */
    let usc = heap_off_of(b.pr.load_fs.gpu) as u64;
    assert!(with_platform(|pl| pl.kick_usc_temps.contains(&(usc, 6)) && pl.kick_usc_rates.contains(&(usc, 0))));
    assert_eq!(rig.gpu_u32(b.pr.pds.gpu), usc as u32, "the fake kick program's first data dword");
    /* the DMA data: from the constants buffer, 8 dwords (not the clear's
     * count, not Mesa's byte count 32) */
    let c = b.pr.scratch[0].consts.gpu;
    assert_eq!(rig.gpu_u32(b.pr.pds.gpu + 2 * PDS_ALIGN as u64), c as u32);
    assert_eq!(rig.gpu_u32(b.pr.pds.gpu + 2 * PDS_ALIGN as u64 + 4), 8);

    /* the constants buffer: docs/notes/pvr-pr-spm-const.md section 6 */
    let a = s >> 2;
    let want = [
        0x0000_0fff,
        0x0002_2400,
        0,
        0,
        0xc000_2d84,
        0x0257_0c7c,
        0x0000_031f | ((a & 0xffff) << 16) as u32,
        0x1000_0000 | (a >> 16) as u32,
    ];
    let got: Vec<u32> = (0..8).map(|i| rig.gpu_u32(c + 4 * i)).collect();
    assert_eq!(got, want, "{got:08x?}");

    /* a second frame of the same size reuses the scratch and the programs */
    let allocs = with_platform(|pl| pl.allocations);
    let k2 = pr_frame(&rig, 1);
    assert_eq!(k2.frag_pr.spm_scratch_gpu, s);
    assert_eq!(k2.frag_pr.pds_pr_bgnd, p.pds_pr_bgnd);
    assert_eq!(with_platform(|pl| pl.allocations), allocs);
}

/// The scratch query counts zero, clear-colour and other dwords of the last
/// filled kick's scratch, after invalidating the CPU cache over it; it
/// refuses when no kick was filled (the option off) and when the scratch has
/// no CPU mapping, and submits nothing.
#[test]
fn pr_scratch_peek_counts_what_the_scratch_holds() {
    let rig = Rig::new();
    let clear = 0xff40_80ffu32;
    let peek = |clear: u32| {
        let mut r = PvrBackendPrScratch::default();
        // SAFETY: a local.
        let rc = unsafe { pvr_backend_pr_scratch_peek(clear, &mut r) };
        (rc, r)
    };
    pr_frame(&rig, 0);
    assert_eq!(peek(clear), (-ENOENT, PvrBackendPrScratch::default()), "the option off");

    let k = pr_frame(&rig, 1);
    let s = rig.b().pr.scratch[0];
    assert_eq!(s.mem.gpu, k.frag_pr.spm_scratch_gpu);
    let dwords = 800 * 600;
    /* the rig's allocations are not zeroed: the scratch reads as its fill */
    let fill = PvrBackendPrScratch { dwords, other: dwords, first_other_value: 0xa5a5_a5a5, ..Default::default() };
    assert_eq!(peek(clear), (0, fill));
    /* zeroed, as the board's OSALs hand it out */
    mem_write(&s.mem, 0, &vec![0u32; dwords as usize]);
    let fresh = PvrBackendPrScratch { dwords, zero: dwords, ..Default::default() };
    assert_eq!(peek(clear), (0, fresh));

    let write = |i: u32, v: u32| mem_write(&s.mem, 4 * i, &[v]);
    write(3, clear);
    write(4, clear);
    write(dwords - 1, clear);
    write(1000, 0x1111_1111);
    write(2000, 0x2222_2222);
    let want = PvrBackendPrScratch {
        dwords,
        zero: dwords - 5,
        clear: 3,
        other: 2,
        first_other_index: 1000,
        first_other_value: 0x1111_1111,
    };
    let kicks = rig.kicks().len();
    with_platform(|p| p.invalidated.clear());
    assert_eq!(peek(clear), (0, want));
    assert_eq!(with_platform(|p| p.invalidated.clone()), [(s.mem.cpu as usize, 1_920_000)]);
    assert_eq!(rig.kicks().len(), kicks, "nothing submitted");
    /* a clear colour of 0: those count as zero */
    let (rc, r) = peek(0);
    assert_eq!((rc, r.zero, r.clear, r.other, r.first_other_index), (0, dwords - 5, 0, 5, 3));
    // SAFETY: the null case.
    assert_eq!(unsafe { pvr_backend_pr_scratch_peek(clear, core::ptr::null_mut()) }, -EINVAL);

    /* a later kick with the option off fills nothing: the same scratch */
    pr_frame(&rig, 0);
    assert_eq!(peek(clear), (0, want));

    rig.b().pr.scratch[0].mem.cpu = core::ptr::null_mut();
    assert_eq!(peek(clear), (-EIO, PvrBackendPrScratch::default()), "no CPU mapping");
    rig.b().pr.scratch[0].mem.cpu = s.mem.cpu;

    /* a new back end has filled nothing */
    pvr_backend_shutdown();
    assert_eq!(peek(clear).0, -ENOENT);
}

/// Record a triangle into a `w` x `h` target of `fmt` at `samples` with the
/// partial-render option on; the frame stays open.
fn pr_open(rig: &Rig, (w, h, fmt, samples): (u32, u32, u8, u8)) {
    pvr_backend_set_option(PVR_BACKEND_OPT_PARTIAL_RENDER, 1);
    let mut d = rig.draw(3);
    (d.target_w, d.target_h, d.target_format, d.samples) = (w, h, fmt, samples);
    d.viewport = [0, 0, w as i32, h as i32];
    assert_eq!(draw(&d), 0);
}

/// [`pr_open`], flushed; its kick's frag_pr block.
fn pr_of(rig: &Rig, c: (u32, u32, u8, u8)) -> PvrRenderFragPr {
    pr_open(rig, c);
    assert_eq!(pvr_backend_flush(), 0);
    rig.kicks().last().expect("a kick").0.frag_pr
}

/// A `w` x `h` RGBA8 target at one sample.
fn rgba8(w: u32, h: u32) -> (u32, u32, u8, u8) {
    (w, h, GLES_SURF_RGBA8888, 1)
}

/// What the backend's scratches hold of the pool now.
fn pr_scratch_held(rig: &Rig) -> usize {
    rig.b().pr.scratch.iter().map(|s| s.mem.size + s.consts.size).sum()
}

/// The slot whose memory `p` names, after checking that everything the load
/// reads through it is this render's: the constants buffer's image words, the
/// DMA data that copies them, the background words and the PBE pair.
fn pr_check_slot(rig: &Rig, (w, h, fmt, samples): (u32, u32, u8, u8), p: &PvrRenderFragPr) -> usize {
    let what = format!("{w}x{h} fmt {fmt} x{samples}");
    assert!(!frag_pr_is_zero(p), "{what}: no partial-render state");
    let (dwords, s) = (if fmt == GLES_SURF_RGBA16F { 2 } else { 1 }, u32::from(samples));
    let pr = &rig.b().pr;
    let i = pr.scratch.iter().position(|x| x.mem.gpu == p.spm_scratch_gpu).expect("the block names a slot");
    let slot = pr.scratch[i];
    assert_eq!((slot.w, slot.h, slot.samples), (w, h, s), "{what}");
    assert_eq!(u64::from(p.spm_scratch_bytes), crate::pvr::spm::scratch_size(w, h, s, dwords, 0), "{what}");
    let live = with_platform(|pl| pl.allocs.get(&slot.mem.gpu).map(|a| a.size)).expect("a live allocation");
    assert!(live >= p.spm_scratch_bytes as usize, "{what}: {live} bytes hold the scratch");
    assert_eq!(platform_words(slot.consts.gpu, 8), pr_load_consts(w, h, s, dwords, slot.mem.gpu), "{what}");
    assert_eq!(platform_words(HEAP_PDS_BASE + u64::from(slot.dma_data_off), 2), [slot.consts.gpu as u32, 8], "{what}");
    assert_eq!(p.pds_pr_bgnd, pr_bgnd_words(pr, i), "{what}");
    let pbe = crate::pvr::spm::pbe_state(w, h, dwords, 0, s, slot.mem.gpu).unwrap();
    assert_eq!(p.pbe_word[0], [pbe.reg[0], pbe.reg[1]], "{what}");
    i
}

/// More combinations than slots, one after another and twice over: every
/// frame has partial-render state of its own size, samples and load shader,
/// and the scratches hold no more than the slots' worth of the largest one.
#[test]
fn pr_scratch_every_combination_gets_state_in_bounded_memory() {
    let rig = Rig::new();
    let combos = [
        rgba8(800, 600),
        rgba8(400, 300),
        rgba8(200, 150),
        rgba8(100, 75),
        (400, 300, GLES_SURF_RGBA16F, 1),
        (400, 300, GLES_SURF_RGBA8888, 4),
        rgba8(50, 37),
        rgba8(1024, 512),
    ];
    let largest = combos.iter().map(|&(w, h, f, s)| {
        let dwords = if f == GLES_SURF_RGBA16F { 2 } else { 1 };
        crate::pvr::spm::scratch_size(w, h, u32::from(s), dwords, 0) as usize
    });
    let bound = PR_SCRATCH_SLOTS * (largest.max().unwrap() + PR_CONSTS_BYTES);
    for _ in 0..2 {
        for c in combos {
            pr_check_slot(&rig, c, &pr_of(&rig, c));
            assert!(pr_scratch_held(&rig) <= bound, "{} of {bound} bytes", pr_scratch_held(&rig));
        }
    }
    assert_eq!(rig.b().pr.no_scratch, 0);
    pvr_backend_shutdown();
    assert_eq!(with_platform(|p| p.allocs.len()), 0, "every block back: {:?}", rig.logs());
}

/// Combinations that fit in the memory of the slots they take over allocate
/// nothing and free nothing, however many there are.
#[test]
fn pr_scratch_memory_does_not_grow_with_the_combinations() {
    let rig = Rig::new();
    for k in 0..PR_SCRATCH_SLOTS as u32 {
        pr_of(&rig, rgba8(256, 256 - k));
    }
    let seen = || (pr_scratch_held(&rig), with_platform(|p| (p.allocations, p.frees.len(), p.allocs.len())));
    let four = seen();
    for k in 0..20 {
        let c = rgba8(200 - 2 * k, 100 + k);
        pr_check_slot(&rig, c, &pr_of(&rig, c));
        assert_eq!(seen(), four, "combination {k}");
    }
}

/// The slot taken over is the least recently used one, by its last kick: a
/// combination drawn again moves to the back.
#[test]
fn pr_scratch_reuses_the_least_recently_used_slot() {
    let rig = Rig::new();
    let c: Vec<_> = (0..6).map(|k| rgba8(128, 128 - k)).collect();
    let slots: Vec<usize> = c[..4].iter().map(|&c| pr_check_slot(&rig, c, &pr_of(&rig, c))).collect();
    assert_eq!(slots, [0, 1, 2, 3]);
    assert_eq!(pr_check_slot(&rig, c[0], &pr_of(&rig, c[0])), 0, "found again");
    assert_eq!(pr_check_slot(&rig, c[4], &pr_of(&rig, c[4])), 1);
    assert_eq!(pr_check_slot(&rig, c[5], &pr_of(&rig, c[5])), 2);
    assert_eq!(pr_check_slot(&rig, c[0], &pr_of(&rig, c[0])), 0, "still there");
}

/// A slot whose last kick has not completed is not taken over: another one
/// that is idle is, and with none the frame has no partial-render state, waits
/// for nothing and leaves every slot as it was.
#[test]
fn pr_scratch_with_an_unfinished_kick_is_not_reused() {
    let rig = Rig::new();
    let c: Vec<_> = (0..7).map(|k| rgba8(128, 128 - k)).collect();
    with_platform(|p| p.hold_completion = true);
    for &c in &c[..4] {
        pr_of(&rig, c); /* kicks 1..4, slots 0..3 */
    }
    pr_of(&rig, c[0]); /* kick 5: slot 0 is in flight again */
    /* what the GPU has completed when the open frame is flushed: set after
     * the draw, whose wait for a free frame set completes older kicks */
    let flush_at = |c, done: i64| {
        pr_open(&rig, c);
        with_platform(|p| {
            p.completed_to = done;
            p.waits.clear();
        });
        assert_eq!(pvr_backend_flush(), 0);
        assert_eq!(with_platform(|p| p.waits.clone()), [0i64; 0], "nothing waited for");
        rig.kicks().last().unwrap().0.frag_pr
    };
    /* the bytes a kick in flight reads through each slot */
    let state = |i: usize| {
        let s = rig.b().pr.scratch[i];
        let dma = platform_words(HEAP_PDS_BASE + u64::from(s.dma_data_off), 4);
        let mem = platform_words(s.mem.gpu, (s.bytes / 4) as u32);
        (s.mem.gpu, s.h, s.fence, platform_words(s.consts.gpu, 8), dma, mem)
    };
    let all = || (0..PR_SCRATCH_SLOTS).map(state).collect::<Vec<_>>();

    /* none completed (a wait that timed out leaves it so) */
    let before = all();
    let allocs = with_platform(|p| (p.allocations, p.frees.len()));
    assert!(frag_pr_is_zero(&flush_at(c[4], 0)), "every slot has a kick in flight");
    assert_eq!(rig.b().pr.no_scratch, 1);
    assert_eq!(all(), before);
    assert_eq!(with_platform(|p| (p.allocations, p.frees.len())), allocs);

    /* kick 1 completed, but slot 0's newest kick is 5: still none */
    assert!(frag_pr_is_zero(&flush_at(c[4], 1)));
    assert_eq!(all(), before);

    /* kick 2 completed: slot 1, and only it */
    let p = flush_at(c[5], 2);
    assert_eq!(pr_check_slot(&rig, c[5], &p), 1);
    let after = all();
    for i in [0, 2, 3] {
        assert_eq!(after[i], before[i], "slot {i} is in flight");
    }
    /* and slot 1 is in flight now */
    assert!(frag_pr_is_zero(&flush_at(c[6], 2)));
    assert_eq!(all(), after);
}

/// The scratch query after a slot was taken over reads the new combination's
/// scratch: its size, and all zero as a fresh one, not the old contents.
/// After a takeover that got no memory it has nothing to read when the last
/// filled kick's scratch was the one given up.
#[test]
fn pr_scratch_peek_after_a_slot_was_reused() {
    let rig = Rig::new();
    let peek = || {
        let mut r = PvrBackendPrScratch::default();
        // SAFETY: a local.
        let rc = unsafe { pvr_backend_pr_scratch_peek(0, &mut r) };
        (rc, r)
    };
    let zeros = |dwords| (0, PvrBackendPrScratch { dwords, zero: dwords, ..Default::default() });
    for k in 0..4 {
        pr_of(&rig, rgba8(128, 128 - k));
    }
    assert_eq!(peek().1.other, 128 * 125, "the rig fills an allocation");
    /* in place: slot 0's memory, less of it */
    let kept = rig.b().pr.scratch[0].mem;
    let flushed = with_platform(|p| p.flushed_bytes);
    pr_of(&rig, rgba8(64, 32));
    assert_eq!(rig.b().pr.scratch[0].mem.gpu, kept.gpu);
    assert_eq!(peek(), zeros(64 * 32));
    assert!(with_platform(|p| p.flushed_bytes) - flushed >= 64 * 32 * 4, "the zeros are cleaned to memory");

    /* larger than slot 1's memory, and no memory: that slot is empty, the
     * last filled kick's scratch is still there */
    pr_open(&rig, rgba8(256, 256));
    with_platform(|p| p.fail_alloc_in = 1);
    assert_eq!(pvr_backend_flush(), 0);
    assert!(frag_pr_is_zero(&rig.kicks().last().unwrap().0.frag_pr));
    assert_eq!((rig.b().pr.scratch[1].bytes, rig.b().pr.no_scratch), (0, 1));
    assert_eq!(peek(), zeros(64 * 32));
    /* the next frame of the size takes the empty slot */
    let p = pr_of(&rig, rgba8(256, 256));
    assert_eq!(pr_check_slot(&rig, rgba8(256, 256), &p), 1);

    /* the last filled one is given up itself: nothing to read, no stale slot */
    rig.b().pr.scratch[1].fence = 0;
    pr_open(&rig, rgba8(512, 512));
    with_platform(|p| p.fail_alloc_in = 1);
    assert_eq!(pvr_backend_flush(), 0);
    assert_eq!(peek(), (-ENOENT, PvrBackendPrScratch::default()));
    pvr_backend_shutdown();
    assert_eq!(with_platform(|p| p.allocs.len()), 0, "every block back: {:?}", rig.logs());
}

/// The partial render's blocks are claimed by the owner lines and given
/// back at shutdown.
#[test]
fn pr_resources_are_owned_and_given_back() {
    let rig = Rig::new();
    pr_frame(&rig, 1);
    let _ = rig.logs();
    let kib = pvr_backend_pool_owners();
    let live: usize = with_platform(|p| p.allocs.values().map(|a| a.size.div_ceil(4096) * 4096).sum());
    assert_eq!(kib as usize * 1024, live, "{:?}", rig.logs());
    pvr_backend_shutdown();
    assert_eq!(with_platform(|p| p.allocs.len()), 0, "every block back: {:?}", rig.logs());
    assert!(!rig.b().pr.tried);
}

/// The load shader's table entry is the generator's output: the words of
/// tools/pco_shc/spm_load/spm_load.hex, the counts of its meta file, and
/// (with the online compiler's decoder) a program that decodes group by
/// group to its last byte.
#[test]
fn spm_load_blob_matches_its_generator() {
    let hex = include_str!("../../tools/pco_shc/spm_load/spm_load.hex");
    let words: Vec<u32> = hex
        .lines()
        .filter(|l| !l.starts_with('#'))
        .flat_map(|l| l.split_whitespace())
        .map(|w| u32::from_str_radix(w.trim_start_matches("0x"), 16).unwrap())
        .collect();
    assert_eq!(words, SPM_LOAD_USC);
    let meta = include_str!("../../tools/pco_shc/spm_load/spm_load.meta.txt");
    let one = |k: &str| -> u32 {
        let v = meta.lines().find_map(|l| l.strip_prefix(k).and_then(|r| r.strip_prefix(' ')));
        v.unwrap_or_else(|| panic!("the meta file has {k}")).trim().parse().unwrap()
    };
    assert_eq!(one("usc_dwords") as usize, SPM_LOAD_USC.len());
    assert_eq!(one("usc_bytes"), 200);
    assert_eq!(one("entry_offset"), SPM_LOAD_ENTRY);
    assert_eq!(one("temps"), SPM_LOAD_TEMPS);
    assert_eq!(one("consts_dwords"), SPM_LOAD_CONSTS_DWORDS);
    #[cfg(feature = "shaderc-online")]
    {
        use crate::shaderc::online::powervr::decode::decode_group;
        let bytes: Vec<u8> = SPM_LOAD_USC.iter().flat_map(|w| w.to_le_bytes()).collect();
        let mut off = SPM_LOAD_ENTRY as usize;
        let mut groups = 0;
        while off < bytes.len() {
            let g = decode_group(&bytes, off).unwrap_or_else(|e| panic!("the group at {off} does not decode: {e:?}"));
            off += g.total;
            groups += 1;
        }
        assert_eq!(off, 200, "{groups} groups end at the last byte");
    }
}

/// The two further load shaders' table entries are the generator's output
/// too: tools/pco_shc/spm_load_2dw and spm_load_msaa4, words, counts and
/// sample shading, decoded group by group to the last byte.
#[test]
fn spm_load_variant_blobs_match_their_generator() {
    for (load, hex, meta, bytes) in [
        (
            SpmLoad::TwoDwords,
            include_str!("../../tools/pco_shc/spm_load_2dw/spm_load.hex"),
            include_str!("../../tools/pco_shc/spm_load_2dw/spm_load.meta.txt"),
            208,
        ),
        (
            SpmLoad::OneDwordMsaa4,
            include_str!("../../tools/pco_shc/spm_load_msaa4/spm_load.hex"),
            include_str!("../../tools/pco_shc/spm_load_msaa4/spm_load.meta.txt"),
            232,
        ),
    ] {
        let (usc, entry, temps, rate) = spm_load_blob(load);
        let words: Vec<u32> = hex
            .lines()
            .filter(|l| !l.starts_with('#'))
            .flat_map(|l| l.split_whitespace())
            .map(|w| u32::from_str_radix(w.trim_start_matches("0x"), 16).unwrap())
            .collect();
        assert_eq!(words, usc, "{load:?}");
        let line = |k: &str| -> &str {
            let v = meta.lines().find_map(|l| l.strip_prefix(k).and_then(|r| r.strip_prefix(' ')));
            v.unwrap_or_else(|| panic!("{load:?}: the meta file has {k}")).trim()
        };
        let one = |k: &str| -> u32 { line(k).parse().unwrap() };
        let props = format!(
            "output_reg_count={} tile_buffer_count=0 is_multisampled={}",
            load.output_dwords(),
            u32::from(load.samples() > 1)
        );
        assert_eq!(line("props"), props, "{load:?}");
        assert_eq!(one("usc_dwords") as usize, usc.len());
        assert_eq!(one("usc_bytes"), bytes);
        assert_eq!(one("entry_offset"), entry);
        assert_eq!(one("temps"), temps);
        assert_eq!(one("consts_dwords"), SPM_LOAD_CONSTS_DWORDS);
        let shading = line("uses").split_whitespace().any(|f| f == "sample_shading=1");
        assert_eq!(rate, if shading { PDS_DOUTU_SAMPLE_RATE_FULL } else { PDS_DOUTU_SAMPLE_RATE_INSTANCE });
        #[cfg(feature = "shaderc-online")]
        {
            use crate::shaderc::online::powervr::decode::decode_group;
            let b: Vec<u8> = usc.iter().flat_map(|w| w.to_le_bytes()).collect();
            let mut off = entry as usize;
            while off < b.len() {
                let g = decode_group(&b, off).unwrap_or_else(|e| panic!("{load:?}: the group at {off}: {e:?}"));
                off += g.total;
            }
            assert_eq!(off, bytes as usize, "{load:?}: the groups end at the last byte");
        }
    }
    assert_eq!(spm_load_blob(SpmLoad::OneDword).0, &SPM_LOAD_USC[..]);
}

/// `ds_sample0`'s layout as the row resolves take it: the row stride (the
/// ZLS-tile-aligned width, times 4 at 4x: 4 words a pixel, the board's
/// layout), the 4x / 2x / 1x steps, the word
/// count, and `None` (-EINVAL in the resolves) one byte short of it. With
/// `crate::msaa_hw::pvr::ds_sample0_word` naming the same word for the last
/// pixel, the rows read what the per-texel `at(x, y)` read.
#[test]
fn ds_sample0_gives_the_row_layout_the_resolves_read() {
    for (samples, sx, sy) in [(1, 1, 1), (2, 1, 2), (4, 4, 1)] {
        let (w, h) = (33u32, 5u32);
        let bytes = ds_bytes(w, h, samples).unwrap();
        let s = DsBuf { w, h, samples, mem: OsalGpuMem { size: bytes, ..OsalGpuMem::ZERO }, ..DsBuf::ZERO };
        let l = ds_sample0(&s).unwrap();
        assert_eq!(l, DsSample0 { n: bytes / 4, row: 64 * sx, sx, sy }, "{samples} samples");
        let last = (h as usize - 1) * l.sy * l.row + (w as usize - 1) * l.sx;
        assert_eq!(last as u64, crate::msaa_hw::pvr::ds_sample0_word(w, samples, w - 1, h - 1), "{samples} samples");
        assert!(last < l.n);
        let short = DsBuf { mem: OsalGpuMem { size: bytes - 1, ..OsalGpuMem::ZERO }, ..s };
        assert!(ds_sample0(&short).is_none(), "{samples} samples");
    }
}

/// `ds_dst_rows` covers `h` rows of `pitch` less the last row's padding, and
/// nothing when `h` is 0 (the pointer then is never read).
#[test]
fn ds_dst_rows_ends_at_the_last_rows_width() {
    let mut buf = [0f32; 3 * 8];
    // SAFETY: `buf` holds 3 rows of 8.
    unsafe {
        assert_eq!(ds_dst_rows(buf.as_mut_ptr(), 5, 3, 8).len(), 2 * 8 + 5);
        assert_eq!(ds_dst_rows(buf.as_mut_ptr(), 8, 3, 8).len(), 3 * 8);
        assert_eq!(ds_dst_rows(buf.as_mut_ptr(), 5, 0, 8).len(), 0);
        assert_eq!(ds_dst_rows(buf.as_mut_ptr(), 0, 1, 0).len(), 0);
    }
}
