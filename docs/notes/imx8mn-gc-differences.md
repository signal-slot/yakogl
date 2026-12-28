<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# The i.MX 8M Nano's GC7000UL against the i.MX8MP's, as the Vivante back end sees it

Every difference between the i.MX 8M Nano's GPU (revision 0x6203, NXP's hwdb row `gc7000ULN_v122`) and the i.MX8MP's GC7000UL (revision 0x6204, `gc7000ULN_v123`) that reaches the `vivante` back end, each with its evidence, and the field-by-field equality of the rest. That equality is why the part is the profile `GC7000UL_IMX8MN` behind the `vivante-imx8mn` feature (`src/core/gpu/vivante/profile.rs`) and not a new back end. Stage 5 of `ROADMAP.md`, issue #7. Clocks, power and reset belong to the SoC code (`driver/rust/src/soc/`); only the core clock the image states, which the back end's idle loop uses, is section 6.

## Sources

| Tag | Source |
|---|---|
| `M:<line>` | Mesa 26.2.1 (tag `mesa-26.2.1`), `src/etnaviv/hwdb/nxp/gc_feature_database.h`, the copy `profile.rs` cites. Each line below was read again in that file on 2026-12-24. |
| `board` | The GPU's identity registers read on the 8M Nano EVK, `docs/notes/pre-study-imx8mn-evk.md` section 1.2 (and galcore's `/sys/kernel/debug/gc/info` there). |
| `sources` | `docs/notes/imx8mn-soc-vs-imx8mp.md` section 4 (the hwdb comparison from public sources). |
| `T:<path>` | This tree. |

## 1. Identity: why a profile of its own

The board read ChipID 0x7000, ChipRevision 0x6203, ProductID 0x70003, EcoID 0, CustomerID 0x4 [board]. That is exactly the row `gc7000ULN_v122` [M:17945-17951]. The i.MX8MP's profile `GC7000UL_IMX8MP` carries revision 0x6204 and customer 0x11 [M:18842,18845]. So the ids differ, and `profile::lookup` (which matches model, revision and product) does not find the i.MX8MP's profile for this board. Therefore the plan's alternative applies: a new profile const and a feature, not an equality with no feature.

`vivante-imx8mn` implies `gpu-vivante` and is forwarded the way `vivante-st` is (root, `yakogl-core`, `yakogl-shaderc`, `yakogl-gl`, `yakogl-vivante`, `capi`; CMake `YAKOGL_VIVANTE_IMX8MN`; Kconfig `CONFIG_YAKOGL_VIVANTE_IMX8MN`). It and `vivante-st` exclude each other: a build with both stops at a `compile_error!` in `profile.rs`. The Kconfig option depends on `!YAKOGL_VIVANTE_ST`.

## 2. Every `ChipProfile` field

The full rows `gc7000ULN_v122` [M:17946-18838] and `gc7000ULN_v123` eco 0 [M:18840-19732] are 893 lines each. A line-by-line diff of the two gives six lines: ChipRevision, CustomerID and the four bits of section 3. This agrees with [sources] section 4.1 and the survey [board].

| `ChipProfile` field | hwdb name | i.MX 8M Nano (`v122`) | i.MX8MP (`v123`) | Same |
|---|---|---|---|---|
| `model` | ChipID | 0x7000 M:17947, board 0x020 | 0x7000 M:18841 | yes |
| `revision` | ChipRevision | **0x6203** M:17948, board 0x024 | 0x6204 M:18842 | **no** |
| `product` | ProductID | 0x70003 M:17949, board 0x0a8 | 0x70003 M:18843 | yes |
| `eco` | EcoID | 0 M:17950, board 0x0e8 | 0 M:18844 | yes |
| `customer` | CustomerID | **0x4** M:17951, board 0x030 | 0x11 M:18845 | **no** |
| `temp_registers` | TempRegisters | 0x40 M:17955 | 0x40 M:18849 | yes |
| `threads` | ThreadCount | 0x200 M:17956 | 0x200 M:18850 | yes |
| `shader_cores` | NumShaderCores | 2 M:17957 | 2 M:18851 | yes |
| `instructions` | InstructionCount | 0x200 M:17958 | 0x200 M:18852 | yes |
| `constants` | NumberOfConstants | 0x140 M:17959 | 0x140 M:18853 | yes |
| `pixel_pipes` | NumPixelPipes | 1 M:17972 | 1 M:18866 | yes |
| `streams` | Streams | 0x10 M:17981 | 0x10 M:18875 | yes (see 4.2) |
| `varyings` | VaryingCount | 0x10 M:17982 | 0x10 M:18876 | yes |
| `non_power_of_two` | REG_NonPowerOfTwo | 1 M:18142 | 1 M:19036 | yes |
| `wideline_triangle_emu` | WIDELINE_TRIANGLE_EMU | 0 M:18403 | 0 M:19297 | yes |
| `no_oneconst_limit` | SH_NO_ONECONST_LIMIT | 0 M:18352 | 0 M:19246 | yes |
| `no_index_const_on_a0` | SH_NO_INDEX_CONST_ON_A0 | 0 M:18351 | 0 M:19245 | yes |
| `movai_movar_dirty_data_fix` | SH_MOVAI_MOVAR_..._FIX | 1 M:18751 | 1 M:19645 | yes |
| `texld_u_fix` | SH_TEXLD_U_FIX | 0 M:18378 | 0 M:19272 | yes |
| `tx_border_clamp_fix` | TX_BORDER_CLAMP_FIX | 0 M:18397 | 0 M:19291 | yes |
| `evis` | REG_Evis | 0 M:18279 | 0 M:19173 | yes |
| `fe_draw_direct` | FE_DRAW_DIRECT | 0 M:18421 | 0 M:19315 | yes |
| `multiview_render` | MULTIVIEW_RENDER | 0 M:18420 | 0 M:19314 | yes |
| `pe_advance_blend_part0` | PE_ADVANCE_BLEND_PART0 | 0 M:18381 | 0 M:19275 | yes |
| `tx_unnormalized_coord` | TX_UNNORMALIZED_COORD | 0 M:18423 | 0 M:19317 | yes |
| `reads_lane_z_literals` | measured, no hwdb bit | true, **to be measured on the imx8mn** | true (the i.MX8MP's runs) | as the i.MX8MP's |
| `fs_mul_zw_split` | measured, no hwdb bit | false, **to be measured on the imx8mn** | false | as the i.MX8MP's |
| `vs_mul_zw_split` | measured, no hwdb bit | false, **to be measured on the imx8mn** | false | as the i.MX8MP's |
| `line_width_range` | measured (GL report) | [1, 16], **to be measured on the imx8mn** | [1, 16] | as the i.MX8MP's |
| `name` | the tree's own | "Vivante GC7000UL (i.MX8MN)" | "Vivante GC7000UL (i.MX8MP)" | no (the backend's name) |
| `renderer` | the tree's own | "Vivante GC7000UL (YakoGL)" | the same | yes (the chip is a GC7000UL) |

`GC7000UL_IMX8MN` ends with `..GC7000UL_IMX8MP`. Every field above is written out. The base gives a measured field added to `ChipProfile` later (for example a further lane-z lowering bit) the i.MX8MP's value until it is measured on this part. `tests/vivante_imx8mn_profile.rs` (`only_the_name_and_two_ids_differ_from_the_imx8mp`) compares the whole struct with the i.MX8MP's after replacing the name and the two ids, so a field added later is covered too.

## 3. The four hwdb bits that differ and no field holds

All four are 1 on the i.MX8MP and 0 on the i.MX 8M Nano. Mesa's etnaviv reads none of them: no `ETNA_FEATURE` maps them in `src/etnaviv/hwdb/etna_hwdb.c`, and only two appear anywhere else in Mesa, as register masks in `src/etnaviv/hw/common.xml.h` (`chipMinorFeatures9_MC_FCCACHE_BYTEMASK`, `chipMinorFeatures10_FE_PATCHLIST_FETCH_FIX`). The meanings below go by name only.

| Bit | v122 / v123 | What the back end does in that area | Seen by the back end |
|---|---|---|---|
| `MC_FCCACHE_BYTEMASK` | 0 M:18379 / 1 M:19273 | By name, the memory controller's fast-clear cache with a byte mask. The back end has a tile-status fast-clear path (`T:src/vivante/backend.rs` W8/W9, `T:src/vivante/rs_clear.rs`), reached only with the `gc_tiled_rt` knob; the default path runs no tile status (`GC_PE_MEM_CONFIG` 0, `GC_TS_MEM_CONFIG` 0 unless a fast clear made it valid). | Possibly, on the `gc_tiled_rt` path only. Nothing is known to depend on it: watch the tiled path's clears on the board before turning that path on for the imx8mn. |
| `FE_PATCHLIST_FETCH_FIX` | 0 M:18382 / 1 M:19276 | By name, the front end's fetch of patch lists (tessellation). GLES 2.0/3.0 have no patch primitive, and the back end draws none. | No |
| `DE_2D_FAST_CLEAR` | 0 M:18429 / 1 M:19323 | By name, the 2D engine's (DE) fast clear. The back end does not program the 2D engine; its clears and blits are the 3D pipe and the resolve engine (`T:src/vivante/rs_clear.rs`). | No |
| `IMGLD_WIDTH_LT16_FIX` | 0 M:18457 / 1 M:19351 | By name, a fix for the `img_load` instruction on images narrower than 16. The online compiler emits no `img_load`: it is only in the ISA tables (`T:src/shaderc/online/vivante/isa_tables.rs`), for decoding. | No |

## 4. What is not from the hwdb

### 4.1 The measured fields

`reads_lane_z_literals`, `fs_mul_zw_split` and `vs_mul_zw_split` are behaviours measured on a board (on the STM32MP257F-DK they differ from the hwdb's silence; `docs/notes/stm32mp257f-dk-lane-z.md`). `line_width_range` is what the GL core reports. On the i.MX 8M Nano all four are the i.MX8MP's and **to be measured on the imx8mn**: f20 literals read right in every lane; fragment and vertex `mul`/`mad` z/w lanes read right; wide lines drawn at widths 1 to 16 through the wide-line registers (the row's `WIDELINE_TRIANGLE_EMU` is 0, M:18403, as on the i.MX8MP). The first board runs (gl_test, then dEQP-GLES2) settle them. A wrong value shows up as the same Fail classes the DK showed (`docs/notes/stm32mp257f-dk-lane-z.md`).

### 4.2 `streams`

The row gives 16 [M:17981], the value the GL core reports as `MAX_VERTEX_ATTRIBS`. The 8M Nano's reference manual says "8 Vertex DMA streams" and "up to 16 programmable elements per vertex" [sources section 4.1, RM:3341]. The profile keeps the database's value, as for the i.MX8MP. The GPU's own feature words for it were not read [board], so this stays **to be read on the board**. The 0x6202 row `gc7000UL_6200` has 8 [M:15299], but no board has read that revision, so it is not a profile (`lookup` returns `None` for it).

### 4.3 Revision in comments

`T:src/vivante/regs.rs` and `T:src/vivante/state.rs` name revision 0x6204 in their comments, as the part they were written from. No code keys on the revision: every per-part value the back end reads comes from `profile::ACTIVE` (`T:src/core/gpu/vivante.rs`: streams, NPOT, literal placement, the z/w splits, the line width range; `T:src/vivante/state.rs`: varyings; `T:src/vivante/backend.rs`: the backend's name). The lane-z knobs that write a part's own words (`st_init_word_for`, `dual16_sh_config_for`, `flop_reset_for` in `T:src/core/gpu/vivante/knobs_lane_z.rs`) key on the ST part's ids, so they give the imx8mn what they give the i.MX8MP in every mode (pinned by the test).

### 4.4 Outside the back end

- Linux's etnaviv applies a clock-gating workaround to revisions 0x6202 and 0x6203 and not to 0x6204 [sources section 7 row 22, `drivers/gpu/drm/etnaviv/etnaviv_gpu.c:645-653` of Linux v6.12]. That is the kernel driver's power code, not the command stream. It is for the SoC power item to compare with the board's behaviour.
- The workaround is in `hw::init_with`: on model 0x7000 revision 0x6203 it ORs PM_MODULE_CONTROLS bit 7 (`DISABLE_MODULE_CLOCK_GATING_TX`, 0x80) into the value it writes; revision 0x6202 gets bits 5, 6 and 7 (SE, RA, TX); revision 0x6204 gets none. PM_POWER_CONTROLS bit 0 stays on, as in etnaviv (`drivers/gpu/drm/etnaviv/etnaviv_gpu.c` v6.12 :645-655, `state_hi.xml.h` for the bit names). The caller gives the part's model and revision through `HwOptions::clock_gate_part` (`yd_gc_hw_init` reads them), so the recorded register traces gain no read. Pinned by `tests_clockgate.rs`.
- The GPU's base (0x38000000, window 0x8000), interrupt (GIC SPI 3) and clocks (core and shader at 600 MHz under galcore) are in [board] section 1.3; our image runs them at 400 MHz (section 6). Power domain, clocks and reset belong to the SoC code.

## 5. What the feature changes

With `vivante-imx8mn`, `profile::ACTIVE` is `GC7000UL_IMX8MN`. The backend's name is "Vivante GC7000UL (i.MX8MN)". `GL_RENDERER` and every limit, placement and stream are the i.MX8MP's, because every field the stream reads equals the i.MX8MP's (section 2) and no code tests `vivante-imx8mn` beyond the choice of `ACTIVE`. Without the feature, `ACTIVE` is what it was: `GC7000UL_IMX8MP` by default, `GCNANOULTRA31_VIP2_ST` with `vivante-st`. `GC7000UL_IMX8MP`'s and `GCNANOULTRA31_VIP2_ST`'s values are unchanged. `tests/vivante_imx8mn_profile.rs` pins all of this under the feature, and under `gpu-vivante` and `vivante-st`.

## 6. The core clock: 400 MHz in our image, 600 MHz in NXP's BSP

Our image runs the GC7000UL's core and shader clocks at **400 MHz**, and the board device tree now says so (`clock-frequency = <400000000>` on `gpu@38000000`, `T:driver/boards/nxp/imx8mn_evk/imx8m_nano_evk_mimx8mn6_a53.dts`). Until 2026-12-28 it said 600 MHz, which the image never set: the bring-up line of the first-light run reads "core clock 600000000 Hz" and "WAIT 18310 cycles" (`T:tools/cts/log/2026-12-26-imx8mn-gltest-6fcd71dc/sweep.console.txt:249,272`), both taken from the device tree, not from the CCM.

Sources added for this section: `N6:<line>` is NXP's `linux-imx` branch `lf-6.6.y` at commit `5a0a5e71d2bd130577c7330cbb3764c68ebcb3dc`, `arch/arm64/boot/dts/freescale/imx8mn.dtsi` (sha256 `de0b2d56b52ec2fac5f593276909cc82df5877667423f09153641acb789eaf6d`) and `drivers/clk/imx/clk-imx8mn.c` (sha256 `4f876cddb2e0b2bd4f5c94fb6847941ad1c216ceec8d9acd6795b7e45653d0c6`), read on 2026-12-28.

### 6.1 How our image's rate follows

1. Nothing in the image reads `clock-frequency` to set a clock. The GPU's clocks are set by `soc::imx8mn::gpu_power` (`T:driver/rust/src/soc/imx8mn/gpu_power.rs`, `ROOTS`), which `gc_board_power_on` calls before the driver reads the GPU. The property is only stated: the bring-up log prints it (`T:driver/drivers/gpu/gpu_vivante_gc_rust.c`, "core clock %u Hz") and the front end's idle-loop WAIT is `clock_hz >> 15` cycles (`wait_cycles`, `T:driver/rust/src/gpu/vivante/cmdbuf.rs`).
2. `gpu_core` (CCM root slice 3, 0x30388180) and `gpu_shader` (slice 4, 0x30388200) are written `RootSetting::on(mux 2, pre 1, post 2)`, i.e. the word **0x12000001**: enable bit 28, mux bits 26:24 = 010, pre divider /1, post divider field 1 = /2 (`T:driver/rust/src/soc/imx8mp/ccm.rs` `encode`, `T:driver/rust/src/soc/imx8mp/regs.rs` `target_root`). The run's power line "roots 0xf" says all four roots were written (`sweep.console.txt:241`).
3. Mux 010 of both roots is `sys_pll1_800m` [N6:clk-imx8mn.c:48-53; RM:305], which is SYSTEM_PLL1 undivided [N6:clk-imx8mn.c:432], and SYSTEM_PLL1 is a fixed 800 MHz PLL [N6:clk-imx8mn.c:398].
4. So core = shader = 800 MHz / 1 / 2 = **400 MHz**, the constant `CORE_HZ` beside `ROOTS`, under the RM's and data sheet's 600 MHz maximum [RM:305; DS:3]. AXI (800 MHz) and AHB (400 MHz) are unchanged and as Linux assigns them.

The rate is derived from the register words the image writes and the PLL's fixed rate; no session has read the CCM root back or measured the clock (`CCM_CLKO` or a timed GPU load). A board session that wants a measured rate reads 0x30388180 and 0x30388200 after power-up (expected 0x12000001).

### 6.2 What NXP's BSP does, and why our image does not

NXP's GPU node assigns `IMX8MN_CLK_GPU_CORE_SRC` and `IMX8MN_CLK_GPU_SHADER_SRC` the parent `IMX8MN_GPU_PLL_OUT`, `IMX8MN_GPU_PLL` 1200 MHz, and `IMX8MN_CLK_GPU_CORE_DIV` and `IMX8MN_CLK_GPU_SHADER_DIV` 600 MHz [N6:imx8mn.dtsi:1351-1363]; `_SRC` and `_DIV` are the same composite clock as the root (`gpu_core` at 0x8180, `gpu_shader` at 0x8200) [N6:clk-imx8mn.c:467-475], so the BSP's word is mux 001 (`gpu_pll_out`, [N6:clk-imx8mn.c:48]) with post /2 from a 1200 MHz GPU PLL: 600 MHz, what galcore reported on the board ("mc clock 600 MHz, sh clock 600 MHz", [board] 1.2). The GPU PLL is a PLL1416x at Anatop 0x64 [N6:clk-imx8mn.c:386,395,407,417] that the boot firmware is not known to start and that our image does not program.

Of the roots' other parents [N6:clk-imx8mn.c:48-50], none our image sets up gives 600 MHz within the limit: `sys_pll1_800m` gives 800 (over the limit) or 400; `sys_pll2_1000m` gives 1000 or 500; `sys_pll3_out` is 600 MHz only once Linux's `clk` node assigns it [N6:imx8mn.dtsi:765-782], and its rate under U-Boot was not read. So, of the two ways this item allowed, the device tree states the real rate; making the image run 600 MHz is a change of `soc::imx8mn::gpu_power` (program the GPU PLL to 1200 MHz and select mux 001, as the BSP does), outside this section's change. Every frame rate measured with this image is at 400 MHz, two thirds of the BSP's GPU clock.
