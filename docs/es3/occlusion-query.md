<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# ES 3.0 occlusion queries: design for PowerVR, V3D 4.2 and GC7000UL

Design for occlusion-query (open: #1236), written
2026-10-08 (`d3037128`) and built on all three back ends (section 2 says
where). Everything in it was proven on the host first; the Pi 4 has since
run gl_test 196 `occl` (section 8): the first run read 0 for every query
(the 64-byte counter stride, fixed in `9b1ce2ff` to one 1024-byte group a
handle, the storage row of section 3.1), and the rerun from the origin/main
build `67b27e26` passed, `gl_test: case 196 occl: PASS`
(`tools/cts/log/2026-11-pi4-gltest/`, `6ddba20c`). The AM62P and the
i.MX8MP have not run it. Every other hardware statement is either a Mesa
citation or marked **[unverified]**.

Scope: `GL_ANY_SAMPLES_PASSED` and `GL_ANY_SAMPLES_PASSED_CONSERVATIVE`
(`glBeginQuery`, `glEndQuery`, `glGetQueryiv`, `glGetQueryObjectuiv`,
`glIsQuery`, `glDeleteQueries`). `GL_TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN`
shares the query objects but belongs to transform feedback (`tf-api`, built
in `16ac8641`; `tf-capture`, built in `896ca724`, merged in `c4dce9125`;
`docs/es3/transform-feedback.md`).

dEQP-GLES3 `functional.occlusion_query.*` fails all 62 cases on the AM62P
(`381b0f09e:tools/cts/RESULTS.md:1476`); `negative_api` loses 4 more cases to the same
stub (`381b0f09e:tools/cts/RESULTS.md:873`).

## 0. Sources and citation conventions

| tag | tree |
|---|---|
| `mesa:` | `<mesa-26.2.1-caps>/src/` (Mesa 26.2.1, sparse: it holds the files cited here) |
| `tp:` | `third_party/mesa-26.2.1/src/` in the repository (headers, `csbgen`, `broadcom/cle`; no gallium drivers, no `pvr_query.c`) |
| `cts:` | `<VK-GL-CTS>/modules/gles3/functional/` |
| none | this repository |

`<mesa-26.2.1-src>` is an **empty directory** on the review host
(2026-10-08). The gallium and `imagination/vulkan` files are only in
`mesa-26.2.1-caps`. The etnaviv register offsets
(`VIVS_GL_OCCLUSION_QUERY_ADDR/CONTROL`) are in the vendored rnndb header
`driver/src/vivante/hw/state.xml.h`: see 3.3.

## 1. What the tests need

`es3fOcclusionQueryTests.cpp` (all 62 cases are one class, `OcclusionQueryCase`):

1. `glClear` colour+depth+stencil (`cts:216-219`); optional occluders
   (depth-writing draws `:254-259`, a depth clear under a scissor box
   `:276-281`, stencil-writing draws `:297-302`, a stencil clear under a
   scissor `:319-325`), **before** the query.
2. `glGenQueries`, `glBeginQuery(mode)` (`:351-352`).
3. Target draws with `GL_DEPTH_TEST` and `GL_STENCIL_TEST` (EQUAL 0) on and
   optionally `GL_SCISSOR_TEST` (`:354-372`). Client-side vertex arrays.
4. `glEndQuery`, **`glFinish()`** (`:374-375`), then
   `GL_QUERY_RESULT_AVAILABLE` must be true (`:383-386`), then
   `GL_QUERY_RESULT` read as a boolean (`:392-393`).
5. `glReadPixels` and compare: for `GL_ANY_SAMPLES_PASSED` the answer must
   **equal** "some pixel is red"; for the conservative target a false
   positive is allowed (`:429-436`).

So the result must be exact for `ANY_SAMPLES_PASSED`: the counter has to see
the depth, stencil and scissor tests, it must not see the clears, and it
must see the result of draws that were recorded before `glEnd`/`glFinish`.
`es3fNegativeFragmentApiTests.cpp:305-380` and
`es3fNegativeStateApiTests.cpp:1015-1050, 1240-1262` pin the API errors
(section 5). `es3fLifetimeTests.cpp:195-215` calls `glBeginQuery(ANY_SAMPLES_PASSED)`
as its "bind" and `glEndQuery` as "unbind".

## 2. Where it is built

* GL core, `src/gl/es3.rs` (queries section): the state machine of section 5,
  one back-end handle per (context, name) (`index * 32 + name`, below
  `GLES_QUERY_HANDLES` = 64), the per-handle kick that outlives the name
  (`HANDLE_KICK`), and the result read of section 4.4. `src/gl/draw.rs`
  `build_common` sets `GlesDraw::occlusion_query`. Tests:
  `gl::es3::tests::occlusion` on `testutil`'s `MOCK_BACKEND_QUERIES`.
* Contract: `src/core/backend.rs` / `src/backend.h` (`GlesDraw::occlusion_query`,
  `YakoglBackend::query_begin / query_end / query_result`).
* V3D: `src/v3d/backend.rs` (`v3d_query_*`, `oq_addr`),
  `driver/src/v3d/v3d_job.c` (the FIXED group); tests
  `src/v3d/backend_tests.rs`, `tools/v3d/job_check.c` part 19.
* GC7000UL: `src/vivante/backend.rs` (`oq_arm`, `oq_suspend`,
  `gc_query_*`); tests `src/vivante/backend_tests.rs`.
* PowerVR: `src/pvr/backend.rs` (`vis_*`, `pvr_backend_query_*`, the pass
  type in `record_draw`), `driver/src/pvr_vdm_ppp_gen.c` (ISPCTL),
  `driver/src/pvr_render.h` / `driver/rust/src/gpu/pvr/render.rs`
  (`isp_oclqry_base`, CMD3D dwords 22-23); tests
  `src/pvr/backend_tests.rs`, `tools/pvr/vdm_field_check.c`.
* Board test: `driver/tools/pvrlab/gl_test.c` case 196 `occl`.

The ES 2.0 report refuses every query target exactly as before
(`es2_report_refuses_occlusion_on_a_counting_backend`), and with no query
active every back end emits the words it emitted before (section 6).

## 3. Per-GPU design

All three share the same GL-core shape (section 4): the GL core tells the
back end, **per draw**, which query counts it (`GlesDraw::occlusion_query`,
0 = none); the back end owns the counter storage; the GL core learns
completion through the existing kick-id machinery. The per-GPU part is what
a counted draw emits and how the counter is read.

### 3.1 V3D 4.2 (Pi 4): the BCL packet `OCCLUSION_QUERY_COUNTER`

**Mesa.**

* Hardware model, `mesa:gallium/drivers/v3d/v3d_query_pipe.c:27-30`: "native
  support for occlusion queries, with the query result being loaded and
  stored by the TLB unit... jobs that need to be tracking queries are
  bracketed by the start and end of counting, even across FBO transitions".
* Begin: allocate a 4096-byte BO, write 0 to its first dword, make it
  `current_oq`, set `V3D_DIRTY_OQ` (`v3d_query_pipe.c:91-101`; flag
  `v3d_context.h:94`, field `:711`, `active_queries` `:679`). The same BO is
  kept for the whole query, however many jobs it spans; no per-job summing
  (`:231-233` has "XXX: Sum up per-core values"). So the TLB **adds** the
  job's count to the dword at the address at the end of each job
  [inference from that reuse; V3D 4.2 has one core].
* End: `current_oq = NULL`, `V3D_DIRTY_OQ` (`:156-161`).
* The packet: `tp:broadcom/cle/v3d_packet.xml:822-824` (code 92, one field
  `address`, 32 bits); packed form 5 bytes, `V3D42_OCCLUSION_QUERY_COUNTER_pack`
  at `driver/src/v3d/generated/v3d_packet_v42_pack.h:2753-2790`.
* Emission: in the **binner** list, as state, when `V3D_DIRTY_OQ`
  (`mesa:gallium/drivers/v3d/v3dx_emit.c:720-726`; the address is written
  only when `active_queries && current_oq`, otherwise a zero-address packet
  is the "disable"). It is also emitted at job start with a zero address
  "to disable any leftover OQ state from another job"
  (`v3dx_draw.c:107-108`). `v3d_job.c:436` sets `dirty = ~0` when switching
  jobs, so every new job re-emits the packet. There is no RCL packet: the
  counter is a binner-state entry that rides in the tile lists.
* Pipeline interaction: with discard and an active query Mesa turns early-Z
  off, `v3d_program.c:628-631` (`!(v3d->active_queries && v3d->current_oq)`).
  yakogl already runs with early Z off in the RCL
  (`driver/src/v3d/v3d_job.c:1029-1031`), so nothing to add.
* Clears/blits while a query is active: `v3d_set_active_query_state(false)`
  (`v3d_query.c:132-139`) clears the packet around internal draws.
* Result: `v3d_flush_jobs_using_bo` submits any open job that references the
  BO (`v3d_job.c:157-167`), `v3d_bo_wait` (`v3d_query_pipe.c:204-222`), read
  the first dword (`:232-233`); `OCCLUSION_COUNTER` = u64 of it,
  `OCCLUSION_PREDICATE[_CONSERVATIVE]` = `!= 0` (`:243-249`).
  `PIPE_QUERY_OCCLUSION_PREDICATE_CONSERVATIVE` is the same code path.

**yakogl today.** The C job builder already writes the packet, always
zero: `driver/src/v3d/v3d_job.c:167-168` (job start, right before
`START_TILE_BINNING`), `:556-566` (the per-draw "fixed" group, with
`TRANSFORM_FEEDBACK_SPECS` and `SAMPLE_STATE`, packet-skip group
`V3D_PACK_FIXED`, `v3d_job.h:278`), `driver/src/v3d/v3d_frame.c:100-101,
503-504` (the clear-quad frame). The comment at `v3d_job.c:557` even cites
`v3dx_emit.c:720-726`.

A draw becomes a job like this: `v3d_draw` (`src/v3d/backend.rs:4199`) ->
`draw_call` (`:4247`) -> `state::job_state(d)` (`src/v3d/state.rs:396`,
the C `struct v3d_job_state`, `driver/src/v3d/v3d_job.h:102`, mirrored by
`V3dJobState`, `src/v3d/ffi.rs:271`) -> `draw_in_job` (`:3881`, opens a job
with `begin_job` `:1529` if none) -> `record` (`:2418`) ->
`record_arrays_and_draw` -> C `v3d_job_draw` (`v3d_job.c:783`) ->
`emit_state` (`:459`). The job is closed by `flush_job` (`:1659`: builds
the RCL) and run by `submit_job` (`:2000`: `cache_flush` of the lists,
`V3dKick`, `src/v3d/kick.rs:20-34`). One job = one kick; `g.kicks`
increments per submit; `v3d_kick_id()` is "the kick being recorded"
(`:4527`), `v3d_kick_pending` (`:4540`), `v3d_wait_kick` (`:4452`).

**Changes.**

| where | change |
|---|---|
| back end storage | `V3dState::oq`: one 64 KiB GPU buffer from `osal::gpu_alloc` (page-aligned, refused if not 1024-aligned), allocated by the first `v3d_query_begin` (no query, no allocation), mapped. Handle `h` (1..64) owns the dword at `h * 1024`: counter 0 of a 1024-byte counter group of its own. The TLB's counters are 4-byte words in groups of 16, each group 1024-byte aligned (`mesa:broadcom/vulkan/v3dv_query.c:285-287`, offsets `group * 1024 + index * 4` at `:347-348`; gallium's counter is a fresh BO's offset 0, `v3d_query_pipe.c:95-99`). The first build used a 64-byte stride: every handle but 16, 32 and 48 named word 16 or more of group 0, no counter, and the Pi 4 read 0 for every query (gl_test 196 on `cd738b1a`). One handle per group also keeps the CPU's zeroing and reading off any line or group the GPU adds into for another handle. |
| `driver/src/v3d/v3d_job.h:102` `struct v3d_job_state` + `src/v3d/ffi.rs:271` `V3dJobState` | new field `oq_addr: u32` (0 = none). `static_assert` the layout the way the other mirrors do. |
| `src/v3d/backend.rs` `draw_call` | sets `oq_addr` on the draw's `job_state` from `GlesDraw::occlusion_query` (`oq.gpu + h*1024`, 0 for none); the clear quad is built from its own `GlesDraw` (`state::clear_quad_draw`) and carries 0. |
| `driver/src/v3d/v3d_job.c:556-566` | `PACK(V3D_PACK_FIXED, 3, mask, st->oq_addr)`: **the address joins the key**, or the packet-skip cache would not re-emit it when it changes. `OCCLUSION_QUERY_COUNTER` gets `oq.address = cl_address(...)` when non-zero. The job-start packet (`:168`) stays zero. |
| BCL relocation | the C builder emits GPU addresses directly (`cl_address`); no BO list exists. The arena is allocated once and lives as long as the context, so no per-job pinning. |
| `src/v3d/backend.rs` | `v3d_query_begin(h)`: if the job in flight/open is using `h` (it is not: Begin zeroes a fresh handle) write 0 to the dword, `cache_flush` the line. `v3d_query_result(h)`: `osal::cache_invd` (`src/core/osal/mod.rs:454`) then read the dword. Both are new `YakoglBackend` entries. |
| a counted draw into an open job | nothing special; later jobs of the same query re-emit the packet via `PACK` (the first draw of every job writes every group: `pack_group` "not written yet in this job"). |

**Availability.** `GL_QUERY_RESULT_AVAILABLE` = `!kick_pending(end_kick)`
(section 4.4). The count is added by the TLB at the end of the job, which
the OSAL has waited for when `v3d_wait_kick` returns.

**Risks.** (a) The accumulate-into-memory behaviour is inferred from Mesa;
the host cannot check it (`tests/v3d_sim_mesa.rs` simulates QPU code, not the
tile lists). The first board test is two jobs on one query summing.
(b) MSAA: a 4x job counts samples, so a 4x target's count can be up to 4x a
pixel count; fine for the boolean query. (c) The V3D tile lister counts
samples that **pass** the TLB depth/stencil test; scissor is applied by the
clip window, as in Mesa; both are in the dEQP cases.

### 3.2 PowerVR BXS-4-64 (AM62P): ISP visibility test

**Mesa (Vulkan `pvr`; there is no gallium driver for this GPU).**

* Per-object enable in the PPP state: `TA_STATE_ISPCTL` bit 15 `vistest`,
  bit 14 `visbool`, bits 0..13 `visreg`
  (`tp:imagination/csbgen/rogue/ppp.xml:131-143`, `vistest` at `:140`).
  `pvr_setup_isp_faces_and_control` sets `ispctl.vistest = true; ispctl.visreg
  = state.vis_reg` for every draw while `vis_test_enabled` and not
  rasterizer-discard (`mesa:imagination/vulkan/pvr_arch_cmd_buffer.c:6878-6881`);
  the ISP control is re-emitted when `state->dirty.vis_test` changes
  (`:7942, :7983`, cleared `:8428`). `visbool` is never set by Mesa.
* Begin/End: `pvr_arch_cmd_query.c:164-218` (state `vis_test_enabled`,
  `vis_reg = query`, `dirty.vis_test`; the query index is also appended to
  `query_indices`, one entry per view), `:220-231` (End just clears the
  flag). One query at a time (`:176-177`, "can't be nested"). A query that
  spans two pools ends the render and starts another that **loads** the
  colour back (`:179-204`).
* Per sub-command: `sub_cmd->job.get_vis_results = state->vis_test_enabled`
  (`pvr_arch_cmd_buffer.c:8297`) and `:2747-2748` (a render opened during a
  query inherits the pool).
* Kick: the frag stream carries `CR_ISP_OCLQRY_BASE` = the pool's result
  buffer address, or invalid when no pool
  (`pvr_arch_job_render.c:942-957`; register `tp:...rogue/cr.xml:589-591`:
  address bits 4..39, **16-byte aligned**, `ROGUE_OQUERY_ALIGN` =
  16, `tp:imagination/include/hwdef/rogue_hw_defs.h:51`); for
  multicore parts `isp_oclqry_stride` (`pvr_arch_job_render.c:1243-1246`
  is a `finishme` for `core_count > 1`; fw struct
  `winsys/pvrsrvkm/fw-api/pvr_rogue_fwif.h:276, :287`). The submit flag
  `GETVISRESULTS` = `0x20` ("the firmware collects the visibility
  results", `pvr_rogue_fwif.h:53-56`; set in
  `winsys/pvrsrvkm/pvr_arch_srv_job_render.c:750-751`, and as
  `DRM_PVR_SUBMIT_JOB_FRAG_CMD_GET_VIS_RESULTS` in
  `winsys/powervr/pvr_drm_job_render.c:454-455`).
* Storage: the result buffer comes from a dedicated **vis-test heap**
  (`pvr_query.c:82-91`, `pvr_arch_device.c:62, 771-774`: 128 KiB suballocator on
  `heaps.vis_test_heap`; `winsys/powervr/pvr_drm.c:384, 519`;
  `winsys/pvrsrvkm/pvr_srv.c:219-326`). One dword per query index, per core:
  `result_stride = ALIGN(queryCount*4, 16)`, `alloc = stride * core_count`
  (`pvr_query.c:56, 78, 85`). Availability is a separate array in the
  general heap (`:95-99`, read by `pvr_query_is_available` `:138-144`) which
  Mesa writes with a compute program after the render
  (`pvr_arch_cmd_buffer.c:2540-2570`).
* Precision: Mesa advertises `occlusionQueryPrecise = false`
  (`pvr_physical_device.c:256`): the hardware gives a non-exact count,
  which is exactly enough for the boolean targets.

**yakogl today.** A draw -> `pvr_backend_draw` (`src/pvr/backend.rs:3891`)
-> `draw_one` (`:3984`) -> `draw_chunked` -> `draw_part` -> `record_draw`
(`:4568`), which builds **one PPP state block per draw** through
`pvr_ppp_build_block` (`:5227-5262, :5547-5553`, C
`driver/src/pvr_vdm_ppp_gen.c`, whose `TA_STATE_ISPCTL` is packed at
`:311-321` with no vistest). Draws accumulate in one frame; `frame_ends_here`
(`:3856`) decides when a different target, a clear, etc. ends it; `flush`
(`:5779`) fills the kick (`:6025-6149`, `isp_ctl` `:6139`) and submits it
(`:6255`, `PvrRenderKick` of 208 bytes,
`driver/src/pvr_render.h:96-131`, asserted at `driver/src/pvr_render.c:700-707`
and `driver/rust/src/gpu/pvr/render.rs:138-139`). The firmware command is
built in `driver/rust/src/gpu/pvr/render.rs:1270-1306`: dwords 18-19 scissor
base, 20-21 dbias base, **22-23 are the OCLQRY base and are never written**,
24+ zls; dword 76 is `cmd_flags` (copied from `frag.cmd_flags`). Kick ids:
`pvr_backend_kick_id` = last fence + 1 (`:6436`), `pvr_backend_kick_pending`
= `id > completed_fence` (`:6588`). The vis-test heap does not exist in the
driver: `enum pvr_render_heap` has GENERAL, PDS, USC only
(`driver/src/pvr_render.h:48-52`).

**Changes.**

| where | change |
|---|---|
| `driver/src/pvr_vdm_ppp_gen.{h,c}` `struct pvr_ppp_state` + `src/pvr/ffi.rs:154` `PvrPppState` + `src/pvr/ffi_layout_check.c` | `vis_test: i32`, `vis_reg: u32` (< 16384, 14 bits). Pack `c.vistest`/`c.visreg` in the `TA_STATE_ISPCTL` at `:311-321`. Extend the C generator's own test and the layout assertions. |
| `src/pvr/backend.rs` `record_draw` | `st.vis_test = 1; st.vis_reg = d.occlusion_query` (the handle) for a counted draw, and the frame notes the handle (`vis_frame`). Clear/load quads (`record_frame_quad`, `record_clear_quad`) are built from their own `GlesDraw` and never set it. |
| `PvrRenderFragRegs` (C `driver/src/pvr_render.h`, Rust `src/core/osal_render.rs`, `src/abi_layout.rs`, `src/abi_layout_check.c`, `driver/rust/src/gpu/pvr/render.rs`, `tools/hostharness/rec.c`) | new `isp_oclqry_base: u64`, appended **after** `cmd_flags` (offset 208; struct size 216) so no existing offset moves; the `BUILD_ASSERT`s are updated. `render.rs:1284-1291`: `lohi(&mut dk, 22, f.isp_oclqry_base)`. |
| `src/pvr/backend.rs` `flush` | `kick.frag.isp_oclqry_base` = the kick's result area (packed with csbgen's `ROGUE_CR_ISP_OCLQRY_BASE_pack`, added to `yakogl-tools csbgen-bindings`) and `cmd_flags |= FRAG_FLAGS_GETVISRESULTS (0x20)` when the frame has any counted draw; both 0 otherwise. |
| heap | Mesa allocates from a dedicated vis-test heap. Built: 2 KiB from the general heap (`alloc_mapped(HEAP_GENERAL_BASE)`, 16-byte aligned), allocated by the first `query_begin`. Whether the ISP/firmware accept a base there is unknown **[unverified]**; if the board shows they do not, add `PVR_RENDER_HEAP_VIS_TEST` to the driver (the DRM/KM heap exists in Mesa's winsys: `pvr_srv.c:219-326`). |
| result areas | see "accumulation" below. |

**Accumulation: one result area per kick (as built).** Mesa uses one
`visreg` for the whole query, also across the extra renders it creates
(`pvr_arch_cmd_query.c:181-204`), and never sums on the CPU, so the
firmware/ISP either adds into the dword or Mesa relies on it. I cannot
tell which **[unverified]**. The design does not depend on it: `visreg` is
the query's handle, and every kick with a counted draw names **its own**
result area as `ISP_OCLQRY_BASE` (8 areas of 64 dwords, zeroed by the CPU
before the submit). Once a kick has completed (`completed_fence`), its
area's dwords are added to the handles' CPU sums (`vis_fold`) and the area
is free; a kick that finds all 8 in flight waits for the oldest. Either
ISP behaviour (add or overwrite) gives the kick's own count.
`query_begin` folds the completed areas and resets the handle's sum;
`query_result` folds and returns it.

**TBDR ordering hazard (the main PowerVR risk).** The ISP resolves
hidden surfaces per tile and the back end deliberately makes depth-writing
opaque draws `PASSTYPE_OPAQUE` so that "front geometry submitted before back
geometry in the same kick still wins" (`src/pvr/backend.rs:5240-5260`). The
visibility test counts what survives the ISP's depth test, so:

1. An occluder **recorded after** `glEndQuery` in the same kick would hide
   a target recorded inside the query: the count would be 0 although GL
   says the target was visible at the time. Rule: **`glEndQuery` ends the
   frame**: the GL core calls `query_end`, and the PowerVR's
   (`pvr_backend_query_end`) submits the open frame when it holds a draw
   of that query. Occluders before `glBeginQuery` stay in the kick and
   correctly hide targets. The cost is one extra kick per query. A clear
   pending at `glEndQuery` is not carried out there (section 4.2), so it
   lands after the split too.
2. Inside the query, objects must be tested in submission order: counted
   draws are given `PVR_PPP_PASSTYPE_TRANSLUCENT` (order preserving,
   `:5247-5260`) instead of OPAQUE. This is a conservative choice made from
   the comments in the code, not from ISP documentation **[unverified]**:
   if board results show OPAQUE counted draws are exact, the override can
   go.
3. `ANY_SAMPLES_PASSED_CONSERVATIVE` is allowed false positives
   (`cts:429-436`), so if (1)/(2) turn out wrong on some case, the
   conservative target can be answered with "true when the count is
   nonzero **or** the draw was refused"; the exact target cannot.

**Availability.** Same as V3D: the result is final when the **last** kick of
the query is complete. Mesa's availability compute program
(`pvr_arch_cmd_buffer.c:2540-2570`, `pvr_arch_query_compute.c`) is not
needed: the CPU reads after `completed_fence >= kick`.

**Effort driver.** The code is small, but it widens the C/Rust kick ABI in
seven places, depends on firmware behaviour nobody has observed
(`GETVISRESULTS`, the heap, accumulation, `isp_oclqry_stride` for
`core_count > 1`; the AM62P BXS-4-64 is single-core: skip the stride) and
has the TBDR ordering hazard above.

### 3.3 GC7000UL (i.MX8MP): PE sample counter, `GL_OCCLUSION_QUERY_ADDR/CONTROL`

**Mesa (etnaviv gallium).**

* Supported when `HALTI0` (`mesa:gallium/drivers/etnaviv/etnaviv_screen.c:308-311`:
  `occlusion_query`, `conditional_render`, `conditional_render_inverted`).
  The GC7000UL is HALTI5. (The `OCCLUSION_SAMPLE_COUNTER` bit in
  `mesa:etnaviv/hwdb/nxp/gc_feature_database.h:595` is a different flag,
  0 in every NXP entry; Mesa does not look at it.)
* `etnaviv_query_acc_occlusion.c`: sample provider for
  `OCCLUSION_COUNTER`, `_PREDICATE`, `_PREDICATE_CONSERVATIVE` (`:48-61`).
  Storage: a 4 KiB buffer, **64-bit** per sample, `MAX_OQ_SAMPLES` 511
  (`:39`; `etnaviv_query_acc.c:62-80` allocates `0x1000` and memsets 0).
  * **resume** (`:69-87`): `etna_set_state_reloc(stream,
    VIVS_GL_OCCLUSION_QUERY_ADDR, {bo, offset = samples * 8})`.
  * **suspend** (`:89-96`): `etna_set_state(stream,
    VIVS_GL_OCCLUSION_QUERY_CONTROL, 0x1DF5E76)` ("the value used by the
    blob - but any random value will work", `:92`) and `samples++`. The
    write to CONTROL makes the PE store its running count at the current
    ADDR.
  * result (`:98-114`): sum of the first `samples` 64-bit slots;
    predicate = `sum != 0`.
* Lifecycle: begin = new zeroed buffer, `samples = 0`, **resume**, put on
  `active_acc_queries` (`etnaviv_query_acc.c:82-97`); end = **suspend**,
  remove (`:99-109`). Every **flush** suspends all active queries before
  the stream is submitted and resumes them after, i.e. **in the next
  stream, with a new slot** (`etnaviv_context.c:643-644` and `:677-678`);
  `set_active_query_state` does the same around internal draws
  (`etnaviv_query.c:134-146`).
* Result: flush if the buffer has a pending write (`etna_acc_get_query_result`
  `etnaviv_query_acc.c:122-130`, quoting the GL rule "querying the state
  forces that occlusion query to complete within a finite amount of time"),
  `etna_bo_cpu_prep(READ[|NOSYNC])` (`:132-138`), sum.

**yakogl today.** A draw is `draw_one` (`src/vivante/backend.rs:2154`) ->
`record` (`:2451`: clear quad first when the draw carries a clear, then
the draw) -> `emit_draw` (`:1609`) into the `GcCmd` of the open `GcFrame`
(`src/vivante/state.rs:139-154`). A frame is one command stream and one
kick: `frame_open` (`:1682`, runs `emit_context_init` `:1645`),
`frame_submit` (`:1733`, `GcKick`, `src/vivante/kick.rs`); `gc_flush`
`:2531`, `gc_finish` `:2546`, `gc_kick_id` `:2590` (the frame being
recorded), `gc_kick_pending` `:2596`, `completed_fence` `:1850`. A draw that
does not fit is taken back (`Mark::take/restore` `:2404-2440`) and recorded
into the next frame. `GcCmd::state(reg, value)` is LOAD_STATE
(`src/vivante/cmd.rs:75`), `stall` `:86`. `src/vivante/regs.rs` has **no**
occlusion register: it ends the GL block at `GC_GL_PIPE_SELECT 0x3800 ..
GC_GL_SEMAPHORE_TOKEN 0x3808, GC_GL_FLUSH_CACHE 0x380c,
GC_GL_MULTI_SAMPLE_CONFIG 0x3818, GC_GL_VARYING_COMPONENT_USE0/1/2
0x3828/0x382c/0x3838` (`:603-642`).

**Registers.** The rnndb header vendored in this repository defines
`VIVS_GL_OCCLUSION_QUERY_ADDR` = `0x00003824`
(`driver/src/vivante/hw/state.xml.h:341`) and
`VIVS_GL_OCCLUSION_QUERY_CONTROL` = `0x00003830` (`:395`). Neither is
defined in `src/vivante/regs.rs`, whose GL block holds
0x3800/0x380c/0x3818/0x3828/0x382c/0x3838/0x3854. The `0x1DF5E76` control
value is quoted from `etnaviv_query_acc_occlusion.c:93`.

**Changes.**

| where | change |
|---|---|
| `src/vivante/regs.rs` | `GC_GL_OCCLUSION_QUERY_CONTROL`, `GC_GL_OCCLUSION_QUERY_ADDR` and `GC_OQ_CONTROL_VALUE = 0x1DF5E76` (`ADDR` 0x3824, `CONTROL` 0x3830) with the `state.xml.h:341/:395` citation. |
| `src/vivante/backend.rs` | `OQ_MEM`: one 32 KiB buffer, 64 handles x 64 slots x 8 bytes, allocated by the first `gc_query_begin`; each handle owns its 64 slots, so a finished query's slots stay readable while the next counts. `OQ`: the handle armed in the stream being recorded (`on`, 0 = off), the slots each handle's query has filled (`used`), and which ran out (`overflow`). |
| `emit_draw` | after `emit_flushes` (whose RA->PE stall lets the draws before finish): `oq_arm(c, handle)` with the draw's handle, 0 for a clear. If it differs from `on`: if `on != 0` **suspend** (`c.stall(GC_SYNC_RA, GC_SYNC_PE)` then `c.state(CONTROL, 0x1DF5E76)`, `used[on]++`); if the new handle is non-zero **resume**: `c.state(ADDR, oq.gpu + (h*64 + used[h])*8)`. The stall before the CONTROL write [unverified: Mesa has none, but its writes are in the same stream order; a PE that still holds fragments of the previous draw would store a short count; the blob's pattern is unknown]. While a handle is armed the stream's capacity is lowered by the suspend's 6 words, so `frame_submit` always has room for it. |
| `emit_clear` `:1799` (the clear quad) and clear-only kicks | `oq_arm(f, 0)` first: clears never count (ES 3.0 4.2.3: clear is not a draw). |
| `frame_submit` | `oq_suspend` first, as Mesa suspends at flush; the next frame's first counted draw resumes with a new slot. `frame_open` resets `on = 0`; `used` is per **query**, not per frame. |
| `Mark` | saves `OQ` and the stream's capacity, restored by `restore()`; a taken-back draw leaves the counter as it found it. |
| `gc_query_begin(h)` | zero the handle's 64 slots and `used[h]`, clear `overflow`; `cache_flush`. `gc_query_result(h)`: `osal::cache_invd`, sum the `used[h]` slots (`u64`). |
| slot exhaustion | more than 64 suspends in one query (a draw loop alternating counted draws and clears, or 64 frames). The query stops arming and is flagged `overflow`; its answer is then "passed" (a false positive, allowed for the conservative target only; logged once). |

**Availability.** The PE stores at the CONTROL write, in stream order, so
the data is there once the frame's fence passed:
`!gc_kick_pending(end_kick)`.

**Risks [unverified]:** the GC7000UL's PE counts samples after early depth
(`GC_PE`'s early-Z path), which also means a draw the shader `discard`s may
or may not count; dEQP `occlusion_query` has no discard. Also: the 64-bit
store at ADDR needs 8-byte alignment (`slot*8` gives it); a context-init
reset (`emit_context_init`) must not reset ADDR to something stale: ADDR is
written by every resume, so it cannot.

## 4. The GL layer (shared by all three)

### 4.1 State (src/gl/es3.rs)

The `Es3Name { used, bound }` pool keeps the names; each name has a record:

```text
struct Es3Query {
    target: GLenum,    // fixed at the first Begin; later Begin with another target = INVALID_OPERATION
    active: bool,
    result: u32,       // primitives written, or 0/1 for an occlusion target
    has_result: bool,  // occlusion: the result was read once and is cached
    end_kick: u32,     // occlusion: backend::kick_id() at glEndQuery
}
```

The back-end handle is not stored: it is `index * 32 + name` (one per
context and name, below `GLES_QUERY_HANDLES`; a context past it gets
GL_OUT_OF_MEMORY from Begin). `HANDLE_KICK[handle]` keeps the kick of the
handle's last use, outliving the name and the context: a Begin on the
handle first waits for it (`settle_handle`), so the back end never resets a
counter a kick in flight still adds into. The active occlusion query is
found among the records. **Both occlusion targets share one slot**: dEQP says "GL_ANY_SAMPLES_PASSED and
GL_ANY_SAMPLES_PASSED_CONSERVATIVE alias to the same target for the purposes of
this error" (`cts:es3fNegativeFragmentApiTests.cpp:320-322`).
`GL_TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN` keeps its own slot (`tf-api`).

### 4.2 The per-draw field

`GlesDraw` (`src/core/backend.rs`, C twin `struct gles_draw` `src/backend.h`,
layout checks `src/abi_layout.rs`, `src/abi_layout_check.c`) has
`occlusion_query: u32` (backend handle, 0 = none, offset 3192), documented
in `backend.h`. `src/gl/draw.rs` `build_common`, where every application
draw is built, sets it to the active occlusion query's handle
(`es3::occlusion_query`); every other `GlesDraw` (the pending-clear draw,
internal quads) starts from `GlesDraw::ZERO` and carries **0**. With
rasterizer discard on no draw reaches the back end at all (PVR:
`pvr_arch_cmd_buffer.c:6878`: no vistest with rasterizer discard). A clear
fused into a counted draw is never counted: every back end clears by a path
of its own (TLB clear or a quad built from its own `GlesDraw` on the V3D,
the clear quad that suspends the counter on the GC7000, the background
object or a clear quad on the PowerVR).
The pending clear is carried out **at `glBeginQuery`** (`flush_pending_clear`),
so it lands before the counted draws. At `glEndQuery` it stays pending: it
is after the counted draws in any case, and on the PowerVR, which ends the
frame at `glEndQuery`, carrying it out first would put a clear quad behind
the query's draws in their own kick.

### 4.3 New `YakoglBackend` entries (`src/core/backend.rs:743`, `src/backend.h:384`; all optional)

```text
query_begin:  fn(handle: u32) -> i32     // 0, or -ENOMEM (no counter memory); every earlier kick on the handle completed
query_end:    fn(handle: u32)            // optional; the PowerVR ends the frame here, V3D/GC need nothing
query_result: fn(handle: u32, out: *mut u64) -> i32   // call only after the last kick is complete
```

There is no `query_free`: a handle belongs to its (context, name) for good,
and its storage is a fixed slice of a buffer each back end allocates once.

A back end with `query_begin == None` keeps today's behaviour exactly
(`glBeginQuery` -> `GL_INVALID_OPERATION`); that is what the host test
back ends of `src/gl` keep, and what lets the three back-end items land one
at a time.

### 4.4 Completion, "across several jobs/flushes" and RESULT_AVAILABLE

* `glEndQuery`: `end_kick = backend::kick_id()` (the kick being recorded,
  which **contains** every draw so far), then `query_end` (the PowerVR
  submits that kick there, 3.2).
* `GL_QUERY_RESULT_AVAILABLE` = `!backend::kick_pending(end_kick)`. If the
  kick is the one still being recorded the GL core **first flushes**
  (`backend::flush`): the GL rule "querying forces the query to complete
  within a finite time" (Mesa does the same: `etnaviv_query_acc.c:122-130`,
  `v3d_query_pipe.c:204`), and an application that polls `AVAILABLE`
  without a `glFlush` would spin forever otherwise. A flush that submits
  nothing (the kick being recorded is empty) leaves `kick_id` where it was;
  then the kick to wait for is the last one submitted (`kick_id - 1`),
  which holds every counted draw.
* `GL_QUERY_RESULT`: flush if needed, `backend::wait_kick(end_kick)`
  (`src/core/backend.rs:1179`; falls back to `finish`), then `query_result`;
  cache the answer (`has_result`) and free the handle. The boolean target
  returns `GL_TRUE`/`GL_FALSE` (1/0).
* Spanning jobs: nothing in the GL core. V3D and GC re-arm the counter at
  the start of every job/frame from the per-draw field; PVR takes a new
  register per kick. `end_kick` is the last of them and the GPU executes
  kicks in order (the contract in `src/pvr/backend.rs:6259-6263`), so one
  wait covers all.
* A query that is active across `eglSwapBuffers`: unchanged, the swap does
  `flush`; the query stays active (ES 3.0 2.14 has no rule that ends it).
* A query active across an FBO change or a target-size change: the
  per-draw field is independent of the target; V3D re-emits the packet per
  job (`v3d_job.c:436`), PVR splits the frame as usual, GC has one stream.
* Context loss / `eglDestroyContext` / `eglMakeCurrent(NO_CONTEXT)`
  (`src/gl/egl.rs:1843-1870`, `src/gl/context.rs:1827-1852`): queries are
  per context (`QUERIES[MAX_CONTEXTS]`, `es3.rs:107`; ES 3.0 Appendix D
  does not share queries). On destroy (and when a slot is reused) the
  slot's names and records are cleared (`reset_context_queries`); an
  active query is dropped and its handle's `HANDLE_KICK` keeps the kick,
  so the next query on that handle waits for it. A lost GPU job (`gpu_work_lost`,
  `src/core/backend.rs:960-1000`: sticky counter, no GL error) makes
  `wait_kick` fail: `GL_QUERY_RESULT` then returns the **conservative**
  answer (`GL_TRUE`) and `AVAILABLE` becomes true, so a polling loop
  terminates; the loss is counted by the existing mechanism. ES 3.0 has no
  `GL_CONTEXT_LOST`.

## 5. ES 3.0 section 2.14 rules to implement (and the test that pins each)

| rule | error | dEQP |
|---|---|---|
| `glGenQueries(n<0)` | INVALID_VALUE | `negative_api` (existing) |
| `glBeginQuery` bad target | INVALID_ENUM | `es3fNegativeFragmentApiTests.cpp:310-313` |
| a query of the same target already active; **ANY and CONSERVATIVE are one target** | INVALID_OPERATION | `:314-322` |
| `id == 0`, a name never generated or deleted | INVALID_OPERATION | `:332-343` |
| `id` is the name of an already active query (any target) | INVALID_OPERATION | `:347-352` |
| `id` is an existing query of another target | INVALID_OPERATION | `:354-359` |
| `glEndQuery` bad target / nothing active on that target | INVALID_ENUM / INVALID_OPERATION | `:368-381` |
| `glGetQueryObjectuiv`: name not an object (never begun), or **active** | INVALID_OPERATION | `es3fNegativeStateApiTests.cpp:1240-1262` |
| bad pname | INVALID_ENUM | same |
| `glGetQueryiv(GL_CURRENT_QUERY)` = active name or 0; bad pname/target INVALID_ENUM | | `:1005` |
| `glIsQuery`: false until the first Begin, false after delete | | `es3fNegativeStateApiTests.cpp:1015-1050` |
| `glDeleteQueries` of an active query: the name is unused at once (`glIsQuery` false), the object stays the active query and counts until `glEndQuery` (`query_end`, the handle keeps the kick) or the end of the context; only then is the name generated again, and the next query on the handle waits for that kick | no error | ES 3.0.6 2.14, D.1.3 |
| `glGetQueryObjectuiv(QUERY_RESULT)` before End: the active-query rule above; after End: waits | | `es3fOcclusionQueryTests.cpp:383-393` |

Order of checks in `glBeginQuery` must stay as `es3.rs:271-286` has it
(target, then name), then: active-on-this-target, id already active, target
of an existing object. A **rejected** Begin must not create the object
(`es3.rs:1367-1382` pins that already).

`MAX_QUERIES = 32` per context is enough for dEQP (the lifetime tests make a
handful); the back end handle space is the same 1..=32. A name beyond that
keeps today's behaviour (`GL_OUT_OF_MEMORY` from `glGenQueries`).

## 6. ES 2.0 boundary

* With `report-es2` (the default; `src/lib.rs:85` `REPORT_ES2`) **nothing
  changes**. The ES 3.0 entry points already exist in the library, but
  `GL_VERSION` says ES 2.0 and dEQP-GLES2 has no query test. No
  `GL_EXTENSIONS` string lists a query extension
  (`src/gl/state.rs:32-...`): `GL_EXT_occlusion_query_boolean` is **not**
  exposed, `glBeginQueryEXT`/`glEndQueryEXT`/`glGetQueryObjectuivEXT` do not
  exist. This item must not add the extension: the ES 2.0 result is zero
  failures and `tools/cts/` ES2 rows pin the extension list
  (`es2-guard`).
* The back-end ABI gains only appended fields; with `occlusion_query == 0`
  every back end emits exactly the words it emits today: PVR the same
  ISPCTL (`vistest` 0), V3D the same zero-address OQ packet, GC no extra
  state. That is checkable on the host (section 8, "no-regression words")
  and it is the ES 2.0 no-regression test.
* If the extension is wanted later (Qt/Skia use it): add
  `"GL_EXT_occlusion_query_boolean\0"` to `ALL_EXTENSION_NAMES`, export
  `glGenQueriesEXT`, `glDeleteQueriesEXT`, `glIsQueryEXT`,
  `glBeginQueryEXT`, `glEndQueryEXT`, `glGetQueryivEXT`,
  `glGetQueryObjectuivEXT` as thin aliases (`include/GLES2/gl2ext.h:1314`
  has the prototypes; `GL_ANY_SAMPLES_PASSED_EXT`/`_CONSERVATIVE_EXT` are in
  `src/core/gl_consts.rs:1433-1434`) and only then run the ES 2.0 extension
  tests. That is a separate decision for the owner (`es3-docs`), not part
  of `occlusion-query`.

## 7. Effort ranking

| rank | GPU | why | rough size |
|---|---|---|---|
| 1 (least) | **V3D 4.2** | the packet and the zero-address emission already exist in the C builder; one `u32` in `V3dJobState`, the pack-key word, a 4 KiB arena, two small back-end functions; the packet bytes are testable on the host; Mesa proves the whole flow (same BO across jobs). | 2 h |
| 2 | **GC7000UL** | stream-only (two LOAD_STATEs), no ABI change, Mesa proves it; the register offsets are in the vendored `state.xml.h`, but the suspend/resume bookkeeping touches `emit_draw`, `emit_clear`, `frame_submit` and `Mark`, and the PE timing of the store is unobserved. | 3 h |
| 3 (most) | **PowerVR** | widest ABI change (PPP builder, `PvrRenderFragRegs` in C and Rust, firmware dword 22-23, flags), the vis heap, accumulation and `GETVISRESULTS` are unobserved, plus the TBDR ordering hazard that forces a frame split at `glEndQuery` and TRANSLUCENT counted draws. The only GPU where the dEQP run is the first real test. | 4 h + board |

The shared GL part (state machine, errors, `GlesDraw` field, `backend`
entry points, tests) is 2-3 h and goes first; a host-test back end that
implements the four entries lets the GL half be finished without any GPU.
Suggested split for `occlusion-query` (the plan item is one item; if it is
split): GL core + ABI; V3D; GC; PVR. Order of landing V3D, GC, PVR.

## 8. Host tests

All of these run without a board (`cargo test`, the existing per-back-end
rigs).

**GL core (src/gl/es3.rs tests + a fake backend with the four entries).**
State machine, one test per row of section 5:

* generate / is-query lifecycle (existing four tests rewritten:
  `a_query_name_is_an_object_only_after_begin_query` etc. now expect
  `GL_NO_ERROR` for a valid Begin);
* aliasing: Begin(ANY) then Begin(CONSERVATIVE, other id) -> INVALID_OPERATION;
  Begin(TF_PRIMITIVES) while an occlusion query is active -> no error;
* End without Begin per target; End with the wrong target;
* `glGetQueryObjectuiv` on the active query -> INVALID_OPERATION; after End
  it returns 0/1 from the fake;
* `RESULT_AVAILABLE`: false while `kick_pending(end_kick)` is true **and**
  the open frame was flushed (the fake counts `flush` calls: exactly one
  per poll that finds the open kick);
* `RESULT` waits (`wait_kick` counted) and caches (second read: no wait);
* a query across three kicks (fake returns the sum of three parts);
* delete while active: the query stays active until End, and a new Begin on
  the name then waits for the kick holding the old use's draws;
* context slot reset: names and records cleared, the handle keeps its kick;
* `gpu_work_lost` path: `wait_kick` fails -> `RESULT` = 1, `AVAILABLE` = 1;
* per-draw field: a draw built while a query is active carries the handle;
  the pending clear, `glClear`, `glBlitFramebuffer`, and a draw with
  rasterizer discard carry 0;
* a back end without the entries: Begin still `GL_INVALID_OPERATION`;
* `report-es2` build: `glGetString(GL_EXTENSIONS)` has no query extension
  (extend the existing extension-list test in `src/gl/state.rs:1424-1439`).

**V3D (`src/v3d/backend_tests.rs`, rig `:1025`, helper `words` `:1407`).**
Command words:

* *enable*: a counted draw's job BCL contains opcode `92` (0x5c) followed by
  the 4-byte little-endian address `arena.gpu + h*1024` **before** the draw's
  `GL_SHADER_STATE`/vertex packets, and after `START_TILE_BINNING`;
* *reset/disable*: the first packet of every job (`v3d_job.c:168`) has
  address 0; an uncounted draw after a counted one in the same job emits
  `92` + 0 (the pack key changed); two counted draws of the same handle emit
  the packet once (packet skip), a counted draw of another handle emits it
  again;
* a `clear_quad` draw while a query is active emits address 0 and the next
  counted draw re-emits the address;
* the kick of a second job re-emits the address (new job);
* *read*: the fake OSAL writes N into the counter dword after the kick;
  `v3d_query_result` returns N after `cache_invd` (count the call), 0 for
  a handle that was never counted; `v3d_query_begin` zeroes the dword and
  `cache_flush`es it;
* no regression: with `occlusion_query == 0` the BCL byte stream of every
  existing test is **identical** (the existing tests stay green unmodified);
* the C packer `driver/src/v3d/` unit test (`v3d_job.c`'s own) for the key
  word.

**PowerVR (`src/pvr/backend_tests.rs`, rig `:658`, `rig.kicks()`;
`driver/src/pvr_vdm_ppp_gen.c` test).**

* *enable*: with a counted draw the PPP block's `TA_STATE_ISPCTL` word has
  bit 15 set and bits 0..13 = the register; an uncounted draw in the same
  frame has them clear; clear/load quads never have them;
* *kick*: `kick.frag.cmd_flags & 0x20 != 0` and `isp_oclqry_base` = the vis
  buffer with 16-byte alignment, only when the frame has a counted draw;
  otherwise both 0 (ES 2.0 identical: `ISP_CTL_DEFAULT` etc. tests
  `:863, :1686` untouched);
* *reset*: the register's dword is zeroed in the mapped buffer before
  `submit` (the fake OSAL asserts the value at submit time);
* *one register per kick*: two kicks of one query use two registers, the
  fake writes 3 and 0, `query_result` = 3; a query over 17 kicks folds;
* *frame split*: `glEndQuery` leaves no open frame (`rig.kicks()` grew by 1);
  an occluder drawn after End is in the next kick;
* *pass type*: counted draws are `PASSTYPE_TRANSLUCENT` (bits of the ISPA
  word), uncounted keep OPAQUE;
* ABI: `PvrRenderKick` size 216, `isp_oclqry_base` at 208 on both the C and
  Rust asserts; `driver/rust` `render.rs` test: dwords 22-23 of the CMD3D
  body hold the base (the existing selftest/`rec.c` dump prints it).

**GC7000UL (`src/vivante/backend_tests.rs`, rig `:346`, which decodes the
command stream).**

* *enable*: a counted draw is preceded by `LOAD_STATE ADDR = oq.gpu +
  slot*8` (the exact word: `load_state(reg, 1, false)` header, value,
  pad) and, if another handle was armed, by the `CONTROL = 0x1DF5E76`
  write first;
* *reset/suspend*: `frame_submit` ends an armed stream with the `CONTROL`
  write; the clear quad (`emit_clear`) is preceded by it; the next counted
  draw after a clear re-arms with **slot + 1**;
* the 64-bit slot offsets are 8-byte aligned and never exceed the buffer;
  the 2049th transition sets `overflow` and the result is `true`;
* `Mark::restore` after a taken-back draw: `oq_on` and the slot counter are
  back (draw fills the frame, is re-recorded in the next: exactly one
  resume in the next frame, none lost);
* *read*: the fake writes `[0, 5, 0]` into slots 0..3: result `true`; all
  zeros: `false`; `query_begin` zeroes;
* no regression: with `occlusion_query == 0` the stream of every existing
  test is word-for-word unchanged.

**Cross-GPU.** `tests/backend_differential.rs` (the same GL calls through
all three back ends) gets one `es3_occlusion_*` test:
`Begin / draw with depth test / End / Finish / result` on the fake OSALs of
the three GPUs, using one scripted "samples passed" source each.

**On the board:** gl_test 196 `occl` (section 1's shape in one case: a
hidden, a visible and an empty query, one over two kicks, one whose draw is
covered after `glEndQuery` in the same frame). **Not host-testable (board
items):** that the counter counts at all; the
V3D accumulate-across-jobs behaviour; PVR heap, `GETVISRESULTS`,
accumulation and ordering; the GC PE store timing; the dEQP 62 + 4 cases.

## 9. Open questions, in the order they will bite

1. **PVR vis-test heap** (3.2): built on the general heap; if gl_test 196
   reads 0 for the visible quads on the AM62P, a new heap in
   `driver/src/pvr_render.c`, and `GETVISRESULTS`, are the first suspects.
2. **PVR OPAQUE vs TRANSLUCENT** for counted draws, and whether `EndQuery`
   needs the frame split (3.2): both built (TRANSLUCENT, split); the first
   board run of `occlusion_query.depth_write*` decides whether either can
   go.
3. **V3D accumulate** (3.1): gl_test 196's q3 (one query over two jobs).
   Answered on the Pi 4: the counter that read 0 for every query was the
   64-byte stride, not the accumulate (`9b1ce2ff`, the storage row of
   3.1), and the rerun passed the whole case, q3 included
   (`tools/cts/log/2026-11-pi4-gltest/`).
4. **ES 2.0 extension** (section 6): owner decision, not this plan.
