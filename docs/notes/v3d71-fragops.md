<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# The V3D 7.1 fragment-op draw state, as Mesa's v3d driver emits it

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `da14d65e`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

The V3D 7.1 fragment-op draw state (blend, colour write masks, stencil, the
`CFG_BITS` depth/Z fields, depth offset, the Z clip packets, `SAMPLE_STATE`)
packet by packet, each with its Mesa source line, as Mesa 26.2.1's v3d
driver emits it, the 4.2/7.1 differences, what draw71 and the C job builder
emit, the gaps G1-G8 and the reference and pin files each follow-up needs.

Design input behind refs71b (the Mesa 7.1 reference dumps, `9e8c8fc9`) and
compose71d (the composition into the 7.1 back end: `src/v3d/draw71.rs`,
`glue71.rs`, `fill71.rs`, `table71.rs` and the C job builder
`driver/src/v3d/v3d_job71.c`; `8bc24775`, `03d3a80e9`, `5edb3140b`). For each
binning-list packet of blend, colour write masks, stencil and depth/Z, this
note gives Mesa's emit site, the ver 42 / ver 71 difference, and whether
yakogl's 7.1 path emits it. Sections 3 and 4 give the gap and the
refs71b/compose71d split. Written from Mesa 26.2.1 (tag `mesa-26.2.1`, commit
da14d65e) and yakogl at 2c9e602f1, and read again at fbdede7b5 (the fill71
lines moved with `f05b50a81`; the Mesa tree is pinned, so its numbers did
not). Nothing here was run on a board.

## 0. Sources and how they are cited

* Vendored, cited by their `third_party/` path:
  `third_party/mesa-26.2.1/src/broadcom/cle/v3d_packet.xml` (the packet XML,
  shortened to `X:<line>` after the first use),
  `third_party/mesa-26.2.1/src/broadcom/common/v3d_limits.h` and
  `third_party/mesa-26.2.1/src/broadcom/common/v3d_device_info.c`.
* **Not vendored.** `third_party/mesa-26.2.1/` holds only
  `v3dx_format_table.*` of the Gallium v3d driver. It does not hold
  `v3dx_emit.c`, `v3dx_state.c`, `v3dx_draw.c`, `v3dx_rcl.c` or
  `v3d_program.c`, and it holds none of the state tracker. Those are cited by their path in the same
  Mesa 26.2.1 release (commit `da14d65e`, the tag `UPSTREAM` names), each
  with a letter: the cited file is not an in-tree path, and the letter keeps
  that visible.

  | letter | Mesa 26.2.1 path |
  |---|---|
  | `E` | `src/gallium/drivers/v3d/v3dx_emit.c` |
  | `S` | `src/gallium/drivers/v3d/v3dx_state.c` |
  | `D` | `src/gallium/drivers/v3d/v3dx_draw.c` |
  | `R` | `src/gallium/drivers/v3d/v3dx_rcl.c` |
  | `C` | `src/gallium/drivers/v3d/v3d_context.c` |
  | `P` | `src/gallium/drivers/v3d/v3d_program.c` |
  | `J` | `src/gallium/drivers/v3d/v3d_job.c` |
  | `U` | `src/gallium/drivers/v3d/v3d_uniforms.c` |
  | `SD` | `src/mesa/state_tracker/st_atom_depth.c` |
  | `SR` | `src/mesa/state_tracker/st_atom_rasterizer.c` |
  | `SB` | `src/mesa/state_tracker/st_atom_blend.c` |
  | `SM` | `src/mesa/state_tracker/st_atom_msaa.c` |
  | `L` | `third_party/mesa-26.2.1/src/broadcom/common/v3d_limits.h` |
  | `DI` | `third_party/mesa-26.2.1/src/broadcom/common/v3d_device_info.c` |
  | `GP` | `third_party/mesa-26.2.1/src/broadcom/cle/gen_pack_header.py` |

  `E:300` means line 300 of `v3dx_emit.c` in that release. The full source
  tree is in the farm's dependency cache (`mesa-pan/mesa-26.2.1`, the tree
  tools/v3d/README.md builds with `build-v3d`). Its `v3d_packet.xml` is byte
  for byte the vendored one. Vendoring the four driver files is the owner's
  call (section 5).
* `v3dx_*.c` is compiled once per `V3D_VERSION` (42 and 71). The
  `#if V3D_VERSION` and `devinfo.ver == 42` lines are the 4.2/7.1 differences
  given below.
* "the C builder" is `driver/src/v3d/v3d_job71.c`'s `emit_state`
  (`driver/src/v3d/v3d_job71.c:439`). It writes the bytes the Pi 5 runs.
  `draw71::translate` (`src/v3d/draw71.rs:1420`) computes the values, and
  `fill71::build_draw` (`src/v3d/fill71.rs:982`) copies them into the C
  builder's `v3d_job71_state`. In the product build the Rust `pack` functions
  are host-test only (`cfg(feature = "host-test")`, `src/v3d/draw71.rs`;
  `docs/notes/v3d71-nostd.md` item N3), so "emitted" below means emitted by
  the C builder. Where the values differ, the Rust value and the C value are
  given separately.

## 1. When Mesa emits the group

`v3dX(emit_state)` (`E:220`, called from `D:1248` after `v3d_update_job_ez`
at `D:1236`) emits each group only when its dirty bit is set:

| group | dirty bits | Mesa lines |
|---|---|---|
| `CLIP_WINDOW` | `V3D_DIRTY_SCISSOR \| V3D_DIRTY_VIEWPORT \| V3D_DIRTY_RASTERIZER_SCISSOR` | `E:229-230`, emit at `E:259` |
| `CFG_BITS` | rasterizer, ZSA, prim mode, blend | `E:294-405` |
| `DEPTH_OFFSET` | rasterizer, and only with `offset_tri` | `E:407-420` |
| `POINT_SIZE` | rasterizer; **every draw at ver 42** (binner-FIFO workaround, comment `E:422-431`) | `E:432-437` |
| `LINE_WIDTH` | rasterizer | `E:439-443` |
| clipper / viewport | viewport | `E:445-523` |
| `BLEND_ENABLES`, `BLEND_CFG` | blend | `E:525-569` |
| `COLOR_WRITE_MASKS` | blend | `E:571-585` |
| `BLEND_CONSTANT_COLOR` | blend colour | `E:587-598` |
| `STENCIL_CFG` | ZSA, stencil reference | `E:600-619` |
| `SAMPLE_STATE` | sample mask | `E:728-735` |

The C builder has no dirty tracking. It writes every packet on every draw in
Mesa's order (`driver/src/v3d/v3d_job71.c:437-438`, "with every dirty bit
set"). The field values are the same and the emission counts differ.
tests/v3d71_job71_fixed.rs (`EMISSIONS`) pins the counts.

## 2. The packets

### 2.1 Blend and colour masks

| packet (opcode) | Mesa | XML | ver 42 vs 71 | yakogl 7.1 |
|---|---|---|---|---|
| `BLEND_ENABLES` (83) | `E:528-531`: `mask = blend->blend_enables`. `blend_enables` is per target with independent blend, else `(1 << max_rts) - 1` when RT 0 blends (`S:148-156`; `max_rts = V3D_MAX_RENDER_TARGETS(V3D_VERSION)` at `S:148`). Mask 0 under software blend (`E:564-568`) | `third_party/mesa-26.2.1/src/broadcom/cle/v3d_packet.xml:773`, `Mask` 8 bits | the same packet. The value at 4.2 is `0xf`, at 7.1 `0xff`: `max_rts` is 4 below 71 and 8 at 71 (`V3D_MAX_RENDER_TARGETS`, `L:44`). The emit loops at `E:534` and `E:575` read it from `devinfo.max_render_targets` (set from the same macro, `DI:82`) | **emitted.** Rust: `src/v3d/draw71.rs:1549-1563` (`0xff` without independent blend). C: `driver/src/v3d/v3d_job71.c:560` (`0xff`, `all_rts` of `V3D_JOB71_MAX_RTS` 8) or the zero mask |
| `BLEND_CFG` (84) | `emit_rt_blend` `E:95-123`. It writes nothing for a target with `blend_enable` off (`E:101-103`) and passes every factor through `v3d_factor` (`E:34-80`). Callers: one per target with independent blend (`E:535-539`); two packets, the alpha-less targets' mask and the others', when some but not all targets lack alpha (`E:540-558`); else one with mask `(1 << max_rts) - 1` (`E:559-562`) | 42: `X:777`, `Render Target Mask` 4 bits at 24. 71: `X:787`, 8 bits at 24 | only the mask width. The six other fields sit at the same bits | **emitted.** Rust: `to_cfg`, one per enabled target with independent blend (each with its own `dst_alpha_one`), Mesa's two packets for a framebuffer that mixes targets with and without alpha (`split`, `src/v3d/draw71.rs:1535`), else one `0xff`. C: one `0xff` packet, or with `per_rt` the packets fill71 copies from draw71 (`driver/src/v3d/v3d_job71.c:560`; `per_rt` `src/v3d/fill71.rs:978`). fill71 still refuses independent blend whose GL states differ (`REF_ONE_BLEND`, `src/v3d/fill71.rs:1102`) |
| `COLOR_WRITE_MASKS` (87) | `E:571-585`: per target `i`, `translate_colormask` (`E:83-92`: `~colormask & 0xf`, R/B swapped under `swap_color_rb`, which 26.2.1 never sets — the bullet below), shifted `4 * i`. RT 0's mask for every target without independent blend (`E:578`) | `X:804`, `Mask` 32 bits | the same packet. 4.2 fills four nibbles and 7.1 eight | **emitted.** Rust: eight nibbles. C: one mask in all eight, or with `per_rt` each target's (`driver/src/v3d/v3d_job71.c:600`). fill71 drops A on a target without alpha (its "Choices"), writes the masks per target when they differ only by that (`mixed_alpha_mask` `src/v3d/fill71.rs:953`), and still refuses GL masks that differ (`REF_ONE_MASK`, `one_mask` `src/v3d/fill71.rs:934`) |
| `BLEND_CONSTANT_COLOR` (86) | `E:587-598`: the four `hf` halves, R and B swapped under `swap_color_rb`. `v3d_set_blend_color` makes the halves with `_mesa_float_to_half`, no clamp (`S:49-59`). The state tracker hands `BlendColorUnclamped` (`SB:359`) | `X:797`, four F16 | none | **emitted by C** on every draw (`driver/src/v3d/v3d_job71.c:582`). Rust has `BlendCcolor` (`src/v3d/draw71.rs:1028`) but it is not in `StatePackets71`. glue71 clamps to 0..1 (`src/v3d/glue71.rs:718`) and fill71 rounds to halves (`halves` `src/v3d/fill71.rs:964`) |

Blend details that decide the packets:

* `v3d_factor` with `dst_alpha_one` (`E:57-64`, `E:73-76`): `DST_ALPHA` becomes
  `ONE`, `INV_DST_ALPHA` becomes `ZERO`, `SRC_ALPHA_SATURATE` becomes `ZERO`.
  `blend_dst_alpha_one` has bit `i` set when target `i`'s format has no alpha
  (`swizzle[3] == PIPE_SWIZZLE_1`, `S:548-561`).
* A factor of 0 while blending is off is mapped to `ZERO` (`E:36-38`). This
  never shows in a packet, because a disabled target gets no `BLEND_CFG`.
* Software blend (`BLEND_ENABLES` 0, no `BLEND_CFG`, `CFG_BITS.blend_enable`
  0, the blend done in the fragment shader) happens for dual-source factors
  or `V3D_DEBUG=soft_blend` (`S:121-131`), or when a target format has no
  TLB blend (`v3d_fb_needs_soft_blend`, `S:515-525`). GL ES 3.0 has no dual
  source.
* `swap_color_rb` is zeroed at `S:547` and read at `E:85`, `E:589-595`,
  `D:1716` and `P:626`. No code in Mesa 26.2.1 ever sets it, so
  its R/B swap never takes effect. No 7.1 target row of yakogl is BGRA-ordered
  either (`src/v3d/fill71.rs:259-261`).
* MIN and MAX: gallium hands `ONE, ONE` as the factors (`SB:294-299`,
  `SB:310-315`). draw71 does the same (`src/v3d/draw71.rs:1528-1537`).

### 2.2 Stencil

| packet (opcode) | Mesa | XML | ver 42 vs 71 | yakogl 7.1 |
|---|---|---|---|---|
| `STENCIL_CFG` (80) front | packed once at CSO creation (`S:224-245`): `front_config = true`, `back_config = !back->enabled`, write and test masks, function, the three ops through `translate_stencil_op`. Emitted when `stencil[0].enabled`, with the reference patched in per draw (`E:604-610`) | `X:761` | none | **emitted.** Rust: `face_cfg` (`src/v3d/draw71.rs:1399`, called at `src/v3d/draw71.rs:1575`). C: `emit_stencil_face` (`driver/src/v3d/v3d_job71.c:421`, call at `driver/src/v3d/v3d_job71.c:592`). Reference clamped to 8 bits (`src/v3d/draw71.rs:1410`) |
| `STENCIL_CFG` (80) back | `S:246-264`: `front_config = false`, `back_config = true`. Emitted when `stencil[1].enabled` (`E:612-618`). The state tracker enables the back face only for two-sided state | `X:761` | none | **emitted** when the faces differ (`src/v3d/glue71.rs:496`, as `_TestTwoSide`; draw71's second call at `src/v3d/draw71.rs:1578`) |

The ZSA state's `ez_state` (`S:189-218`) also reads the stencil state: a
stencil test that is not a no-op disables early-Z. That only matters once
early-Z is enabled (section 2.4).

### 2.3 Depth and Z: `CFG_BITS` (96), field by field

`CFG_BITS` is emitted at `E:300`. The XML is 42: `X:831`, 71: `X:849`.

| field | Mesa | 42 | 71 | yakogl 7.1 (Rust `src/v3d/draw71.rs:1469`, C `driver/src/v3d/v3d_job71.c:479`) |
|---|---|---|---|---|
| `Enable Forward Facing Primitive` | `E:305-310`: off under rasterizer discard; always on for points and lines, else `!(cull & FRONT)` | bit 0 | bit 0 | the same rule. Rasterizer discard never reaches the back end: the GL core stops the draw (`src/gl/context.rs:1053-1055`) |
| `Enable Reverse Facing Primitive` | `E:311-314`: `!(cull & BACK)`, **for every primitive** | bit 1 | bit 1 | `!(polygon && cull_back)`: on for a point or line draw under `GL_CULL_FACE`/`GL_BACK`, where Mesa has it off. Lines and points are forward facing, so nothing draws differently; the bit differs from Mesa's |
| `Clockwise Primitives` | `front_ccw` (`E:315-319`, "seems backwards"). `front_ccw` is flipped for a user FBO (`SR:77-92`) | bit 2 | bit 2 | `front_cw ^ flip_y` (`src/v3d/draw71.rs:1467`) |
| `Enable Depth Offset` | `offset_tri` (`E:321-322`) for every primitive | bit 3 | bit 3 | Rust: `polygon_offset` (Mesa's rule). C: `offset_tri = polygon_offset && polygon` (`src/v3d/fill71.rs:1046`). For a point or line draw with `GL_POLYGON_OFFSET_FILL` on, the C bit is 0 where Mesa's is 1, and the C job writes no `DEPTH_OFFSET` |
| `Line Rasterization` | `PERP_END_CAPS` under line smoothing, else `DIAMOND_EXIT` (`E:366-372`) | 2 bits at 4 (`X:842`) | 1 bit at 4 (`X:861`) | always 0, diamond exit (GL ES has no line smoothing) |
| `Depth Bounds Test Enable` | never set by the Gallium driver | none | bit 5 (`X:860`) | 0 |
| `Rasterizer Oversample Mode` | `multisample \|\| sample_mask != 0xf` (`E:332-334`) | 2 bits at 6 | 2 bits at 6 | 0. A multisampled draw is refused (`Refusal71::Multisample`) |
| `Z Clamp Mode` | **71 only**: `depth_clamp` (`E:402`) | none | bit 10 (`X:858`) | 0 (GL ES has no `GL_DEPTH_CLAMP`) |
| `Direct3D Wireframe` / `Point-fill` | polygon mode (`E:374-393`) | bits 11, 20 | bits 11, 20 | 0 (GL ES has no polygon mode) |
| `Depth-Test Function` | `depth_func` when the depth test is on, else `ALWAYS` (`E:350-361`) | 3 bits at 12 | 3 bits at 12 | the same |
| `Z updates enable` | `depth_writemask` when the depth test is on (`E:350-352`). The state tracker leaves `depth_writemask` 0 under `GL_EQUAL` (`SD:90-91`; `depth_enabled` is `SD:88`) | bit 15 | bit 15 | Rust: off under `GL_EQUAL` (`src/v3d/draw71.rs:1457`, `3f499a50`). C: `pk.cfg.z_updates_enable`, draw71's value (`src/v3d/fill71.rs:1052`, used at `driver/src/v3d/v3d_job71.c:490`), so the C job writes 0 under `GL_EQUAL` as Mesa does. Fixed at `a6719ad9b` (section 3, item G1); `tests/v3d71_job71_cfgbits.rs` pins the state the C builder reads, and `tests/v3d71_cjob_fragstate.rs` (`depth_equal`, `depth_less`) pins the bytes the C job writes: its `CFG_BITS` `Z updates enable` is compared with Mesa's `gl_depthfuncs.clif` (GL_EQUAL with the mask on: 0) |
| `Early Z enable`, `Early Z updates enable` | **42 only** (`E:346-348` and `E:353-356`: `job->ez_state`) | bits 16, 17 (`X:836-837`) | **gone** | not in `CfgBits`. At 7.1 early-Z is only the render list's `Early-Z disable` and direction (`X:1044`, also at 4.2 `X:1002`; Mesa `R:729-748` from `first_ez_state`) and the shader record's `Turn off early-z test` (`X:1268`, Mesa `D:574-575`). yakogl keeps early-Z off (`EarlyZ71`, `early_z` `src/v3d/draw71.rs:1281`) |
| `Stencil enable` | `stencil[0].enabled` (`E:363-364`) | bit 18 | bit 18 | the same |
| `Blend enable` | `blend_enables && !framebuffer_soft_blend && !use_software` (`E:339-341`) | bit 19 | bit 19 | RT 0's enable, or "any target" with independent blend (`src/v3d/fill71.rs:1071-1072`) |
| `Direct3D Provoking Vertex` | `flatshade_first` (`E:336-337`) | bit 21 | bit 21 | 0 (GL ES's last-vertex convention) |
| `Z Clipping mode` | **71 only** (`E:395-400`): `clip_halfz ? ZERO_TO_ONE : MIN_ONE_TO_ONE`, and `NONE` when neither `depth_clip_near` nor `depth_clip_far` is set | none | 2 bits at 22 (`X:850`, enum `X:322`) | `MIN_ONE_TO_ONE` (GL ES has no `glClipControl` and no depth clamp) |

### 2.4 Depth and Z: the other packets

| packet (opcode) | Mesa | XML | ver 42 vs 71 | yakogl 7.1 |
|---|---|---|---|---|
| `DEPTH_OFFSET` (106) | prepacked at CSO creation (`S:97-101`): `depth_offset_factor = offset_scale`, `depth_offset_units = offset_units`, `limit = offset_clamp`. The state tracker passes `OffsetUnits` unscaled (`SR:160-163`). Emitted on a rasterizer change with `offset_tri` (`E:407-420`) | `X:894`: `Limit` float, units and factor f187 | **42 only**: a second packing with `units * 256` for a Z16 buffer (`S:103-112`, chosen at `E:409-414`). 7.1 has one packing | **emitted.** Rust: `src/v3d/draw71.rs:1495-1497` (`f187` keeps the top 16 bits of the f32, as Mesa's packer does: `util_bitpack_uint(fui(..) >> 16, ..)`, `GP:317`). C: `driver/src/v3d/v3d_job71.c:497-500`. `limit` is 0, because GL ES has no offset clamp (`src/v3d/glue71.rs:502`) |
| `CLIPPER_Z_SCALE_AND_OFFSET` (111) | `E:480-488` | `X:929` | none | **emitted** (C `driver/src/v3d/v3d_job71.c:531`) |
| `CLIPPER_Z_SCALE_AND_OFFSET_NO_GUARDBAND` (112) | **71 only**: chosen instead of 111 when `fabsf(scale[2]) < 0.01f`, with the same Z scale and offset (`E:464-478`) | `X:934` (min_ver 71) | 7.1 only | **emitted** for a finite \|Z scale\| under 0.01, as Mesa does. Rust: `clipper_z_no_guardband` and `StatePackets71::clipper_z_packet` (`src/v3d/draw71.rs:1603`, `:1386`). C: `driver/src/v3d/v3d_job71.c:525-529`, which refuses a Z scale that is not finite (`:517`); the Rust table refuses a depth range that is not finite as `ViewportNotFinite` (`src/v3d/draw71.rs:1529`). Pinned as bytes against Mesa by `tests/v3d71_depth_noguardband.rs` |
| `CLIPPER_Z_MIN_MAX_CLIPPING_PLANES` (109) | `E:489-493`, `util_viewport_zmin_zmax(.., clip_halfz)` | `X:914` | none | **emitted** (C `driver/src/v3d/v3d_job71.c:537`, Rust `src/v3d/draw71.rs:1509`). Our viewport transform is the -1..1 one only (`viewport_xform`, `src/v3d/draw71.rs:1320`), as GL's is |
| `DEPTH_BOUNDS_TEST_LIMITS` (93) | not emitted by the Gallium driver | `X:826` (min_ver 71) | 7.1 only | not emitted (no GL ES state) |
| `POINT_SIZE` (104) | `max(point_size, 0.125)` (HW-2726, `S:90-93`). Emitted on a rasterizer change, or on every draw at ver 42 (`E:432-437`) | `X:886` | how often it is emitted | **emitted by C** with 1.0 (`driver/src/v3d/v3d_job71.c:505-507`). `PointSize` spec in Rust (`src/v3d/draw71.rs:986`), not in `StatePackets71` |
| `LINE_WIDTH` (105) | `v3d_get_real_line_width` (`C:207-220`): under smoothing `floorf(sqrt2 * w) + 3`. The state tracker clamps the width (`SR:244-249`) | `X:890` | none | **emitted by C** with the GL core's width (`driver/src/v3d/v3d_job71.c:508-510`). `LineWidth` spec in Rust (`src/v3d/draw71.rs:1007`), not in `StatePackets71` |

The viewport and clip packets belong to the group but are not fragment ops:
`CLIP_WINDOW` (`E:259`, `X:900`), `CLIPPER_XY_SCALING` (42: 1/256 pixel,
`X:919`, `E:446-452`; 71: 1/64 pixel, `X:924`, `E:454-461`) and
`VIEWPORT_OFFSET` (`E:495-522`, `X:907`). All three are emitted by draw71 and
the C builder. The 7.1 rasterization rules are docs/notes/v3d71-raster.md.

### 2.5 Field by field: which GL state sets which field

All Mesa lines are in Mesa 26.2.1 (letters of section 0). XML names are those
of `third_party/mesa-26.2.1/src/broadcom/cle/v3d_packet.xml`. "ver" means the
field is the same at 4.2 and 7.1 unless a branch is named.

**`BLEND_CFG`** (`X:787` at 7.1; `E:105-123`). Fields are set per target `i`
by `st_update_blend`: a target gets `blend_enable` only if `GL_BLEND` is on
for it, it is not an integer draw buffer and its colour mask is not 0
(`SB:281-284`, `SB:290`); without `GL_ARB_draw_buffers_blend` the target uses
the state of buffer 0 (the loop's `j`, `SB:281`, raised to `i` at `SB:287-288`
only with the extension).

| XML field | gallium field | GL state | Mesa |
|---|---|---|---|
| `Render Target Mask` | the `rt_mask` argument | the target(s) the packet covers (section 2.1) | `E:106`; 7.1: 8 bits, 4.2: 4 bits (`X:777`, `X:787`) |
| `Color blend mode` | `rgb_func` | `glBlendEquation[Separate]` RGB | `SB:291-292`, `E:108` |
| `Color blend src factor` / `dst factor` | `rgb_src_factor` / `rgb_dst_factor` | `glBlendFunc[Separate]` SrcRGB / DstRGB; `ONE`, `ONE` for MIN and MAX | `SB:294-304`, `E:109-114` |
| `Alpha blend mode` | `alpha_func` | equation A | `SB:307-308`, `E:116` |
| `Alpha blend src factor` / `dst factor` | `alpha_src_factor` / `alpha_dst_factor` | SrcA / DstA; `ONE`, `ONE` for MIN and MAX | `SB:310-321`, `E:117-122` |

For a target without alpha the state tracker also rewrites the factors with
`fix_xrgb_alpha` when `_BlendForceAlphaToOneDraw` is set (`SB:323-328`), and
`v3d_factor` rewrites the destination-alpha factors again (`E:57-64`,
`E:73-76`); the two agree for the RGB8 row.

**`BLEND_ENABLES`** (`X:773`; `E:525-569`): `Mask` is the `blend_enables` bit
set of the targets that passed the test above; it is 0 when no target blends
(`E:564-568`, the same branch as software blend).

**`COLOR_WRITE_MASKS`** (`X:804`; `E:571-585`): nibble `i` is
`~glColorMask(i) & 0xf` (`E:83-92`). The state tracker promotes an RGB mask
`0x7` to `0xf` for an RGB draw buffer (`SB:258-260`), so an RGB8 target that
writes R, G and B carries `0xf` in `ColorMask` and a clear nibble.
Independent blend is requested when the masks or blend state differ per
target (`SB:239-247`).

**`BLEND_CONSTANT_COLOR`** (`X:797`): `Red`, `Green`, `Blue`, `Alpha` (F16)
from `glBlendColor` unclamped (`SB:359`), through `v3d_set_blend_color`
(`S:49-59`, `_mesa_float_to_half`), emitted when the blend colour is dirty
(`E:587-598`). R and B swap under `swap_color_rb` (`E:589-595`), which
26.2.1 never sets (section 2.1).

**`STENCIL_CFG`** (`X:761`; `S:224-264`, `E:600-619`): `Stencil Write Mask`
from `glStencilMask[Separate]` (`SD:107`, `SD:118`), `Stencil Test Mask` from
the value mask of `glStencilFunc` (`SD:106`, `SD:117`), `Stencil Test
Function` from its function (`SD:102`, `SD:113`), `Stencil Pass Op`,
`Depth Test Fail Op`, `Stencil Test Fail Op` from `glStencilOp` zpass, zfail,
fail (`SD:103-105`, `SD:114-116`; `translate_stencil_op`, `S:162-175`),
`Stencil Ref Value` from the reference of `glStencilFunc` (`SD:108`, `SD:119`;
patched in at `E:607-608`, `E:615-616`), and `Front Config` / `Back Config`
as in section 2.2. `CFG_BITS.Stencil enable` follows `stencil[0].enabled`,
which is `GL_STENCIL_TEST` on and a stencil buffer present (`SD:100-101`).
The back packet exists only when `_mesa_stencil_is_two_sided` (`SD:110-111`).

**`CFG_BITS` depth fields** (`X:849` at 7.1): `Depth-Test Function` and
`Z updates enable` from `glDepthFunc` and `glDepthMask`, only when
`GL_DEPTH_TEST` is on and the draw buffer has depth bits (`SD:86-91`,
`E:350-361`); `Blend enable` from the blend state (section 2.3).

**`DEPTH_OFFSET`** (`X:894`): `Depth Offset Factor` from `glPolygonOffset`
factor (`SR:162`, `S:98`), `Depth Offset Units` from its units (`SR:161`,
`S:99`), `Limit` from `OffsetClamp` (`SR:163`, `S:100`; 0 in GL ES). The
enable is `CFG_BITS.Enable Depth Offset` = `offset_tri` =
`GL_POLYGON_OFFSET_FILL` (`SR:160`).

### 2.6 Sample state

`SAMPLE_STATE` (`X:817`, code 91: `Coverage` f187 at bit 16, `Mask` 4 bits).
Mesa emits it when `V3D_DIRTY_SAMPLE_STATE` is set (`E:728-735`) with
`Coverage` 1.0 always ("`SampleCoverage` was handled at the frontend level by
converting to sample_mask", `E:730-731`) and `Mask = job->msaa ? sample_mask :
0xf` (`E:734`). `sample_mask` comes from `st_update_sample_state`
(`SM:113-141`): under multisampling it is the `glSampleCoverage` bits and
`glSampleMaski` (`SM:119-136`); `v3d_set_sample_mask` keeps its low four bits
(`S:71-75`, `V3D_MAX_SAMPLES` 4, `L:41`). The same group's
`CFG_BITS.Rasterizer Oversample Mode` uses `sample_mask != 0xf`
(`E:332-334`). It is not a 7.1 difference. yakogl: the C builder writes
`Coverage` 1.0 and `Mask` 0xf, every draw (`driver/src/v3d/v3d_job71.c:609-612`), which
equals Mesa's single-sample packet. A multisampled draw is refused.

## 3. The gap against draw71 and the C builder

Rust's `StatePackets71` (`src/v3d/draw71.rs:1294-1310`) holds `CLIP_WINDOW`,
`CFG_BITS`, `DEPTH_OFFSET`, the three clipper packets, `VIEWPORT_OFFSET`,
`BLEND_ENABLES`, `BLEND_CFG`, `COLOR_WRITE_MASKS`, `STENCIL_CFG` and
`EarlyZ71`. The C builder writes those and also `POINT_SIZE`, `LINE_WIDTH`,
`BLEND_CONSTANT_COLOR`, the varying-flag packets, `SAMPLE_STATE`,
`TRANSFORM_FEEDBACK_SPECS` and `OCCLUSION_QUERY_COUNTER`. In order of
weight, what differs from Mesa:

* **G1 (fixed at `a6719ad9b`). `Z updates enable` under `GL_EQUAL` in the C job.**
  fill71 used to hand the C builder `depth_writemask = depth_test && depth_write`
  instead of draw71's `cfg.z_updates_enable`, so the C job wrote 1 under
  `GL_EQUAL` with the depth mask on where Mesa and `draw71::translate` write 0.
  It now takes `pk.cfg.z_updates_enable` (`src/v3d/fill71.rs:1052`), as Mesa
  does, and the C job's `Z updates enable` is the same as Mesa's.
  `tests/v3d71_job71_cfgbits.rs` pins the state the C builder reads, and
  `tests/v3d71_cjob_fragstate.rs::depth_equal` and `::depth_less` pin the C
  job's output bytes (`CFG_BITS`) against Mesa's `gl_depthfuncs.clif`.
* **G2 (fixed, `tests/v3d71_fragops_gaps.rs`). Mixed alpha MRT without
  independent blend.** Mesa writes two `BLEND_CFG` packets (`E:540-558`).
  draw71 now does the same (`split`, `src/v3d/draw71.rs:1535`): the targets
  without alpha get target 0's equation through `v3d_factor` with
  `dst_alpha_one` (`dst_alpha_one_factor`, `src/v3d/draw71.rs:1421`), the
  others the GL factors, masks `0xff & bits` and `0xff & ~bits`, in Mesa's
  order. The C builder writes them from `v3d_job71_state`'s per-target form
  (`per_rt`, `blend_cfg[]`, `n_blend_cfg`, `blend_enables`, `write_masks`;
  `driver/src/v3d/v3d_job71.h:196`), which fill71 fills only when the
  one-state form cannot carry the packets (`per_rt`,
  `src/v3d/fill71.rs:978`), so every other draw's bytes are unchanged.
  fill71's `REF_RGB_BLEND_ALPHA` is gone. glue71 rewrites the factors only
  when no colour target of the frame has alpha
  (`src/v3d/glue71.rs:446`); before, it rewrote them from attachment 0's
  alpha bits alone, which gave an RGBA8 target after an RGB8 attachment 0
  `ONE` for `DST_ALPHA`. A framebuffer with no alpha at all keeps one
  packet and draw71's `BlendReadsMissingAlpha` for factors that were not
  rewritten (`tests/v3d71_draw.rs` pins it). The test pins the C job's
  `BLEND_ENABLES`, `BLEND_CFG` list, `CFG_BITS.Blend enable` and
  `COLOR_WRITE_MASKS` for RGBA8/RGB8 mixes of two to four targets and four
  equations (destination alpha, `SRC_ALPHA_SATURATE`, none, MIN/MAX)
  against Mesa's emit code written out from `E:34-123`, `E:525-585`,
  `S:148-156` and `S:548-561` (no R-a dump exists yet), and against
  draw71's packed bytes. One difference is kept and asserted: an RGB8
  target's `COLOR_WRITE_MASKS` nibble disables A (fill71's choice: its
  RGBA8 storage keeps alpha 1), where Mesa writes A as the GL mask says
  (its state tracker even promotes an RGB mask to RGBA there, `SB:258-260`).
  Not run on a board. The C job's bytes for this are also pinned against
  Mesa's packets in `tests/v3d71_cjob_fragstate_gaps.rs` (`g2_mixed_alpha_targets_are_mesas_two_blend_cfg`:
  Mesa's two `BLEND_CFG` for up to eight targets, with fill71's kept A
  nibble asserted).
* **G3 (partly fixed, `tests/v3d71_fragops_gaps.rs`). Independent blend
  and per-target colour masks.** draw71 models both. The C builder now has
  the per-target form (G2), and fill71 uses it for masks that differ only
  by the alpha a format lacks (`mixed_alpha_mask`, `src/v3d/fill71.rs:953`;
  an RGBA8 and an RGB8 target under one GL mask, refused as `REF_ONE_MASK`
  before) and for independent blend whose packets differ after each
  target's `dst_alpha_one` (`E:535-539`; draw71 used to refuse a target
  without alpha there). Still open: GL masks or blend states that differ
  per target stay refused (`REF_ONE_BLEND`, `REF_ONE_MASK`);
  `tests/v3d71_fill.rs` pins those refusals, so lifting them changes that
  test. With independent blend and equal targets the C job still writes
  one `0xff` packet where Mesa writes one per target (same pixels). GL ES
  3.0 has no per-target blend (that is `GL_EXT_draw_buffers_indexed` / ES
  3.2). The per-target colour mask is reachable only through the GL core's
  `per_target_mask`. Byte pins in `tests/v3d71_cjob_fragstate_gaps.rs`:
  `g3_independent_blend_is_mesas_per_target_blend_cfg` and
  `g3_equal_targets_are_mesas_one_blend_cfg` pass. Two tests assert what is
  still open and are `#[ignore]`d:
  `g3_differing_gl_masks_are_mesas_per_target_nibbles` (differing GL masks
  are refused, `REF_ONE_MASK`) and `g3_unused_targets_are_masked_as_mesa_does`
  (under independent blend the nibbles of targets without a buffer are left
  0, Mesa disables them; no pixel differs). The "one `0xff` packet where
  Mesa writes one per target" statement above is superseded by
  `g3_equal_targets_are_mesas_one_blend_cfg`, which pins Mesa's one packet.
* **G4. `Enable Depth Offset` and `Enable Reverse Facing Primitive` on
  point and line draws** (section 2.3). The C bits differ from Mesa's. GL
  ES polygon offset applies to polygons only, so the C rule is the GL one.
  What the hardware does with the depth offset bit on a line is not known
  here. Pin it, or match Mesa, when a point or line reference with offset or
  culling on exists (R-c). Byte pins in `tests/v3d71_cjob_fragstate_gaps.rs`: triangles with
  polygon offset and culling (`CFG_BITS`, `DEPTH_OFFSET`) are Mesa's
  (`g4_triangles_offset_and_culling_are_mesas`), and so are points and lines
  without offset and without back culling
  (`g4_points_and_lines_without_offset_or_back_cull_are_mesas`). The two
  differences stay and are asserted by `#[ignore]`d tests:
  `g4_points_and_lines_depth_offset_is_mesas` (Mesa sets `Enable Depth
  Offset` from `offset_tri` for every primitive and emits `DEPTH_OFFSET`;
  fill71 passes `offset_tri` only for polygons, so the C job writes 0 and no
  `DEPTH_OFFSET`) and `g4_points_and_lines_reverse_facing_is_mesas` (Mesa's
  `Enable Reverse Facing Primitive` is `!(cull_face & BACK)` for every
  primitive; fill71 tests for a polygon first). Nothing draws differently on
  a point or line from the second; the first's hardware effect is unknown.
* **G5. Blend constant colour range.** glue71 clamps to 0..1. Mesa's state
  tracker passes the unclamped colour (`SB:359`), and the halves are not
  clamped (`S:55-56`). GL ES 3.0 clamps `glBlendColor` arguments (ES 3.0
  4.1.7) and yakogl clamps them (`src/gl/state.rs` and glue71's
  `blend_color`), so for an out-of-range colour the two do **not** write the
  same bytes: Mesa passes the unclamped colour, so `glBlendColor(2, -0.5,
  1.5, 0.25)` is the halves `0x4000 0xb800 0x3e00 0x3400` in Mesa and
  `0x3c00 0 0x3c00 0x3400` here. That is a kept difference, not a "no gap
  for ES" case. Byte pins in `tests/v3d71_cjob_fragstate_gaps.rs`: `g5_gl_blend_constant_colour_is_the_dumps`
  (gl_blend's `glBlendColor(0.25, 0.5, 0.75, 0.5)` equals the dump's
  `BLEND_CCOLOR`) and `g5_halves_are_mesas_float_to_half` (fill71 does not
  clamp, and any colour it is handed becomes Mesa's halves) pass;
  `g5_out_of_range_blend_colour_is_mesas` asserts Mesa's bytes through glue71
  and is `#[ignore]`d, because matching would need both clamps removed.
* **G6. No gap**, listed so that no one adds them: `Z Clipping mode`
  `ZERO_TO_ONE`/`NONE`, `Z Clamp`, `Depth Bounds`, `Line Rasterization` perp
  end caps, wireframe and point fill, the provoking vertex, the 4.2 Z16
  `DEPTH_OFFSET`, `swap_color_rb`, and software blend for dual source. GL ES
  3.0 has no state for any of them.
* **G7. Not refused yet:** a blend on a target format without TLB blend
  (Mesa's `v3d_fb_needs_soft_blend`, `S:515-525`). The 7.1 colour rows are
  RGBA8, RGB8 and SRGB8_ALPHA8 (`src/v3d/fill71.rs:259-261`), and all three
  blend in the TLB, so nothing reaches it today. A float or integer colour
  row added to fill71 must decide it (integer formats never blend in GL).
  Byte pins in `tests/v3d71_cjob_fragstate_gaps.rs`:
  `g7_every_colour_row_blends_in_the_tlb_as_mesas` (the render list's
  `Internal Type and Clamping` of each row is Mesa's and the blend packets
  are Mesa's TLB ones) and `g7_no_other_colour_format_reaches_the_c_job`
  (float, integer and packed colour formats are refused by fill71 before any
  packet).
* **G8. Dirty tracking.** The C builder emits all packets on every draw
  (section 1). Rendering is the same. The state in effect at every draw of
  gl_blend, gl_blendsub and gl_depthfuncs is Mesa's byte for byte
  (`g8_state_at_every_draw_is_mesas` in `tests/v3d71_cjob_fragstate_gaps.rs`) and the
  C job emits every group once per draw (`g8_the_c_job_emits_every_group_at_every_draw`),
  so only the packet sequence differs: `g8_packet_sequence_is_mesas` asserts
  Mesa's sequence and is `#[ignore]`d until `v3d_job71.c` skips a group equal
  to the one in effect.

## 4. How refs71b and compose71d split

Both items are merged. This section is the split as they did it and what is
still open, for the follow-up items.

**refs71b (references only, no back-end code; `9e8c8fc9`).** Mesa 7.1 CLIF
dumps of GL shapes from `tools/v3d/pi5/src/gl_shapes.py`, built against Mesa
with `build-v3d` on a host (tools/v3d/README.md; no board). gl_shapes.py
names its shapes `blend`, `blendsub`, `depthfunc`, `depthfuncs`,
`stencilops`, `colormask`, `writemask`, `mrt4`, `mrt8`, `indexed`,
`instanced`, `prims`, `primswide`; the dumps carry the `gl_` prefix
(`tools/v3d/pi5/gl_blend.clif` ...). The fragment-op shapes are `gl_blend`
(equations and one `glBlendColor`), `gl_blendsub` (SUBTRACT, REVERSE_SUBTRACT,
MIN, SRC_ALPHA_SATURATE), `gl_depthfunc`, `gl_depthfuncs` (every function
with the mask on, then LESS with it off), `gl_stencilops`, `gl_colormask`,
`gl_writemask` and `gl_mrt4`/`gl_mrt8`. The primitive shapes are
`gl_indexed`, `gl_instanced`, `gl_prims` and `gl_primswide`. The four references below were listed as missing CLIF dumps. Their Mesa
source is settled here, so a dump of each shape only has to confirm the
bytes. Every line is Mesa 26.2.1 through a section-0 letter (`E`, `S`, `SR`,
`SB`, `C`, `P` are checked against the cached tree):

| ref | shape to add to gl_shapes.py | for | Mesa source, packet and field it settles |
|---|---|---|---|
| R-a | an RGBA8 + RGB8 MRT, blend on without independent blend, `GL_DST_ALPHA` factors | G2 | `BLEND_ENABLES` once (`E:528-530`), then, without `independent_blend_enable`, when `blend_dst_alpha_one` is non-empty and has fewer bits than `job->nr_cbufs` (`E:540-541`): two `BLEND_CFG` packets from `emit_rt_blend` with rt 0's state, the first for the targets in `blend_dst_alpha_one` with `dst_alpha_one` true, the second for the others with it false (`E:551-558`). The mask is the packet's `render_target_mask` field. `blend_dst_alpha_one` bit i is set for a colour buffer whose format's alpha swizzle is `PIPE_SWIZZLE_1` (`S:548-561`, set at `set_framebuffer_state`). The factor rewrite is in `v3d_factor` (`E:34-80`) |
| R-b | an RGB8 target with `GL_DST_ALPHA`/`GL_ONE_MINUS_DST_ALPHA`/`GL_SRC_ALPHA_SATURATE` | G2 (the single-target half, which glue71 already does) | the same `v3d_factor`: with `dst_alpha_one`, `DST_ALPHA` gives `V3D_BLEND_FACTOR_ONE` (`E:57-60`), `INV_DST_ALPHA` gives `ZERO` (`E:61-64`) and `SRC_ALPHA_SATURATE` gives `ZERO` (`E:73-76`). One `BLEND_CFG` is emitted when all targets or none have the bit (`E:559-562`); the factors reach the `rgb_*`/`alpha_*` factor fields at `E:110-122` |
| R-c | `glPolygonOffset(f, u)` with non-zero factor and units on a triangle, then a line and a point draw with `GL_POLYGON_OFFSET_FILL` and `GL_CULL_FACE` on | G4, and the `DEPTH_OFFSET` values | `CFG_BITS` `Enable Depth Offset` is `rasterizer->base.offset_tri` for every primitive, with no test of the reduced primitive (`E:321-322`); the state tracker sets `offset_tri` from `Polygon.OffsetFill` only (`SR:158-160`). `Enable Forward Facing Primitive` is forced on for lines and points (`E:305-310`); `Enable Reverse Facing Primitive` is `!(cull_face & BACK)` with no primitive test (`E:311-313`). `DEPTH_OFFSET` is emitted only when the rasterizer is dirty and `offset_tri` is set (`E:407-408`): factor `offset_scale`, units `offset_units`, `limit` `offset_clamp` (`S:97-100`); on 4.2 with a Z16 buffer the units are times 256 (`E:409-414`, `S:107-110`), at 7.1 never |
| R-d | `glBlendColor` changed between two draws of one job | the per-draw `BLEND_CONSTANT_COLOR` values | `v3d_set_blend_color` stores the colour as four halves (`S:49-58`, `_mesa_float_to_half`) and sets `V3D_DIRTY_BLEND_COLOR`; `BLEND_CONSTANT_COLOR` is emitted when that bit is set, red and blue swapped when `swap_color_rb` (`E:587-597`). The state tracker passes the unclamped colour (`SB:355-361`). A new job sets every dirty bit (`J:436`), so each job starts with one packet; a draw also sets the bit when the fragment shader's blend-constant uniform is used (`U:507-512`) |

The lines
were read in the cached Mesa 26.2.1 tree; no dump was run for them. R-a to
R-d were found; none is missing.

**compose71d (composition and pins, host tests only; `8bc24775`,
`5edb3140b`).** It composes the pure 7.1 modules (`attr71`, `rt71`, `draw71`,
`frame71`, `prim71`) and compares them with refs71b's dumps:
tests/v3d71_compose4.rs (`gl_blend`, `gl_depthfunc`, `gl_stencilops` and the
three primitive shapes) and tests/v3d71_compose5.rs (`gl_blendsub`,
`gl_depthfuncs`, `gl_primswide`; it runs `depth_equal_z_updates_off` with the
mask on; its `gap_*` tests pack `LINE_WIDTH`, `POINT_SIZE` and `BLEND_CCOLOR`
with the reference's values and compare the bytes with the dumps' packets).
Next to it, tests/v3d71_job71_fixed.rs (`03d3a80e9`) compares the C builder's
`POINT_SIZE`, `LINE_WIDTH`, `BLEND_CONSTANT_COLOR`, `SAMPLE_STATE` and flag
packets with the same dumps, and its `PINNED` value-difference list is empty:
at every draw of those three shapes the C job's values are Mesa's.
tests/v3d71_stencilops.rs compares `STENCIL_CFG` per draw. compose71d does
not reach the C job's copies of the draw71 packets; G1 was in that hole and is now pinned by tests/v3d71_job71_cfgbits.rs (the state the C builder reads) and byte for byte by tests/v3d71_cjob_fragstate.rs (`depth_equal`, `depth_less`; also `gl_defaults`, `blend_src_alpha_one_minus_src_alpha`, `color_mask_red_alpha` for `BLEND_ENABLES`, `BLEND_CFG`, `COLOR_WRITE_MASKS`). It asserts no gap other than G1. tests/v3d71_fragops_gaps.rs pins G2 and the closed part of G3 (section 3); tests/v3d71_cjob_fragstate_gaps.rs byte-pins the C job's G2 to G5, G7 and G8 against Mesa's packets (table below).

Each follow-up item should touch one side: a reference item adds a dump and
changes no code, and a composition item changes fill71 or the C builder and
adds the test that pins it against the dump. Each new pin is a new
`tests/v3d71_*` file:

| test | what it pins | needs |
|---|---|---|
| `tests/v3d71_job71_cfgbits.rs` | the C job's `CFG_BITS`, `BLEND_ENABLES`, `BLEND_CFG`, `COLOR_WRITE_MASKS`, `STENCIL_CFG` and `DEPTH_OFFSET` at every draw of `gl_blend`, `gl_blendsub`, `gl_depthfunc`, `gl_depthfuncs` and `gl_stencilops` through glue71 and fill71, with job71_fixed's harness. It is the state-level pin of G1 (fixed at `a6719ad9b`): it checks the depth write mask the C builder reads; the packet bytes the C job emits are pinned by `tests/v3d71_cjob_fragstate.rs` | no new reference |
| `tests/v3d71_cjob_fragstate.rs` | the bytes the C job writes for `CFG_BITS`, `BLEND_ENABLES`, `BLEND_CFG` and `COLOR_WRITE_MASKS` at one draw, decoded from the binning list and compared with Mesa's dumps or draw71's packed bytes: `gl_defaults`, `depth_less`, `depth_equal`, `blend_src_alpha_one_minus_src_alpha`, `color_mask_red_alpha`. It is the byte pin of G1 (fixed at `a6719ad9b`); G2 to G5, G7 and G8 are pinned by `tests/v3d71_cjob_fragstate_gaps.rs` | no new reference |
| `tests/v3d71_fragops_gaps.rs` | G2 and G3's closed part: the C job's `BLEND_ENABLES`, every `BLEND_CFG` before the draw, `CFG_BITS.Blend enable` and `COLOR_WRITE_MASKS` on RGBA8/RGB8 mixes, against Mesa's emit code written out from R-a and R-b's lines and against draw71's packing; glue71's rewrite rule; the refusals G3 keeps | R-a's dump would replace the written-out emit code |
| `tests/v3d71_cjob_fragstate_gaps.rs` | the bytes of the C job's binning list for G2 (`g2_*`), G3 (`g3_*`), G4 (`g4_*`), G5 (`g5_*`), G7 (`g7_*`) and G8 (`g8_*`), against Mesa's dumps (gl_blend, gl_blendsub, gl_depthfuncs) or Mesa's emit code written out with the XML; the differences that remain are `#[ignore]`d tests that assert Mesa's bytes (G3's differing masks and unused-target nibbles, G4's point and line offset and reverse facing, G5's out-of-range colour, G8's packet sequence) | no new reference |
| `tests/v3d71_blend_dstalpha.rs` (not in the tree: removed or never committed; its R-a/R-b part is `tests/v3d71_fragops_gaps.rs`) | R-b's factors through glue71 and fill71; R-a's two packets once the C builder writes them (an `#[ignore]` gap test until then) | R-a, R-b |
| `tests/v3d71_depthoffset.rs` (not in the tree: removed or never committed) | R-c's `DEPTH_OFFSET` (f187 units and factor, `limit` 0) and the point and line `CFG_BITS` bits (G4), with draw71 and the C job side by side | R-c |
| `tests/v3d71_blendcolor.rs` (not in the tree: removed or never committed) | R-d's per-draw `BLEND_CONSTANT_COLOR` from the C job, and glue71's clamp (G5) | R-d |
| `tests/v3d71_cfgbits_gles.rs` (not in the tree: removed or never committed) | `Z Clipping mode` 1, `Z Clamp` 0, `Depth Bounds` 0, `Line Rasterization` 0, provoking vertex 0 in every draw of every `tools/v3d/pi5/gl_*.clif` (a guard for G6) | none |

## 5. Not decided here (decisions for the owner or a later item)

* Whether `StatePackets71` should hold `POINT_SIZE`, `LINE_WIDTH` and
  `BLEND_CONSTANT_COLOR` (`3f499a50` gave them packet specs). Mesa emits all
  three in this group (`E:432-443`, `E:587-598`).
* Whether early-Z is enabled at 7.1. That needs `ez_state` (`S:189-218`),
  `v3d_update_job_ez` (`D:918`) and the render list's direction (`R:729-748`),
  plus G1, which is fixed at `a6719ad9b`.
* Whether the four Gallium driver files are vendored under `third_party/`
  (the owner's call, section 0).

## 6. Open

What this note leaves unanswered:

* No packet byte was run through Mesa's pack code for this note. The field
  lists come from the XML and the emit sites. The bytes are pinned by the
  refs71b dumps and the tests named in section 4, not here.
* Hardware behaviour of `Enable Depth Offset` on a line or point draw, and of
  `Enable Reverse Facing Primitive` there (G4), is not known. No board run
  covers it; the host pins are `g4_*` in `tests/v3d71_cjob_fragstate_gaps.rs`.
* What the 7.1 `Z updates enable` bit does under early-Z is not known; Mesa
  clears it under `GL_EQUAL` for the Z-update reason in `SD:90`, not for a
  documented hardware one (G1, fixed at `a6719ad9b`).
* The C job now writes Mesa's two `BLEND_CFG` for a mixed alpha MRT (G2).
  The bytes are pinned on the host against Mesa's emit code
  (`g2_mixed_alpha_targets_are_mesas_two_blend_cfg` in
  `tests/v3d71_cjob_fragstate_gaps.rs`); no board run and no R-a dump has
  confirmed them yet.
* The four Gallium files are not vendored (section 0), so every `E:`, `S:`,
  `D:`, `R:`, `C:` and `SD:`/`SR:`/`SB:`/`SM:` line is checkable only against
  the cached tree or the 26.2.1 tag. A different Mesa tag moves them.
