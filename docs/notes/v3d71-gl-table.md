<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# V3D 7.1 GL table: the P9 figures and how a build selects it

The P9 figures for the 7.1 `src/v3d` back-end table (the 7.1 shader record
and draw index, the limits, `Clear Render Targets`, TFU `IOC`) and how a
build selects 7.1.

Design note of ROADMAP stage 5, step P9 (`docs/notes/pre-study-rpi5.md`,
section 8, the P9 row at line 620): the `src/v3d` back-end table for the
Raspberry Pi 5 (BCM2712 D0, V3D 7.1.10), done when the first six gl_test
cases run on the board. It is written before the code so that the items that
build it (the C job builder, the Rust table, the Zephyr side, the image) can
run side by side. Nothing here is a board measurement; each figure is read
from a file and cited. Two prefixes:

- `M:` is `third_party/mesa-26.2.1/src/broadcom/` (vendored: `cle/`,
  `common/`, `clif/`, `qpu/` only). `X:` is `M:cle/v3d_packet.xml`.
- Mesa's `src/gallium/drivers/v3d/` (`v3dx_rcl.c`, `v3dx_tfu.c`,
  `v3dx_draw.c`) and `common/v3d_tfu.h` are **not** vendored. Where this note
  cites them it cites the line the repository's own notes and C sources already
  took from the Mesa 26.2.1 tree (named in each row), never a fresh reading.

Read first: `docs/notes/pi4-v3d-bringup.md` ("gl_test on the V3D", line
324), `driver/docs/rpi5-v3d71-facts.md` (sections 1, 2, 12, 14),
`docs/notes/pre-study-rpi5.md` sections 3, 6 and 9,
`docs/online-shaderc/v3d-backend.md` ("M6: the GL core on the V3D", line 1382)
and `docs/notes/v3d71-backend.md`.

## 1. What exists and what P9 adds

| Piece | State on `origin/main` (8248c9347) |
|---|---|
| The 4.2 table | `yakogl_backend_v3d` (`src/v3d/backend.rs:7556`), chosen by `g_backend` for `gpu-v3d` (`src/backend.rs:40-42`, the pick `v3d_table` is `src/v3d/mod.rs:43-52`); the module is cfg-gated by `gpu-v3d` (`src/v3d/mod.rs:11`) |
| 4.2 job builder | `driver/src/v3d/v3d_job.c`, `v3d_frame.c` (one generation per translation unit, `V3D_CL_VER` 42 by default: `driver/src/v3d/v3d_frame.h:25-26`, `v3d_cl.h:88-92`) |
| 7.1 packets and frame | `v3d_cl.h` with `-DV3D_CL_VER=71`; the 7.1 triangle frame `driver/src/v3d/v3d_frame71_tri.c` (declared `v3d_frame.h:294-337`); texture state `v3d_tex71.*`; TFU `v3d_tfu71.*`; the 7.1 job builder `driver/src/v3d/v3d_job71.{c,h}` (checked by `tools/v3d/check71.d/job71.sh` against Mesa's 7.1 references, G1 included, section 5) |
| 7.1 compiler | the `*71.rs` files under `src/shaderc/online/v3d/`; host checks `tools/v3d/check71.d/`, `tests/v3d71_*.rs` |
| 7.1 on the board | `v3d_triangle` PASS with Mesa's shaders and ours (`cbf65c141:tools/cts/RESULTS.md`, "V3D 7.1: Raspberry Pi 5 on Zephyr") |
| `src/v3d/**` for 7.1 | pure modules only, each host-tested through `#[path]` in its test and now in `src/v3d/mod.rs` under `gpu-v3d71` (`:22-32`, the `pub mod` lines from `:55`), and still each host-tested through `#[path]` in its test: `attr71.rs` (`tests/v3d71_attr.rs`), `rt71.rs` (`v3d71_rt.rs`), `draw71.rs` (`v3d71_draw.rs`), `frame71.rs` (`v3d71_frame.rs`), `ident71.rs` (`v3d71_ident.rs`), `format71.rs` (`v3d71_fmt.rs`), `sampler71.rs` (`v3d71_sampler.rs`). The table itself (`table71.rs`, `yakogl_backend_v3d71`), `ffi71.rs`, `backend71.rs` and the `gpu-v3d71` feature (`Cargo.toml:177`) are merged |

How the Pi 4 did the same step (`pi4-v3d-bringup.md`, "gl_test on the V3D",
line 324): one `v3d_gl_test` image, the list 5, 58, 59, 66, 67, 102 on one
context, a clear quad (`COLOR_WRITE_MASKS`) for scissored, stencil-masked and
colour-masked clears; **4 of 6** at first, 59 and 67 refused by name (the Pi 5 passes all six, section 5). The
cases in `driver/tools/pvrlab/gl_test.c`: 5 scissor (`case_scissor` `:2390`), 58 `glClear`
honours the scissor (`case_clearscis` `:8141`), 59 `glClear` honours the write masks (`case_clearmask` `:8213`),
66 `glClear` is not bounded by the viewport (`case_clearvp` `:9281`), 67 what a framebuffer
object does not have (`case_fbods` `:8763`), 102 a colour clear under a partial
`glColorMask` (`case_maskclear` `:23870`); dispatch `:24897`, `:24972-24981`, `:25014`.

## 2. The P9 items, one by one

| # | 4.2 (what the Pi 4 table does) | 7.1.10 (what the new table does) | Citation |
|---|---|---|---|
| 1 | GL Shader State Record: **36 bytes** (last field, Coordinate Shader Uniforms Address, at byte 32). Carries the flags "Coordinate/Vertex shader has separate input and output VPM blocks" (bits 10, 11) and "Address of default attribute values" (byte 8). The builder sets `address_of_default_attribute_values = j->defaults` | **32 bytes** (last field at byte 28). Those three fields are gone; adds `Never defer FEP depth writes` (bit 20). Each stage's code, NaN, thread and uniforms-address fields sit 4 bytes lower than in 4.2 (Fragment code at bit 67, not 99). "No prim pack" and the others keep their bit numbers | 4.2: `X:1197-1254`; 7.1: `X:1256-1311`; builder: `driver/src/v3d/v3d_job.c:934` (the emit; `:978` sets the default-attribute address); **7.1 code**: the 32-byte record is reserved 32-byte aligned and emitted as `GL_SHADER_STATE_RECORD_DRAW_INDEX` by `driver/src/v3d/v3d_job71.c:721-765` (reserve `:725`, emit `:728`), compared with Mesa's record in `job71.sh` part (f); `v3d_frame71_tri.c:297-348` (reserve `:298`, emit `:310`) |
| 2 | no variant | **Draw-index variant**, `GL Shader State Record Draw Index`, "exclusive to 2712D0 (V3D 7.1.10)": the same 32 bytes and the same address layout as item 1, but the ID flags are renumbered to add `cs_basevertex` (5), `cs_drawindex` (6), `vs_basevertex` (10), `vs_drawindex` (11): vertex/instance/base-instance of the vertex stage move to 7, 8, 9, and every flag from "Fragment shader does Z writes" on moves up (Z writes 12, early-z 13, real pixel centre W 15 ... Never defer FEP depth writes 23; the plain 7.1 record has them at 8, 9, 12 ... 20). Mesa uses it iff `v3d_device_has_draw_index`: `ver > 71 \|\| (ver == 71 && rev >= 10)`. The Pi 5 board is 7.1.10 (IPREV 10), so **the table uses the draw-index record only**; the plain 7.1 record is for 7.1.2 to 7.1.7, which the table refuses (section 4). Our programs read neither `gl_DrawID` nor `gl_BaseVertex`, so the four new bits are 0 (what `v3d_frame71_tri.c` does) | `X:1313-1375` (comment `X:1313`); `M:common/v3d_device_info.h:94-97`; `driver/src/v3d/v3d_frame71_tri.c:297-348`; board identity `driver/docs/rpi5-v3d71-facts.md:672` (IPREV 10, IPIDX 16, compat_rev 2); **7.1 code**: the same `GL_SHADER_STATE_RECORD_DRAW_INDEX` emit (`v3d_job71.c:728`, the comment above it names `v3d_device_has_draw_index`); the revision rule `IPREV >= 10` is `src/v3d/ident71.rs:13` (`MIN_IPREV`) and `:57-64` (`check`), tested by `tests/v3d71_ident.rs` |
| 3 | A default-attribute-values BO: 16 vec4 slots of `(0,0,0,1.0)` per job, its address in the record | **None.** The record has no field for it, so no BO is allocated, nothing is written and the job has no `defaults` address. Mesa: the BO "is only needed on <= 4.2" | `M:common/v3d_device_info.h:114-121` (`v3d_device_needs_default_attribute_values`: `ver <= 42`); 4.2 builder `driver/src/v3d/v3d_job.c:379-389`, `v3d_frame.c:719`; `v3d_job.h:427` (`defaults`); 7.1 frame already has none: `v3d_frame71_tri.c:297-348`; **7.1 code**: `v3d_job71.c:712` and `:767-771` (no default-attribute buffer; the GFXH-930 dummy record points at the indirect buffer's first byte), `src/v3d/attr71.rs:16-21` and its refusal `:142` ("no default-attribute BO"), `tests/v3d71_attr.rs` |
| 4 | at most **4** render targets, framebuffer at most **4096** px | **8** render targets, **7680** px. The table's limit answers (`max_render_targets`, `max_framebuffer_size` equivalents of `state.rs`'s refusals) read the 7.1 values; `Blend Cfg` takes an 8-bit RT mask and the Store packet's "Buffer to Store" has render targets 4 to 7. 4.2's builder refuses `rts > 4` (`mrt4-v3d-pvr.md:55`); the 7.1 builder lifts that to 8 only when a case needs it (P9's six cases use one target) | `M:common/v3d_limits.h:44` (`V3D_MAX_RENDER_TARGETS(ver)` = `ver < 71 ? 4 : 8`) and `:63` (`V3D_MAX_FRAMEBUFFER_SIZE(ver)` = `ver < 71 ? 4096u : 7680u`); `M:common/v3d_device_info.c:82-83`; `X:787` (7.1 Blend Cfg), `X:491-525` (Store, values at 7.1); **7.1 code**: `src/v3d/rt71.rs:40-47` (`MAX_RENDER_TARGETS` = 8, `MAX_SIZE` = 7680), `check_targets` and `check_size` (`src/v3d/rt71.rs`, `limits` test `tests/v3d71_rt.rs:309`); `driver/src/v3d/v3d_job71.h:67-68` (`V3D_JOB71_MAX_RTS`, `V3D_JOB71_MAX_SIZE`) and `v3d_job71.c:191-216` (`target_ok`) |
| 5 | The 4.2 tile list clears with `CLEAR_TILE_BUFFERS` (two bytes, flags `clear_all_render_targets` and `clear_z_stencil_buffer`), emitted for a clear-only tile list and for the generic one; the Store packet also has a "Clear buffer being stored" bit | **`Clear Render Targets`** (packet 25, **one byte, no fields**) in place of both; the Store's clear bit is not used. Emitted in the first tile only for the initial clear (`do_double_initial_tile_clear`), and in the generic list when `job->clear_tlb`. Z and stencil clear values come from `Tile Rendering Mode Cfg (ZS Clear Values)` (sub-id 1 at 7.1, 2 at 4.2); the colour clear value moves into `Render Target Part1/2/3` | `X:485` (packet), `X:480-483` (4.2's); the store bit stays in the XML, `X:502`; Mesa `v3dx_rcl.c:331-340` and `:646-655` (the 7.1 branch), `:919-923` (ZS values), as read in `docs/notes/v3d71-clear-frame.md:77,84,132`; `pre-study-rpi5.md:186`; 4.2 builder `v3d_job.c:1323-1326`, `:1473-1475`, `v3d_frame.c:200`; **7.1 code**: `v3d_job71.c:1037` (tile list) and `:1167` (first tile of the render list) emit `CLEAR_RENDER_TARGETS`, `src/v3d/rt71.rs:49-51` (`CLEAR_RT_CODE` = 25) and `src/v3d/frame71.rs:262`, `:595` (`OP_CLEAR_RT`, `ClearRt`); the clear in a job that clears nothing is `CLRT` in job71.sh's `gl.allow` |
| 6 | TFU (mipmaps): format and mip count in `ICFG` and `IOA`, output tiled only, TFU registers at 0x400 | TFU at 0x700 with a **new register `IOC`** (0x71c): `DIMTW` bit 0, `NUMMM` at bit 4, output format at bit 12 (raster 0, linear tile 3), stride at bit 16 (padded height in UIF blocks, or raster stride in texels). `ICFG` keeps only the input side and bit 0 = interrupt on completion; `COEF1..3` are always written; raster output works. `IOC` is passed as `args.v71.ioc` | encoders `driver/src/v3d/v3d_tfu71.h:48-53`, `v3d_tfu71.c:171-181`, struct field `v3d_tfu71.h:71`; register `driver/docs/rpi5-v3d71-facts.md:72-76,192`; Mesa `v3dx_tfu.c:165-202` and `v3d_tfu.h:57-67`, as quoted in `v3d_tfu71.c:80-181`; the 4.2 submit has no `IOC` (`driver/src/v3d/v3d_hw.c:541-552`); **7.1 code**: Mesa's own 7.1 `gl_mipgen` job has `IOC` = `0x00086061` (DIMTW 1, NUMMM 6, FORMAT 6, STRIDE 8: `tools/v3d/pi5/gl_mipgen.stdout:2-3`, `tools/v3d/pi5/README.md:318`), and `tools/v3d/tfu71_check.c:579` checks that `v3d_tfu71` builds exactly that word (`:513-541` read the reference, `check71.d/tfu71.sh:44,72`); the constants are in `tools/v3d/tfu71_golden.tsv:11-16` |

Items 1 to 3 are one change in the builder: the shader-state step emits
`GL_SHADER_STATE_RECORD_DRAW_INDEX`, reserves 32 bytes, 32-byte aligned
(`v3d_frame71_tri.c:297-300`), and never calls the default-attribute reserve.
Item 5 is one packet and the clear values moved; items 4 and 6 are limit
constants and a submit struct. The six gl_test cases need 1 to 5; 6 is P10's
mipmap path and is written down here because the table has one 7.1 submit
type for both.

## 3. What P10 needs from the 7.1 table (texture state)

Not built in P9; recorded so the table's shape leaves room for it. The pure
modules below are merged since, and are hooked into the 7.1 table (their
`mod` lines in `src/v3d/mod.rs`, `host-test` builds; each test still
includes its module with `#[path]`): `src/v3d/table71tex.rs` samples every
texture unit a program reads through a tiled copy of the GL core's storage
(texglue71, texfill71, backend71tex's records), binds the black stand-in for
an incomplete texture, and makes `glGenerateMipmap`'s chain with the TFU
(mip71, `v3d_tfu71_pack`, the OSAL's `osal_v3d71_tfu`). The host test is
`tests/v3d71_table_tex.rs` (the records and the TFU job against Mesa's
`gl_tex2d` and `gl_mipgen`); the refusals are `docs/notes/v3d71-refusals.md`
section 10.

| Item | 4.2 | 7.1 | Citation | Module and test |
|---|---|---|---|---|
| TMU Config Parameter 2 | `LOD Query` bit 24, bits 25-31 pad | adds `DIM query` (25) and `Write conversion` (26), pad shrinks to 5 bits. `textureSize` and `textureQueryLod` use the new bits; the uniform words 44-47 rule of `notes/v3d-texture-size-words.md` is unchanged in intent | `X:1560-1574` (4.2), `X:1575-1590` (7.1) | `src/v3d/texstate71.rs:249` (`TmuConfig2`), `:277` (`tmu_config2_word`); `tests/v3d71_texstate.rs:107` checks the bits against the CLE |
| Texture Shader State | `sRGB` (bit 3), `Reverse Standard Border Color` (5), array stride 26 bits at 32 | `Transfer func` 3 bits at bit 2 (none, sRGB, PQ, HLG, BT.1886 variants), `Reverse` kept, **`R/B swap` at bit 32**, array stride **24 bits at 33** (64-byte units), chroma pointers | 4.2: `X:1592-1632`; 7.1: `X:1633-1707` (`:1625`, `:1627` the 4.2/shared bits; `:1691-1692` stride and swap; `:1697-1699` transfer function) | `src/v3d/texstate71.rs:167` (`texture_state`: none or sRGB only, other values refused by name `:202-203`), `:232-238` (`pack_words`: transfer at bit 2, R/B swap at 32, stride at 33), `:29` (`ARRAY_STRIDE_BITS`); `tests/v3d71_texstate.rs:76` (CLE bits), `:203` (RGBA8 2D anchor), `:251` (sRGB anchor), `:260` (2D array) |
| Revision split | one layout | **7.1.2 has no R/B swap bit** and its stride starts at bit 32; Mesa uses the 7.1.5 definition for all. The table therefore refuses revisions below 7.1.5 (section 4) rather than carrying two layouts | `X:1686-1690` | `src/v3d/texstate71.rs:157` (`check_revision`); `tests/v3d71_texstate.rs:273` (refusals) |
| Driver structs | `v3d_tex.*` | `v3d_tex71.h:82-107` (`transfer_func` :96, `r_b_swap` and `reverse` :102, `array_stride_64` :106), unsupported-state refusals `v3d_tex71.h:118-123` (`v3d_tex71_pack_state`, :124) | | field names checked against the header by `tests/v3d71_texstate.rs:166` and `tests/v3d71_gl_tex.rs:463`; C side `tools/v3d/check71.d/tex71.sh` (`tools/v3d/tex71_check.c`) |
| GL texture to record | `texture.rs` | GL target, format, levels to the layout (level 0 on 4 KiB, cube face stride) and the record | | `src/v3d/texture71.rs:531` (`compose`), `:399` (`layout`); `tests/v3d71_gl_tex.rs:328` (composed records equal Mesa's `gl_tex2d`, `gl_texfmt`, `gl_cube`, `gl_mipgen` dumps), `:370` (layout), `:400` (GL state to record) |
| Texture data formats | no BSTC | new values 46 to 63 (BSTC, `rgba10x6`, BT.1886); not needed before ES 3 compressed formats. Per-GL-format TMU answers (transfer function, R/B swap source, swizzle) are tabulated | `pre-study-rpi5.md:198` (`X:271-284`) | `src/v3d/format71.rs:601` (`tmu_format71`), `:61` (`Transfer`); `tests/v3d71_fmt.rs:216` (every GL format answers with its Mesa row), `:250` (sRGB set) |
| Sampler state | `v3d_tex.*` sampler | border colour as 32-bit words, filters, wrap, anisotropy, shadow compare | | `src/v3d/sampler71.rs:256` (`sampler71`), `:323` (`pack`); `tests/v3d71_sampler.rs:48` (CLE positions), `:157` (trilinear), `:198` (border) |
| Mip chain | TFU 4.2 | TFU with `IOC` (item 6). **Board answer: the TFU works on the Pi 5** although its identity reads `TFU: no` (`tools/v3d/pi5/v3d_ident.txt:3`): `rpi5_tfu` PASS, one mip-chain job, levels 1-6 equal the 2x2 box filter, done by `TFUC` in 10 us, `IOC` 0x00086061, `HUB_IDENT1` 0x00081117 bit 17 = 0 (`2978efde9:tools/cts/RESULTS.md:729`; `tools/probes/rpi_5/rpi5_tfu/README.md:147-165`). Bit 17 does not gate the TFU on 7.x. `glGenerateMipmap` on 7.1 therefore goes through the TFU | section 2 item 6, section 6 | plan: `src/v3d/tfuplan71.rs:379` (`plan`; `ioc_mm` `:430`, `IOC_NUMMM_SHIFT` `:26`); `tests/v3d71_tfuplan.rs:68` (256x256 full chain, `ioc_mm` = 1 \| 8<<4 `:73`), `:106` (refusals), `:28` (constants equal the C header); C words: `tools/v3d/check71.d/tfu71.sh` (`tools/v3d/tfu71_check.c:579`, `IOC` 0x00086061) |
| Cube map (U8) | non-seamless on 4.2 (`docs/v3d-noseamless-cube.md`) | seamless filtering is the first cube case; the record has no cube or seamless field, so the table predicts a seamless TMU and refuses a non-seamless request; U8 stays open until the board answers | `pre-study-rpi5.md` U8; `docs/notes/v3d71-cube-seamless.md` | `src/v3d/sampler71.rs:14-17,142-143`; `tests/v3d71_sampler.rs:277` (`seamless_cube`); six faces in `tests/v3d71_texstate.rs:232` |

## 4. Build selection (decision)

**A cargo feature `gpu-v3d71 = ["gpu-v3d"]`, next to `gpu-v3d` (`Cargo.toml:163`; `gpu-v3d71` is `:177`),
and a Zephyr option `CONFIG_YAKOGL_GPU_V3D71`.** The revision is chosen when
the image is built, not by a run-time branch inside the 4.2 table. Pieces:

- **Rust.** New files `src/v3d/ffi71.rs` (the 7.1 FFI to the C job builder) and
  `src/v3d/backend71.rs` with the table **`yakogl_backend_v3d71`**. Because the
  feature implies `gpu-v3d`, `src/v3d/mod.rs:11`'s gate, `src/core/lib.rs:49-57`'s
  "exactly one GPU feature" check, `src/lib.rs`'s `shaderc-online` rule
  and the `gpu-v3d` ABI asserts in `src/abi_layout.rs` (`:184`, `:486`, `:709`
  and so on) stay true and unchanged. `state.rs`'s gallium translation and its
  refusals are reused unchanged: the same refusal strings come out on both
  boards.
- **Selection.** Wherever `gpu-v3d`'s table is chosen, a cfg picks the 7.1 one:
  `src/backend.rs:40-42` (`g_backend`) is one line, `&v3d_table`; the cfg pick is `src/v3d/mod.rs:43-52`:
  `not(feature = "gpu-v3d71")` gives `yakogl_backend_v3d` and `feature = "gpu-v3d71"` gives `yakogl_backend_v3d71`.
  Each hook is a mod line or one cfg, in its own small commit
  (`src/v3d/mod.rs`, `Cargo.toml`, `src/core/backend.rs`); every 4.2 answer and
  pinned 4.2 fixture stays byte-identical.
- **C.** `driver/src/v3d/v3d_job71.{c,h}`, built with `V3D_CL_VER 71`
  (`v3d_cl.h:88-92`), next to `v3d_frame71_tri.c`. No `#if` inside `v3d_job.c`.
- **Zephyr.** `CONFIG_YAKOGL_GPU_V3D71` beside `CONFIG_YAKOGL_GPU_V3D`
  (`zephyr/Kconfig:64`; the CMake switch is `zephyr/CMakeLists.txt:98-111`,
  `:256-260`), `src/osal/zephyr_v3d71.c` beside `zephyr_v3d.c` (whose init runs
  `v3d_identify`, `:219`). The 4.2 `zephyr_v3d.c` and its Kconfig dependants
  (`depends on YAKOGL_GPU_V3D`, e.g. `zephyr/Kconfig:298-399`) are not edited:
  the 7.1 symbol selects what it needs itself. On the tip the symbol exists:
  `config YAKOGL_GPU_V3D71` at `zephyr/Kconfig:111-115` (`depends on
  YAKOGL_GPU_V3D && SOC_BCM2712`, `select YAKOGL_RPI5_WDOG`, `YAKOGL_RPI5_MBOX`;
  its help text names the cargo feature `gpu-v3d71`, which implies `gpu-v3d`,
  `:118-119`), `zephyr/CMakeLists.txt:98-111` builds `src/osal/zephyr_v3d71.c`
  instead of `zephyr_v3d.c` with `V3D_CL_VER=71`, and `src/osal/zephyr_v3d71.c`
  calls `v3d_identify` at `:228`. The cargo side is `gpu-v3d71` in `Cargo.toml:177`
  (`gpu-v3d` is `:163`).
- **Identity check at init.** The 7.1 table's init reads the hub identity
  (`v3d_identify`, `driver/src/v3d/v3d_hw.c:260-283`: `HUB_IDENT1` TVER and REV
  give `ver = 10*TVER + REV`; `HUB_IDENT3` IPREV 15:8 and compat_rev 23:16:
  `rpi5-v3d71-facts.md:41-58, the `IPREV` row at :50`) and **refuses by name** unless `ver == 71`
  **and** `IPREV >= 10`: the message states what it read ("V3D 7.1.x ... this
  table is 7.1.10 (BCM2712 D0) only" or "V3D 4.2: build gpu-v3d"). A 7.1.5 to
  7.1.7 part would use the plain 7.1 record (item 2) and 7.1.2 a different
  texture layout (section 3), so they get a named refusal, not a guess.
  `v3d_identity` as of `v3d_hw.c:268-272` holds `ver`; the 7.1 side adds the
  `IPREV` and compat_rev words it reads from `hub_ident[3]` (`:263`), in new
  7.1 code, not in `v3d_hw.c`.

Why a feature and not a run-time revision answer:

1. **4.2 files untouched.** A run-time choice would put `if rev == 71` into
   `backend.rs` (7,000+ lines), `v3d_job.c` and `zephyr_v3d.c`, which plans
   #376, #382 and #383 are editing, and each such branch is a place a Pi 4
   answer can move.
2. **A 7.1 image never carries a 4.2 decision.** The 4.2 table's limits (4
   targets, 4096 px), its 36-byte record and its default-attribute BO are not
   linked into the 7.1 image, so no code path can take them on 7.1 hardware.
   The reverse holds too.
3. **Pinned fixtures stay valid.** `tests/reference/*.rs`, `tests/fixtures/`
   and `driver/src/v3d/v3d_job.c`'s byte results are compared by the gate;
   they cannot change if the 4.2 code is not touched.
4. **The hardware is not probed twice.** The Pi 4 and the Pi 5 are different
   Zephyr boards (`rpi_4b`, `rpi_5`) with different register maps and
   interrupts (`rpi5-v3d71-facts.md:201-228`); a binary has one of them.

Cost: two tables to keep in step. `state.rs` is shared, so only the job and
submit layers are duplicated, and `tools/check.sh` gets one row per feature.

## 5. Expected results for the six cases

**Board status: no refusal of 59 or 67 happens on the Pi 5.** A gl_test image
built from origin/main `03b1d7ae2` (2026-12-11, cases 5, 58, 59, 66, 67, 102)
gives PASS for all six, 59 and 67 included. The refusal was removed by
`3c89414f3` ("v3d71: gl_test cases 59 and 67 draw on the 7.1 table through
kept depth/stencil buffers", the `lift59` item); the first board run after it
was board71b (below), and `03b1d7ae2` confirms it. The refusal rows of 59 and 67
in the table and the text below are the Pi 4's result and the design that
produced the refusal, kept because the read-lost decision still exists for a
target that gets no kept buffer; they are not the 7.1 board's verdict.

The Pi 4's run, and the refusal strings the shared code produces:

| Case | Pi 4 (`pi4-v3d-bringup.md:322-335`) | Expected on 7.1 and why |
|---|---|---|
| 5 scissor | PASS | pass; scissored draw through the 7.1 job (items 1 to 3, 5) |
| 58 clear with scissor | PASS | pass; the clear quad (a draw) |
| 59 clear with write masks | **refused**: "the draw reads stencil an earlier job wrote, and the target has no depth/stencil buffer to keep it in" (`src/v3d/backend.rs:4017-4019`, in `fn record` `:4012`, with the message of `ZsRefusal71::ReadLost` (`src/v3d/zskeep71.rs:485-486`); the host pin `src/v3d/backend_tests.rs:6583` (test `:6575`)) | **refused, the same string**: the shared decision, not the 7.1 builder. Its 7.1 twin is `ZsRefusal71::ReadLost(Plane71::Stencil).message()` (`src/v3d/zskeep71.rs:485-486`), pinned to the 4.2 string in `backend.rs` by `tests/v3d71_zskeep.rs:446-454`; `tests/v3d71_glue.rs:1119-1133` gives that refusal for case 59 on a window whose depth/stencil stays in the tile buffer. Stencil kept between jobs is a separate item. **Board (board71b, 2026-12-02, `49dea89a`): case 59 PASSES, not refused** (after `lift59`) |
| 66 clear not bounded by viewport | PASS | pass |
| 67 FBO limits | **refused** in that run: "a colour format with fewer than 8 alpha bits" (the GL_RGB frame). **That refusal is gone**: it is absent from the root commit `381b0f09` already (`git log -S'fewer than 8 alpha bits' -- src` names no later commit that removes it). At the tip a target with fewer than 8 alpha bits is drawn: `src/v3d/state.rs:1167` (`a_format_with_fewer_alpha_bits_is_drawn_and_one_with_none_keeps_alpha`: no refusal, alpha masked) and `src/v3d/backend_tests.rs:3500-3538` (an RGB565 and an RGBA4 FBO drawn, alpha loaded as 1, `logs_with("alpha bits") == 0`). Case 67's stencil frames (6 to 8, `driver/tools/pvrlab/gl_test.c:8883-8997`) use a `GL_STENCIL_INDEX8` renderbuffer, so the framebuffer keeps a depth/stencil buffer (`src/gl/draw.rs:3422-3445`, `ds_persist`) and its stencil is `ZsKnown::Stored`, not `Written` (`src/v3d/backend.rs:485-498`, `:2983-2990`): the stencil refusal of 59 (`backend.rs:4017-4019`) is not reached | **frames 1 to 7 drawn, refused at frame 8 with 59's string**: no alpha-bits refusal on the 7.1 path (`tests/v3d71_refuse67.rs`; `tests/v3d71_glue.rs:1151-1165` fills case 67 through glue71 with no refusal, its GL_RGB texture an RGBA8 target loaded with alpha 1). Through the 7.1 table (`yakogl_backend_v3d71` as `g_backend`), `tests/v3d71_case59_67_refusal.rs` (then `case_67_is_refused_with_the_same_reason_at_frame_8`, now `case_67_is_not_refused_at_frame_8`, the lift59 update below) pinned it: frames 1 to 7 submit eight jobs, the GL_RGB frame among them, and frame 8's stencil-testing draw, one `glFinish` after the scissored stencil clear that wrote its box, is refused with `ZsRefusal71::ReadLost(Plane71::Stencil)`, logged `yakogl/v3d71: draw refused: the draw reads stencil an earlier job wrote, and the target has no depth/stencil buffer to keep it in`. The case stops at its "stencil box across a kick" check with GL error 0x502. **Board (board71b, 2026-12-02, origin/main `49dea89a`, record `20261202-2103-gltest-49dea89a-17dcff80`): case 67 PASSES, not refused** (after `lift59`; 6 of 6, 27 jobs) |
| 102 clear under partial colour mask | PASS (maskclear 0 of 4096 wrong) | pass; the clear quad under a partial mask, and its program compiles (below) |

Two host answers bear on this table, both pinned in the tree:

- **Programs.** Both programs of the six cases compile with our 7.1 online
  compiler, so no case needs Mesa's offline 7.1 binaries: `color_uv` (the
  draws of 5, 58, 59, 67 and 102; 66 links none of its own) and `clear` (the
  float clear quad of all six) are committed as
  `tools/v3d/gltest-shaders71/ours_color_uv.h` and `ours_clear.h` (prefixes
  `OURS71_COLOR_UV_*` and `OURS71_CLEAR_*`), re-compiled byte for byte,
  decoded, verified and run on the 7.1 simulator by
  `tests/v3d71_gltest_shaders.rs`; a program the compiler cannot build would
  be pinned there as a named refusal and there is none
  (`tests/v3d71_gltest_shaders.rs:49`, `:84-86`). The clear program's fragment
  shader reads `u_color` as dwords 0 to 3 of its uniform block
  (`OURS71_CLEAR_UNIFORM_U_COLOR_WORD` 0, "frag, 4 dwords": `ours_clear.h:49`;
  the simulator resolves exactly those reads, `tests/v3d71_gltest_shaders.rs:599-602`, `:789`).
- **Job builder.** `driver/src/v3d/v3d_job71.c` covers what the six shapes
  put on the wire: the scissored clip window (`CLIP_WINDOW`, `:451-474`), the
  7.1 1/64-pixel viewport (`CLIPPER_XY_SCALING`, `:527`; `VIEWPORT_OFFSET`
  `:564`), `COLOR_WRITE_MASKS` (`:611-614`), up to eight render targets
  (the builder takes 1 to `V3D_JOB71_MAX_RTS` = 8, `v3d_job71.h:67`;
  `job71.sh`'s `multi` builds 8, the compared shapes use four and eight, and
  P9's six cases use one), and D16/D24S8/D32F with Z and with a separate
  stencil (`target_ok`, `v3d_job71.c:205-214`; loads and stores
  `:954-1032`). `tools/v3d/check71.d/job71.sh` part (f) builds the 29 jobs of
  Mesa's `gl_*.clif` references through this API and compares them (0
  differences, 35 named ones; commit `d48ba327`).
- **G1, fixed.** Before commit `041a1bb0` ("v3d71: v3d_job71 loads and stores
  a D24S8 as Z only or stencil only (G1)") a D24S8 buffer loaded or stored
  Z-only or stencil-only picked its buffer from `zs_buffer()` by the format
  alone (Z or ZSTENCIL), not from the load/store side. The fix:
  `struct v3d_job71_clear` has `zs_load_aspects` and `zs_store_aspects`
  (`V3D_JOB71_ZS_DEPTH`, `V3D_JOB71_ZS_STENCIL`; `v3d_job71.h:280-281`, taken
  from padding, size unchanged), and `zs_buffer()` (`v3d_job71.c:915-934`)
  maps them as Mesa's `zs_buffer_from_pipe_bits`: DEPTH | STENCIL is
  ZSTENCIL, DEPTH alone Z, STENCIL alone STENCIL; 0 keeps the old behaviour.
  `v3d_job71_end` refuses a STENCIL bit on a `zs` that holds no stencil and
  unknown bits (`zs_buffer`, `:924-926`; `v3d_job71_end` `:1043`, `:1062-1063`). It is checked by `job71.sh` part (e)
  ("G1", `tools/v3d/check71.d/job71.sh:28-33`, `:214-216`): `job71_check g1`
  (`tools/v3d/job71_check.c:1542`, `run_g1` `:1191`) stores and loads a D24S8
  as Z only, stencil only and both and reads the LOAD and STORE packets back
  from Mesa's CLE decode (7 of 7, with 6 of 6 aspects the buffer does not
  hold refused), and part (f)'s writemask (cases 59's jobs) and fbods (case
  67's) jobs match Mesa's G1 LOAD/STORE packets, with a Z-only store turned
  into a Z/S store found as a difference (`job71.sh:507`). **What it
  means for 59 and 67:** the builder no longer lacks the packets of their
  stencil frames. Mesa stores the window's D24S8 as Z only (case 59's
  depth-only job) and as stencil only (case 59's stencil job, case 67's
  `GL_STENCIL_INDEX8`) and loads it as stencil only in the job after
  (`tools/v3d/pi5/gl_writemask.clif`, `gl_fbods.clif`). Case 59 was refused
  by the shared decision when this was written, in `backend.rs`
  (`:4017-4019`), not in the builder; `lift59` (`3c89414f3`) lifted it and
  both cases pass on the board (`03b1d7ae2`). Case 67's frames 6 to 8 reach
  these packets; the frame 8 read-lost refusal that the host table gave
  (`tests/v3d71_case59_67_refusal.rs`) is gone with the same change.

**Update (lift59):** the 7.1 table now keeps a D24S8 buffer per
`GlesDraw::ds_id` (`src/v3d/table71.rs`, `ds_place`, `ZS_BUFS` slots), so
the job that writes stencil stores it and the next job loads it: on the host
table **all six cases pass**, 59 in four jobs and 67 in nine
(`tests/v3d71_case59_draws.rs`; `tests/v3d71_table_cases.rs` records both as
all of Mesa's jobs of `gl_writemask.clif` and `gl_fbods.clif`;
`tests/v3d71_case59_67_refusal.rs` pins that neither is refused; the
`tests/v3d71_gl_table.rs` test is now
`the_six_cases_in_the_boards_order_are_all_recorded`). The read-lost
stencil string is still the refusal of a target that gets no kept buffer
(every slot taken, or no memory; `tests/v3d71_table_draw.rs`). A kept buffer
is freed when the GL core says its object's contents are gone:
`attachment_gone` is hooked on 7.1 (`src/v3d/table71.rs:2807` ->
`v3d71_attachment_gone` `:2718` -> `rec::attachment_gone` `:1018`; it flushes
and waits for the jobs that name the buffer, frees it once neither half's
object lives, and frees the slot). All kept buffers are freed when the
context is destroyed (`shutdown` `:842` -> `free_all` `:717-735`;
`tests/v3d71_gl_zs_free.rs`). The limit that remains: at most `ZS_BUFS` (16,
`:239`) buffers are held at once; a draw needing a 17th gets the read-lost
refusal. The rest of this section is the expectation before that change.

**Update (zs-d16-s8):** a kept buffer belongs to one GL object, not to a
framebuffer's `ds_id` (the (depth name, stencil name) pair): `ds_keys` in
`src/v3d/table71.rs` keys each plane by the object at its attachment point
(`GlesDraw::depth_id`, `stencil_id`), and the history is kept per object and
per plane. One object holding both planes (a D24S8 renderbuffer on both
points, a window's own) is one buffer as before. A depth object and a
stencil object are two: the depth's buffer is the job's Z/S image as depth
only (D24 in a D24S8 image) and the stencil's is the separate stencil
surface (`fill71::DsBuffer::stencil_address`, v3d_job71's `t->s`, zskeep71's
`Split`), as the 4.2 table's split keys (`zs_keys`, `src/v3d/backend.rs`)
and Mesa's separate stencil keep them. Keyed by `ds_id`, two framebuffers
sharing a depth renderbuffer beside stencils of their own had two buffers,
so the second never tested against the depth the first drew (dEQP
fbo.render.shared_depthbuffer), and a stencil renderbuffer deleted while
attached to an unbound framebuffer and made again is renamed by the GL core,
so `ds_id` moved while both objects stayed and the next frame drew against
a new, undefined depth (recreate_stencilbuffer.no_rebind_*). Neither raised
a GL error; the picture was wrong. `attachment_gone` of an object now frees
that object's buffer and history only. `tests/v3d71_zs_split.rs` replays both
dEQP sequences and reads each job's Z and stencil loads and stores.

Expectation on the 7.1 host table: **4 of 6 pass (5, 58, 66, 102), 59 and 67
refused by the 4.2 stencil name** ("the draw reads stencil an earlier job
wrote, and the target has no depth/stencil buffer to keep it in",
`src/v3d/backend.rs:4017-4019`; 7.1 twin `src/v3d/zskeep71.rs:485-486`).
`tests/v3d71_case59_67_refusal.rs` and `tests/v3d71_gl_table.rs` (then `the_six_cases_in_the_boards_order_give_four_recorded_and_two_named_refusals`) pinned both: case 59 stops at its "stencil
read-back" check after three jobs, and case 67 draws frames 1 to 7 (eight jobs)
and stops at frame 8 ("stencil box across a kick"). The Pi 4's "fewer than 8
alpha bits" refusal of case 67 is not the one given: it is absent from the root
commit `381b0f09` already, a target with fewer alpha bits is drawn
(`src/v3d/state.rs:1167`, `src/v3d/backend_tests.rs:3500-3538`,
`tests/v3d71_refuse67.rs`), and glue71 alone fills the case with no refusal
(`tests/v3d71_glue.rs:1151-1165`). Board (board71b, 2026-12-02, origin/main `49dea89a`, record `20261202-2103-gltest-49dea89a-17dcff80`): 59 and 67 were not refused, both PASS (6 of 6, 27 jobs), after `lift59`. Further refusals are allowed only with a name: a program the 7.1
online compiler cannot emit yet falls back to Mesa's offline 7.1 binaries (as
the Pi 4 started, `v3d_triangle` "Mesa's shaders" before "ours") and a case
that needs a 7.1 packet the builder lacks (an 8-target frame, a non-raster
store) is refused as `V3D 7.1: <what>` from `backend71.rs`, never silently
drawn through the 4.2 path. The result is the board session's record.

## 6. Open

- `IOC` and the mip path: the board has answered. `rpi5_tfu` PASS
  (`2978efde9:tools/cts/RESULTS.md:729`, `tools/probes/rpi_5/rpi5_tfu/README.md:147-165`):
  the 7.1.10 TFU runs the `IOC` job although `HUB_IDENT1` bit 17 (`WITH_TFU`,
  `tools/v3d/ident71.py:17,100`) reads 0 in `0x00081117`
  (`tools/v3d/pi5/v3d_regs.txt:3`; the Pi 4's `0x000e1124` has it set,
  `driver/docs/rpi4-v3d.md:161`). The bit therefore does not say whether a
  7.x TFU exists; the table must not gate the TFU on it. What stays open is
  the GL path: the plan (`src/v3d/tfuplan71.rs:379`) is host-tested, but
  `glGenerateMipmap` through the 7.1 table is item `mip71`: its job inputs
  (`src/v3d/mip71.rs`, `plan`) are host-tested against `gl_mipgen`
  (`tests/v3d71_mip.rs`: Mesa's 12 words, `IOC` 0x00086061), and the 7.1
  table calls it (`table71tex::Textures::generate`, the table's
  `generate_mipmap` hook): a 64x64 RGBA8 `glGenerateMipmap` through the GL
  core is one TFU job with Mesa's registers (`tests/v3d71_table_tex.rs`).
  `mip71` takes no identity: the TFU is not gated on `HUB_IDENT1` bit 17.
  What stays open is the board run of it through the table.
- Seamless cube filtering (U8) and the transfer-function column of section 3
  need the board.

Answered on the host since this section was written: the 7.1 online compiler
does emit the clear quad's program, and `color_uv` with it, so 58, 59, 66
and 102 need no Mesa offline binaries —
`tools/v3d/gltest-shaders71/ours_clear.h` and `ours_color_uv.h`, pinned and
simulated by `tests/v3d71_gltest_shaders.rs`; section 5 carries it case by
case.

## 7. Check-list: each P9 figure and where it is cited

Every line number was read on the tip (`8248c9347`). "Mesa/hardware" is the
reference, "7.1 code" the merged code that encodes it. Modules not yet merged
are not cited.

| Figure | Mesa / hardware | 7.1 code and its check |
|---|---|---|
| `gpu-v3d71`, `CONFIG_YAKOGL_GPU_V3D71` (section 4) | the decision itself; `Cargo.toml:163` (`gpu-v3d`, which the feature implies; `gpu-v3d71` is `:177`) | `zephyr/Kconfig:111-119`, `zephyr/CMakeLists.txt:98-111`, `:256-260`, `src/osal/zephyr_v3d71.c:228`. The cargo feature is `Cargo.toml:177` |
| Shader record size, 32 bytes (item 1) | `X:1197-1254` (36 bytes), `X:1256-1311` (32 bytes) | `driver/src/v3d/v3d_job71.c:721-765`, `v3d_frame71_tri.c:297-348` (reserve `:298`, emit `:310`); `job71.sh` part (f) |
| 7.1.10 draw-index variant (item 2) | `X:1313-1375`; `M:common/v3d_device_info.h:94-97`; `rpi5-v3d71-facts.md:672` | `v3d_job71.c:728`, `v3d_frame71_tri.c:302-310`; `src/v3d/ident71.rs:13,57-64` (`tests/v3d71_ident.rs`) |
| No default-attribute BO (item 3) | `M:common/v3d_device_info.h:114-121` | `v3d_job71.c:712`, `:767-771`; `src/v3d/attr71.rs:16-21`, `:142` (`tests/v3d71_attr.rs`) |
| 8 targets, 7680 px (item 4) | `M:common/v3d_limits.h:44`, `:63`; `M:common/v3d_device_info.c:82-83` | `src/v3d/rt71.rs:40-47`, (`tests/v3d71_rt.rs:309`); `v3d_job71.h:67-68`, `v3d_job71.c:191-216`; `job71.sh` `multi` |
| `Clear Render Targets` (item 5) | `X:485`; Mesa `v3dx_rcl.c:331-340`, `:646-655` | `v3d_job71.c:1037`, `:1167`; `src/v3d/rt71.rs:49-51`; `src/v3d/frame71.rs:262`, `:595` (`tests/v3d71_frame.rs`) |
| TFU `IOC` 0x00086061 (item 6) | `rpi5-v3d71-facts.md:76`, `:192`; Mesa `v3dx_tfu.c:165-202`; `tools/v3d/pi5/gl_mipgen.stdout:2` | `driver/src/v3d/v3d_tfu71.h:48-53`, `v3d_tfu71.c:171-181`; `tools/v3d/tfu71_check.c:579`; `check71.d/tfu71.sh:44,72`; board: `2978efde9:tools/cts/RESULTS.md:729` (`rpi5_tfu` PASS, same word) |
| G1 (D24S8 Z-only / stencil-only) | Mesa `zs_buffer_from_pipe_bits`; `tools/v3d/pi5/gl_writemask.clif`, `gl_fbods.clif` | `v3d_job71.c:915-934`, `v3d_job71.h:280-281`; `check71.d/job71.sh:28-33`, `:214-216`; `tools/v3d/job71_check.c:1542,1191` |
| Section 5 expectation, as of `lift5967`: all six drawn (2+3+4+3+9+6 = 27 jobs), 59 and 67 through the table's kept D24S8 buffers; the stencil read-lost name is now only for a target with no kept buffer (the section 5 text "4 of 6" was written before it) | the Pi 4 run, `pi4-v3d-bringup.md:322-335` (67 refused there by the alpha-bits name, absent since `381b0f09`) | kept buffers: `src/v3d/table71.rs:239` (`ZS_BUFS` = 16), `:966` (`ds_place`); 59 and 67 drawn: `tests/v3d71_case59_draws.rs:504,509`, `tests/v3d71_gl_5967.rs:72,92` (all six on one context, then 59 and 67 repeated past `ZS_BUFS`); the refusal remains for a tile-only window: `src/v3d/backend.rs:4017-4019`, `zskeep71.rs:485-486` (`tests/v3d71_zskeep.rs:446-454`, `tests/v3d71_glue.rs:1119-1133`); 67's GL_RGB frame drawn: `src/v3d/state.rs:1167`, `src/v3d/backend_tests.rs:3500-3538`, `tests/v3d71_refuse67.rs`, `tests/v3d71_glue.rs:1151-1165`. The host checks only that the stencil is loaded, not the pixels |

## 8. State on main (textures, cube, srgb_decode, gl_test verdicts)

Added after sections 1 to 7, which are left as written (their line numbers
are cited elsewhere). Everything below was read on `8248c9347`, the
`table71.rs` and `table71tex.rs` line numbers included. Section 7's last row (59 and 67 refused) was
true of main until `lift5967`; section 8.4 and `v3d71-refusals.md` give the
verdicts after it (both cases drawn through kept D24S8 buffers).

### 8.1 Texture copy cache and the TFU mip chain

- The table samples no GL storage directly. `table71tex::Textures`
  (`src/v3d/table71tex.rs:369`, the copies live in `Copies`, `slots` `:297`;
  `NEW` `:449`) keeps a tiled copy per sampled
  texture, tiled by `copy` (`:525`), keyed by storage, size, levels, layers,
  type, format, `content_gen` and `target_kick` (`Key`, `:209-221`). A
  binding with `content_gen` 0 is copied for one draw (`:527`, `:588`).
- At most `MAX_COPIES` = 64 copies are live (`:89`). `evict` (`:507-522`)
  marks the least recently used one dead, a copy without a TFU chain first;
  it does not free it. Dead copies are freed only by `free_dead` (`:468`),
  which the table calls with an empty queue (`src/v3d/table71.rs:2023`,
  `start_queue` `:2014`; `:2203`, `finish` `:2195`; `:2588`, `generate_mipmap`), and
  `free_all` (`:476`, called from `table71.rs:722`).
- `bind` (`:599`) returns the copy and both records' values or a named
  refusal. The six `TABLE71TEX_REFUSALS` are at `:98` (the strings `:100-107`). An incomplete
  texture binds a 1x1 black stand-in (`:617-666`), 6-layer for a cube.
- `generate` (`:719`) is the `glGenerateMipmap` answer: 1 when the TFU made
  levels 1.. in a copy, 0 (named log line, `:722-726`) when the GL core
  filters. `try_generate` (`:729-799`) copies level 0 into a chain-sized
  layout, plans the jobs with `mip71::plan`, packs each with
  `v3d_tfu71_pack` (IOC word, section 3) and runs it with `osal_v3d71_tfu`
  (`:204`, `TFU_TIMEOUT_US` at `:95`); a failed job kills the copy and the
  core filters. `return_chain` (`:803`) and `chain_back` (`:485`) write the
  levels back when the core reads or writes them. The table's hooks are
  `table71.rs:2572-2606` (`generate_mipmap` `:2578`, `return_mipmap_chain` `:2594`,
  `texture_released` `:2602`).
- **Cube maps.** `generate` also takes a seamless cube map: `try_generate`
  (`:729`) builds a cube binding (`:737-741`) and declines by name anything
  other than six square faces (`:734-736`). `mip71::plan` (`:746`, `:779`;
  `src/v3d/mip71.rs:194`, module docs `:34-37`) gives one TFU job per face, each at the face's
  `layer_stride` offset, run in turn (`:780-796`) into one copy whose chain
  is kept (`:797`); `chain_back` (`:485-502`) returns every face's levels 1..
  and the chain copy between copies moves each layer at `layer_stride`
  (`:569-572`). Host test: `tests/v3d71_gl_cube_mip.rs:208` (six jobs, `IOC`
  set, one copy), `:216` (each job at its face, `IIA` = `IOA`). Mesa does not
  send a cube to the TFU, so this is predicted; no board run yet covers it
  through the GL core.
- The assembly of a textured draw is `src/v3d/backend71tex.rs`: records in
  an `Arena71` (`:117`), `plan_draw` (`:535`), the `TexBuilder71` trait
  (`:599`) with the C builders behind `CTexBuilder71` (`:629`), and the
  `check_draw` re-check of every stream and record (module docs `:25-46`).
  Its host tests are `tests/v3d71_backend71_tex.rs`; the level layout is
  `tests/v3d71_slices.rs`.

### 8.2 Seamless cube through the GL core

`tests/v3d71_gl_cube.rs` draws six 4x4 faces with NEAREST then LINEAR
(header `:3-23`) through `yakogl_backend_v3d71` and checks the job
(`:188-240`): no refusal line (`:208`), one copy of 6 x 64 bytes
(`:210-213`), the sampler record equal to Mesa's `gl_cube` whole (`:218`),
texture words 1-3 equal (`:222`), the base the copy's level 0 (`:221`),
size 4x4x6 and a 64-byte face stride (`:235-236`). There is no seamless bit
on 7.1; the cube type is the whole of it (`:19-20`), and the wraps are
CLAMP_TO_EDGE. The cube binding reads its own unit slot
(`table71tex.rs:233-236`, `bound_srgb_decode`). The board's U8 verdict is the `rpi5_cube_ours`
row of `818d5fe96:tools/cts/RESULTS.md`, not repeated here.

### 8.3 srgb_decode from the core

`bound_srgb_decode` (`table71tex.rs:228-246`) asks the GL core: the bound
sampler's value first, then the texture's, via
`gl::texture::srgb_decode_for_unit` (`src/gl/texture.rs:641`, `true`
when the extension is not exposed or there is no context). `bind` passes it
to the glue as `srgb_decode` (`:642`), so SKIP_DECODE gives the RGBA8
record's transfer function on a `GL_SRGB8_ALPHA8` texture. Only 2D and cube
bindings are read (`:232-236`). `tests/v3d71_srgb_decode.rs` checks DECODE
(`:220`), SKIP_DECODE (`:232`), a sampler over the texture (`:248`), an
RGBA8 texture unchanged (`:277`) and the extension off (`:291`), against
the `gl_texfmt` and `gl_tex2d` record words (`:211`).

### 8.4 gl_test cases: drawn or refused on main

From `tests/v3d71_gl_table.rs` (`:79-96`, all six drawn since `lift5967`) and `tests/v3d71_table_cases.rs`:

| Case | Verdict on main | Where |
|---|---|---|
| 5 scissor | drawn, Mesa's 2 jobs, no texture copy | `v3d71_table_cases.rs:1306`; `v3d71_gl_table.rs:81` |
| 58 clear with scissor | drawn (3 jobs) | `v3d71_table_cases.rs:1321`; `v3d71_gl_table.rs:82` |
| 66 clear vs viewport | drawn (3 jobs) | `v3d71_table_cases.rs:1335`; `v3d71_gl_table.rs:84` |
| 102 partial colour mask | drawn (6 jobs) | `v3d71_table_cases.rs:1346`; `v3d71_gl_table.rs:86` |
| 59 clear with write masks | drawn (4 jobs): the third job stores the stencil into the table's kept D24S8 (`table71.rs` `ds_place`, `ZS_BUFS` = 16 slots at `:239`) and the fourth loads it | `v3d71_table_cases.rs:1368`; `tests/v3d71_case59_draws.rs:504`; `v3d71_gl_table.rs:83` |
| 67 FBO limits | drawn (9 jobs), frame 8's stencil box loaded from the kept buffer after the `glFinish` | `v3d71_table_cases.rs:1382`; `tests/v3d71_case59_draws.rs:509`; `v3d71_gl_table.rs:85` |

All six on one context in the board's order, and 59 and 67 alternated past
`ZS_BUFS` rounds without running out of slots: `tests/v3d71_gl_5967.rs`. The
named differences from Mesa's jobs are `CLEARALL` and `D16`
(`v3d71_table_cases.rs:675-681`). The read-lost stencil string
(`READS_STENCIL`, `v3d71_table_cases.rs:733`) is still given when the table
keeps no buffer for a target (every slot taken, or no memory;
`tests/v3d71_table_draw.rs`); `v3d71_gl_table.rs:96` checks that
`docs/notes/v3d71-refusals.md` lists it. The same file refuses a 3D texture
and a 2D array texture with `GL_INVALID_OPERATION` and one named log line
each (`v3d71_gl_table.rs:155-176`; the reasons are `texglue71`'s,
`:157-158`). Instanced draws and `gl_PointSize` programs are drawn, not
refused (`v3d71_gl_table.rs:33-36`). The GL core's budget of 8 "was not
recorded" lines (`src/gl/draw.rs:735` `DRAW_FAIL_LOGS`) was used up by this
file's tests before `lift5967` (1 + 1 for 59 and 67, 2 + 4 for the shapes);
59 and 67 no longer spend it, but a new refusing case still gets its own
test binary, as `tests/v3d71_gl_5967.rs` does for the one-context checks.
