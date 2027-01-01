<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# NXP i.MX 8M Nano against i.MX 8M Plus, from official sources

The i.MX 8M Nano (the SoC of the 8M Nano EVK, `imx8mn` in the tree, stage 5 of `ROADMAP.md`, issue #7) set beside the i.MX 8M Plus that yakogl already drives: the GPU block, its clocks, power domain and reset, the memory and debug UART of the EVK, the boot ROM and the ways an image reaches the board, Mesa's hardware database rows for the part, and Zephyr's board for it, each difference with its source and the part of the tree it touches (table in section 7).

Date 2026-12-24, main `8a150ca5c`. A host study of public sources only: no board was touched and no file under `src/`, `driver/` or `tools/` changed. Values the board must confirm are marked **to read on the board**; this note does not decide any profile value.

Added later: the GPU PLL, core clock and power-up questions the study left open are now stated as decided, with the code or note that decided them. Those paths are of the tree after the study, not of the `T:` pin below.

## How to read this note

Every value carries its source in brackets. The files were fetched on 2026-12-24 into the dependency cache (`$CONNECTED_DEPS_DIR/imx8mn-src`, `imx8mn-docs`; the Zephyr workspace and U-Boot are the cache's existing copies).

| Tag | Source | Pinned as |
|---|---|---|
| `L:<file>:<line>` | mainline Linux, `torvalds/linux` tag `v6.12`; `<file>` is under `arch/arm64/boot/dts/freescale/` (`imx8mn.dtsi`, `imx8mn-evk.dtsi`, `imx8mn-evk.dts`, `imx8mn-ddr4-evk.dts`, `imx8mp.dtsi`) unless it starts with `drivers/` or `include/` | tag v6.12 |
| `N:<file>:<line>` | NXP's `nxp-imx/linux-imx`, branch `lf-6.18.y` (and `drivers/mxc/gpu-viv/...` of `lf-6.12.y`) | branch tips of 2026-12-24 (`95410b04`, `df24f942`) |
| `RM:<page>` | *i.MX 8M Nano Applications Processor Reference Manual*, IMX8MNRM, **Rev. 2, 07/2022**, public PDF at nxp.com/docs/en/reference-manual/IMX8MNRM.pdf (no login). The page is the PDF page, which is also the page printed in the footer. | Rev. 2 |
| `DS:<page>` | *i.MX 8M Nano Applications Processor Datasheet for Consumer Products*, IMX8MNCEC, **Rev. 5, 09/2022**, public PDF | Rev. 5 |
| `GS` | NXP, *Getting Started with the i.MX 8M Nano EVK Board*, document GS-8MNANOLPD4-EVK, web page at nxp.com (last modified 2019-11-19 as the page states) | see 5.1 |
| `SDK` | NXP MCUXpresso SDK documentation, "Switch to Download Mode" for `evkmimx8mn`, version 26.12.00 | |
| `U:<file>:<line>` | U-Boot v2023.10 | tag v2023.10 |
| `uuu` | `nxp-imx/mfgtools` `README.md` | commit `8f1b8711` |
| `Z:<file>:<line>` | upstream Zephyr in the cache's workspace, commit `af17c0c8` (2026-07-28); `HAL` is its `modules/hal/nxp`, commit `1e91007b` | |
| `M:<line>` | Mesa 26.2.1 `src/etnaviv/hwdb/nxp/gc_feature_database.h` (as `src/core/gpu/vivante/profile.rs` cites) | tag mesa-26.2.1 |
| `T:<file>:<line>` | this tree | main `8a150ca5c` |
| `survey` | `docs/notes/pre-study-imx8mn-evk.md`: what the board's own survey read. Used only as a cross-check, never as a source of a value. | |

The i.MX 8M Plus values come from the tree (`T:`), which cites the 8M Plus reference manual (IMX8MPRM Rev. 3, 08/2024), and from Linux's 8M Plus files where the tree has none. The 8M Plus reference manual itself was not re-read here.

## Verdict in nine lines

1. The GPU block is the same Vivante GC7000UL at the same register base 0x38000000 and the same GIC SPI 3 on both SoCs. [L:imx8mn.dtsi:1267-1270; L:imx8mp.dtsi:2203-2206; RM:23, RM:925; DS:3]
2. The clocks differ: the 8M Nano has **one** GPU clock gate for core and shader (CCGR79) where the 8M Plus has CCGR70 (3D) and separate GPU2D; its core and shader roots are limited to **600 MHz** (the 8M Plus: 1000 MHz); the root slices (3, 4, 24, 25) and the mux codes the tree uses are the same. [RM:305, RM:307, RM:346-347; L:drivers/clk/imx/clk-imx8mn.c:435-436,455-456,566,572; T:driver/rust/src/gpu/vivante/power.rs:61-69]
3. The power domain differs more: **one** GPC domain, GPUMIX (PGC index 23, register block 0xDC0), where the 8M Plus has GPUMIX and GPU3D; the GPC register offsets (power-up trigger 0xF8, power-down 0x104, handshake 0x1FC, A53 mapping 0xEC) and the handshake bits (request 9 and 11, acknowledge 27 and 29) are not the 8M Plus's. [RM:605, RM:608, RM:687-688; L:drivers/pmdomain/imx/gpcv2.c:28,90-94,179-182,1257-1269]
4. There is a GPU reset, `SRC_GPU_RCR` at 0x30390040, bit 0, which the 8M Nano reference manual's own GPUMIX example pulses between clock-on and handshake release. [RM:605, RM:893]
5. The EVK's memory starts at 0x40000000 like the X2's, 2 GiB in Linux's and U-Boot's EVK files; the console is **UART2** at 0x30890000, SPI 27, the same instance and address as the X2's. Zephyr's own EVK board uses UART4. [L:imx8mn-evk.dtsi:11,38-41,415; U:include/configs/imx8mn_evk.h:38,52-54; Z:boards/nxp/imx8mn_evk/imx8mn_evk_mimx8mn6_a53.dts:23-24]
6. Which EVK variant the board is: the sources point to the **LPDDR4** EVK (`8MNANOLPD4-EVK`), not the DDR4 one the plan names; section 3.1 gives the three facts, none of them settles it alone. **To read on the board** (the model plate or order code).
7. Boot ROM: BOOT_MODE[3:0] 0010 eMMC (USDHC3), 0011 SD (USDHC2), 0001 USB serial download; on the EVK SW1101 positions 1-4 are those bits in reverse order (eMMC `0100`, SD `1100`, SDP `1000`, 1 = ON). Serial download needs the USB-C port J301 and a hand on SW1101. [RM:736-737, RM:749; GS; SDK]
8. Mesa's NXP database has two rows with the ids Linux gives for this SoC's two known revisions, `gc7000UL_6200` (0x6202) and `gc7000ULN_v122` (0x6203); against `gc7000ULN_v123` (0x6204, the 8M Plus) the 0x6203 row differs in the ids and four feature bits none of which `ChipProfile` reads; the 0x6202 row differs in `streams` (8, not 16) and in many unread bits. [M:15263,17945,18839; L:drivers/gpu/drm/etnaviv/etnaviv_hwdb.c:73-76,105-108]
9. Zephyr has `imx8mn_evk/mimx8mn6/a53` and `.../a53/smp`; it carries no GPU node, no GPC node and puts its RAM at 0x93C00000, 1 MiB. A yakogl board for it is a new board directory, not a variant of the X2's. [Z:boards/nxp/imx8mn_evk/imx8mn_evk_mimx8mn6_a53.dts:43-46; Z:boards/nxp/imx8mn_evk/board.yml:1-12]

## 1. (a) The GPU block

### 1.1 What the tree uses for the i.MX 8M Plus

`T:driver/rust/src/gpu/vivante/power.rs:61-72` powers the GC7000UL by writing four clock roots, two gates, then the GPC's GPUMIX and GPU3D domains:

- roots, slice / mux / post divider: core 3 / 010 / 1 (mux 100 with `vivante-1000mhz`), shader 4 / 010 / 1, GPU AXI 24 / 001 / 1, GPU AHB 25 / 001 / 2 (`power.rs:56-65`); mux 010 is SYSTEM_PLL1 (800 MHz) for core and shader, mux 001 is SYSTEM_PLL1 for AXI and AHB;
- gates: CCGR87 (GPUMIX bus) then CCGR70 (GPU3D) (`power.rs:69`);
- domains: `GPU_SHARE_LOGIC` (PGC index 7, trigger bit 7, A53 mapping bit 9, handshake request bit 9 and acknowledge bit 25) then `GPU_3D` (PGC 9, trigger bit 9, mapping bit 11, no handshake) (`T:driver/rust/src/soc/imx8mp/gpc.rs:111-141`); the GPC's registers are PUP 0xD8, PDN 0xE4, PWRHSK 0x190, A53 mapping 0x1CC (`gpc.rs:352-355`).

The Armadillo-X2 board file gives the GPU node base 0x38000000, size 32 KiB, GIC SPI 3 and `clock-frequency` 800 MHz (`T:driver/boards/atmark/armadillo_x2/armadillo_x2_mimx8ml8_a53.dts:78-86`).

### 1.2 Base address, interrupt, size

| Item | i.MX 8M Nano | i.MX 8M Plus (tree / Linux) | Same? |
|---|---|---|---|
| GPU register base | 0x38000000, size 0x8000 [L:imx8mn.dtsi:1267-1269; RM:23 "3800_0000 3800_FFFF GPU REG 64KB"] | 0x38000000, size 0x8000 for the 3D core [L:imx8mp.dtsi:2203-2205; T:armadillo_x2_mimx8ml8_a53.dts:80] | yes |
| GPU interrupt | GIC SPI 3, level high; "3 GPU3D" in the RM's interrupt list [L:imx8mn.dtsi:1270; RM:925] | GIC SPI 3 [L:imx8mp.dtsi:2206; T:armadillo_x2_mimx8ml8_a53.dts:84] | yes |
| GPU2D block | none (the 8M Nano has no 2D GPU in Linux's tree or the RM's GPU chapter) [L:imx8mn.dtsi:1267-1291; RM:3341-3343] | a second block at 0x38008000 [L:imx8mp.dtsi:2220] | no |
| GPU disable fuse | `GPU3D_DISABLE` at 0x450[24] [RM:801] | not read here | |
| GIC | GICv3, distributor 0x38800000, redistributors 0x38880000 [L:imx8mn.dtsi:1293-1296; Z:dts/arm64/nxp/nxp_mimx8mn_a53.dtsi:65-68] | same addresses [L:imx8mp.dtsi:2288-2291] | yes |
| CCM / GPC bases | CCM 0x30380000 [Z:nxp_mimx8mn_a53.dtsi:195-197]; GPC 0x303A0000 [L:imx8mn.dtsi:674-676; RM:610] | CCM 0x30380000, GPC 0x303A0000 [T:armadillo_x2_mimx8ml8_a53.dts:81-82; L:imx8mp.dtsi:760-762] | yes |

The part's GPU, as its own documents name it: "GC7000UL with OpenCL and Vulkan support", core clock frequency 600 MHz, shader clock frequency 600 MHz [DS:3]; two vec4 shader execution units, OpenGL ES 3.1/3.0/2.0/1.1, "8 Vertex DMA streams", "Up to 16 programmable elements per vertex" [RM:3341-3342]. Variants without a GPU exist: MIMX8MN5, MIMX8MN3 and MIMX8MN1 are "No GPU" [DS:6-7]; the EVK's part, from `survey`'s U-Boot banner, is the Quad, i.e. MIMX8MN6 or MIMX8MN4-class; **to read on the board**: the GPU identity registers (the survey did, section 4).

### 1.3 Clocks

Roots (RM Table 5-1 "Clock Root Table", section 5.1.2), the slice index, register offset, the datasheet-level maximum, and the mux codes:

| Root | 8M Nano slice / offset / max [RM:305, RM:307] | 8M Nano mux codes [RM:305, RM:307] | 8M Plus (tree, citing IMX8MPRM Rev. 3 Table 5-1) |
|---|---|---|---|
| GPU core | 3 / 0x8180 / **600 MHz** | 001 GPU_PLL, 010 SYSTEM_PLL1, 100 SYSTEM_PLL2, 011 SYSTEM_PLL3, 101 AUDIO_PLL1, 111 AUDIO_PLL2, 110 VIDEO_PLL | slice 3 / 0x8180 / 1000 MHz, 010 = SYSTEM_PLL1 [T:power.rs:8-12] |
| GPU shader | 4 / 0x8200 / **600 MHz** | same as core | slice 4 / 0x8200 / 1000 MHz, 010 = SYSTEM_PLL1 |
| GPU AXI | 24 / 0x8C00 / 800 MHz | **010 GPU_PLL, 001 SYSTEM_PLL1**, 100 SYSTEM_PLL2, 011 SYSTEM_PLL3, 101, 111, 110 | slice 24 / 0x8C00 / 800 MHz, 001 = SYSTEM_PLL1 |
| GPU AHB | 25 / 0x8C80 / 400 MHz | same as AXI | slice 25 / 0x8C80 / 400 MHz, 001 = SYSTEM_PLL1 |

The slices, offsets, bus maxima and the SYSTEM_PLL1 mux codes (010 for core and shader, 001 for AXI and AHB) are the tree's. Linux's tables agree with the RM: the core and shader parents are `{osc_24m, gpu_pll_out, sys_pll1_800m, sys_pll3_out, sys_pll2_1000m, ...}` and AXI and AHB `{osc_24m, sys_pll1_800m, gpu_pll_out, ...}` [L:drivers/clk/imx/clk-imx8mn.c:46-53,78-85; L:drivers/clk/imx/clk-imx8mp.c:49-52,97-104 for the 8M Plus]; registers `gpu_core` 0x8180, `gpu_shader` 0x8200, `gpu_axi` 0x8C00, `gpu_ahb` 0x8C80 [L:clk-imx8mn.c:435-436,455-456].

Gates: the 8M Nano has **CCGR79 "GPU3D" at 0x44F0** (core and shader) and **CCGR87 "GPU bus" at 0x4570** (AXI and AHB) [RM:346-347, RM:747; L:clk-imx8mn.c:566 `gpu_core_root_clk` 0x44f0, :572 `gpu_root_clk` 0x4570]. The 8M Plus uses CCGR70 "GPU3D" for core and shader and CCGR87 for the bus [T:power.rs:14-17,69; L:clk-imx8mp.c:665,679]. The RM's own GPUMIX example writes `CCM_CCGR(79)` and `CCM_CCGR(87)` [RM:605]. The 8M Nano has no `GPU2D` gate.

Rates:

| Source | Core / shader | AXI | AHB | GPU PLL |
|---|---|---|---|---|
| RM maxima [RM:305, RM:307] | 600 MHz | 800 MHz | 400 MHz | |
| Datasheet [DS:3] | core 600 MHz, shader 600 MHz | | | |
| Mainline Linux `imx8mn.dtsi` [L:imx8mn.dtsi:1276-1289] | 400 MHz from `gpu_pll_out` | 800 MHz from `sys_pll1_800m` | 400 MHz from `sys_pll1_800m` | 1200 MHz |
| NXP `lf-6.18.y` [N:imx8mn.dtsi:1333-1346] | **600 MHz** from `gpu_pll_out` | 800 MHz, `sys_pll1_800m` | 400 MHz, `sys_pll1_800m` | 1200 MHz |
| 8M Plus, tree and Linux | 800 MHz from SYSTEM_PLL1 (1000 MHz from SYSTEM_PLL2 in overdrive) [T:power.rs:50-58; L:imx8mp.dtsi:2212-2216] | 800 MHz | 400 MHz | not used |

So a SYSTEM_PLL1 (800 MHz) core clock, what the tree writes for the 8M Plus, is **above the 8M Nano's 600 MHz maximum** [RM:305]; 600 MHz needs the GPU PLL (1200 MHz /2, mux 001) as NXP's device tree sets it, or SYSTEM_PLL1 /2 = 400 MHz as mainline's does (the root's post divider). The GPU PLL is the Anatop register at 0x64 on both SoCs (`gpu_pll` base + 0x64 [L:clk-imx8mn.c:354,363,375,385; L:clk-imx8mp.c:445,456,467,478]; the 8M Nano HAL names `GPU_PLL_GEN_CTRL` at offset 0x64 [HAL:mcux/mcux-sdk/devices/MIMX8MN6/MIMX8MN6_ca53.h:7427]). The study did not read its rate programming. **Decided** since: `driver/rust/src/soc/imx8mn/gpu_power.rs` (`gpu_pll_on`, `clocks_on`) programs the GPU PLL to 1200 MHz and runs core and shader from it at **600 MHz** (mux 001, /2), with AXI and AHB at 800 and 400 MHz from SYSTEM_PLL1; the register words, their sources and the order of the PLL's writes are in `docs/notes/imx8mn-gc-differences.md` section 6, and section 6.4 there lists what is not yet checked on the board (the PLL's lock, the muxes' switch, stability at 600 MHz).

The device-tree clock list of the GPU node (`reg` = GPU AHB, `bus` = GPU bus root, `core` = GPU core root, `shader` = GPU shader) and of the GPUMIX domain (core root, shader, bus root, AHB) [L:imx8mn.dtsi:695-702,1271-1275] has four clocks like the 8M Plus's 3D node [L:imx8mp.dtsi:2207-2211].

### 1.4 Power domain

| Item | i.MX 8M Nano | i.MX 8M Plus (tree) |
|---|---|---|
| Domains for the GPU | **GPUMIX only** (`pgc_gpumix`, PGC `power-domain@2`, `IMX8MN_POWER_DOMAIN_GPUMIX` = 2); the GPU node's `power-domains` is `pgc_gpumix` [L:imx8mn.dtsi:695-702,1290; L:include/dt-bindings/power/imx8mn-power.h:11] | GPUMIX, GPU2D, GPU3D; the 3D node uses `pgc_gpu3d`, which itself needs `pgc_gpumix` [L:imx8mp.dtsi:826-852,2217] |
| PGC index, register block | index 23, `GPC_PGC_CTRL(23)` = 0x800 + 23 x 0x40 = 0xDC0 [L:gpcv2.c:240; RM:608 "0xDC0 ~ 0xDFF: GPUMIX"] | GPUMIX index 19 = 0xCC0, GPU3D index 21 = 0xD40 [L:gpcv2.c:251,253; T:gpc.rs:111-141] |
| PU power-up / power-down trigger registers | 0xF8 / 0x104 [L:gpcv2.c:93-94; RM:610; RM:605 example `0x303A00F8`, `0x303A0104`] | 0xD8 / 0xE4 [L:gpcv2.c:90-91; T:gpc.rs:352-353] |
| Trigger bit | bit 7 (`IMX8MN_GPUMIX_SW_Pxx_REQ`) [L:gpcv2.c:130; RM:605] | bit 7 GPUMIX, bit 9 GPU3D [L:gpcv2.c:145,147] |
| A53 mapping register, bit | 0xEC, bit 9 (`IMX8MN_GPUMIX_A53_DOMAIN`) [L:gpcv2.c:28,65; RM:605 `0x303A00EC`] | 0x1CC, bit 9 GPUMIX, bit 11 GPU3D [L:gpcv2.c:29,79,81] |
| Handshake register | `GPC_PU_PWRHSK` **0x1FC** [L:gpcv2.c:159; RM:612] | 0x190 [L:gpcv2.c:158; T:gpc.rs:354] |
| Handshake bits | request bits **9 and 11** (NOC2GPUMIX, GPUMIX2NOC power-down request, active low), acknowledge bits **27 and 29** [L:gpcv2.c:179-182; RM:687-688; RM:605 example] | request bit 9, acknowledge bit 25 [L:gpcv2.c:190,197; T:gpc.rs:111-121] |
| Other | `keep_clocks` set [L:gpcv2.c:1268] | GPUMIX `keep_clocks` set; GPU3D not [L:gpcv2.c:1029,1046-1054] |

The ADB400 pair is two bridges on the 8M Nano (NOC2GPUMIX and GPUMIX2NOC, each with its own request and acknowledge) against one on the 8M Plus; the tree's `Adb { req, ack }` holds one pair (`T:gpc.rs:111-121`), so the 8M Nano got its own domain type: `PuDomain` in `driver/rust/src/soc/imx8mn/gpc.rs` lists the two request bits in the order they are raised (11, then 9) and holds both acknowledge bits as one mask.

The reference manual's power-on example for the GPUMIX (RM 5.2.9.4 "Example Code 4", [RM:605]) is, in order: set the A53 mapping (`0xEC`); clock off `CCGR79`, `CCGR87`; trigger PDN (bit 7 of 0x104); to power on, trigger PUP (bit 7 of 0xF8); `CCGR87` and `CCGR79` on (value 0x02); **assert and release `SRC_GPU_RCR` bit 0**; set the handshake request bits 11 then 9 (power-down request cleared), waiting for the acknowledges in bits 29 and 27. The example is the GPU/DISP/HSIO flow of one chip; it differs from the tree's 8M Plus order (clocks, gates, GPUMIX, handshake, GPU3D: `T:power.rs:34-41`), and the tree's own module text says the 8M Plus RM states no such order. **Decided** since, in `driver/rust/src/soc/imx8mn/gpu_power.rs` (`power_on_marked`) and `driver/rust/src/soc/imx8mn/gpc.rs`: GPU PLL; the four clock roots; the gates CCGR87 then CCGR79; the GPUMIX power-up (A53 mapping, PUP trigger bit 7 awaited until it self-clears, `PCR` cleared, `PSR` cleared if it was set); the `SRC_GPU_RCR` pulse; the two handshake requests, bit 11 then bit 9, one write each; one wait for both acknowledges, bits 29 and 27 (a missing one is a warning, and the identity read decides); a 50 us settle. Clocks come before the domain as in Linux, not after it as in the example; the example's PDN trigger is not part of it. That a GPU starts this way from a powered-down GPUMIX is not shown here.

There is **no BLK_CTRL for the GPU** on the 8M Nano: the generic i.MX8M block-control driver names no GPU domain and the 8M Nano's only block control in Linux's tree is the display one (`IMX8MN_DISPBLK_PD_*` in `imx8mn-power.h:11-14`) [L:drivers/pmdomain/imx/imx8m-blk-ctrl.c (no match for "gpu"); L:include/dt-bindings/power/imx8mn-power.h:11-14]. The 8M Plus's GPU path likewise has none in Linux (the tree's has none).

### 1.5 Reset

The GPU has one reset on the 8M Nano, `GPU_RESET` (bit 0) of `SRC_GPU_RCR`, address 0x3039_0040 (RM section 6.5.4.8) [RM:875, RM:893]; the RM's GPUMIX example pulses it after the clocks are on [RM:605]. Linux's device tree carries no `resets` property on the GPU node on either SoC [L:imx8mn.dtsi:1267-1291; L:imx8mp.dtsi:2203-2218], and `power.rs` does no reset. Whether the 8M Plus has a GPU reset in its own SRC was not read. **Decided** for the code: `driver/rust/src/soc/imx8mn/gpu_power.rs` pulses it, held 5 us, between the GPUMIX power-up and the handshake, when it is given the SRC's base, which the board's power-on does by default (`CONFIG_YAKOGL_IMX8MN_GPU_SRC_RESET`, `driver/zephyr/lib/board/imx8mn/`). Whether a cold GPU needs the pulse is still **to read on the board**.

### 1.6 What NXP's kernel adds

NXP's galcore platform file sets `gcvPLATFORM_FLAG_LIMIT_4G_ADDRESS` for `fsl,imx8mq-gpu`, `fsl,imx8mm-gpu` and `fsl,imx8mn-gpu` and not for the 8M Plus [N:drivers/mxc/gpu-viv/hal/os/linux/kernel/platform/freescale/gc_hal_kernel_platform_imx.c (`lf-6.12.y`):1935-1938]; the RM lists the GPU's physical address as 32 bits [RM:3342 "Physical address 32 bits"]. The 8M Nano's DRAM ends at 0xBFFFFFFF [RM:22], below 4 GiB, so this costs nothing on the EVK; it matters for any buffer placement above 4 GiB, and it is the same 32-bit limit the tree's carve-out already respects (`T:armadillo_x2_mimx8ml8_a53.dts:70`, 0x80000000).

NXP's device tree also has a `imx8_gpu_ss` node (compatible `fsl,imx8mn-gpu`, `reg` = DRAM 0x40000000 size 0x80000000 and a "contiguous_mem" window) that only the galcore driver reads [N:imx8mn.dtsi:1376-1382]; yakogl does not use it.

## 2. (b) Memory, debug UART, interrupt controller

### 2.1 DRAM

| Item | i.MX 8M Nano EVK | X2 (i.MX 8M Plus) |
|---|---|---|
| DRAM base | 0x40000000 [RM:22 "4000_0000 BFFF_FFFF 2048MB DDR Memory"; U:include/configs/imx8mn_evk.h:52-53; L:imx8mn-evk.dtsi:38-41] | 0x40000000 [T:armadillo_x2_mimx8ml8_a53.dts:54] |
| EVK size | 2 GiB: `PHYS_SDRAM_SIZE 0x80000000` [U:imx8mn_evk.h:54]; Linux `memory@40000000` 0x80000000 [L:imx8mn-evk.dtsi:38-41]; NXP's [N:imx8mn-evk.dtsi (`lf-6.18.y`):27-29] | the X2 board file describes 1 GiB at 0x40000000 [T:armadillo_x2_mimx8ml8_a53.dts:54-56] |
| Largest address range of the SoC | 0x40000000-0xBFFFFFFF with 2 GiB [RM:22]; the memory map's whole-chip entry is 0x40000000-0xFFFFFFFF, 3072 MB [RM:20] | up to 0xFFFFFFFF |
| Memory type the part supports | LPDDR4-3200, DDR4-2400 [DS:3] | |
| U-Boot load addresses (NXP's U-Boot 2023.10 EVK header) | `kernel_addr_r` 0x42000000, `fdt_addr_r` 0x48000000, `scriptaddr` 0x40000000 [U:imx8mn_evk.h:26-33] | |

### 2.2 Which EVK this is (DDR4 or LPDDR4)

The plan names the board `8MNANOD4-EVK`. Three facts from sources:

1. The part's DDR4 limit is DDR4-2400 and LPDDR4 is -3200 [DS:3]; the survey reads "DRAM rate 3200MTS" from U-Boot's SPL (`survey` 1.1). A DDR4 EVK cannot run at 3200 MT/s on this part.
2. Linux's two EVK files differ in the model string: `imx8mn-evk.dts` "NXP i.MX8MNano EVK board", `imx8mn-ddr4-evk.dts` "NXP i.MX8MNano DDR4 EVK board" [L:imx8mn-evk.dts:13; L:imx8mn-ddr4-evk.dts:12]. The board's own `/proc/device-tree/model` is "NXP i.MX8MNano EVK board" and U-Boot's `fdtfile` is `imx8mn-evk.dtb` (`survey` 1.1); U-Boot's defconfigs name `imx8mn-evk.dtb` for the LPDDR4 target and `imx8mn-ddr4-evk.dtb` for the DDR4 one [U:configs/imx8mn_evk_defconfig:11,27; U:configs/imx8mn_ddr4_evk_defconfig:11,27; U:arch/arm/mach-imx/imx8m/Kconfig:155-171].
3. U-Boot's `board_name` "DDR4 EVK", which the survey read, is **not** evidence: the string is set unconditionally by the one `imx8mn_evk.c` that both the LPDDR4 and the DDR4 target build [U:board/freescale/imx8mn_evk/imx8mn_evk.c:36-43].

The sources therefore point at the LPDDR4 EVK (NXP's name `8MNANOLPD4-EVK`, the guide's own document id `GS-8MNANOLPD4-EVK`); the order code is **to read on the board** (its label) and does not change anything in the tree: the SoC, the GPU, the 2 GiB at 0x40000000, the console and the boot ROM are the same for both variants in all the files above. The difference matters only to the DRAM training in the bootloader, which yakogl does not do (U-Boot SPL does it).

### 2.3 Debug UART

| Item | EVK (Linux, U-Boot, NXP's guide) | Zephyr's board | X2 |
|---|---|---|---|
| Console UART | **UART2**: `stdout-path = &uart2` [L:imx8mn-evk.dtsi:10-12]; `&uart2 { /* console */ ... }` [L:imx8mn-evk.dtsi:415-419]; U-Boot `console=ttymxc1,115200` [U:imx8mn_evk.h:38]; Linux names UART2 `ttymxc1` (alias `serial1 = &uart2`) [L:imx8mn.dtsi:35-38] | **UART4** (`zephyr,console = &uart4`) [Z:imx8mn_evk_mimx8mn6_a53.dts:23-24,73-78] | UART2 [T:armadillo_x2_mimx8ml8_a53.dts:44-45,159-163] |
| Base, interrupt | 0x30890000, size 0x10000, GIC SPI 27 [L:imx8mn.dtsi:860-863; RM:29 "3089_0000 3089_FFFF UART2 64KB"; HAL:MIMX8MN6_ca53.h:135 `UART2_IRQn = 59` = 32 + 27] | UART4 0x30A60000, SPI 29 [Z:nxp_mimx8mn_a53.dtsi:213-216] | UART2 0x30890000, SPI 27 [L:imx8mp.dtsi:1098] |
| Pads | `UART2_RXD` and `UART2_TXD`, DCE mode, pad control 0x140 [L:imx8mn-evk.dtsi:641-644] | UART4 pins (`uart4_default`) [Z:imx8mn_evk-pinctrl.dtsi:19-26] | UART2_RXD / UART2_TXD [T:armadillo_x2-pinctrl.dtsi] |
| Speed | 115200 [U:imx8mn_evk.h:38] | 115200 [Z:imx8mn_evk_mimx8mn6_a53.dts:74] | 115200 [T:armadillo_x2_mimx8ml8_a53.dts:161] |

The UART2 base address, the SPI number and the pad names are the same on the 8M Nano and the 8M Plus, so the X2's `uart2_default` pin block and `uart2` node carry over unchanged in form (the pad register addresses are the SoC's, to be taken from the 8M Nano's HAL pinctrl include `nxp/nxp_imx/mimx8mn6dvtjz-pinctrl.dtsi` [Z:imx8mn_evk-pinctrl.dtsi:7]).

The EVK's USB debug port is the micro-B connector **J901**: NXP's guide tells to connect the cable "into Debug UART port J901", and says the FTDI chip exposes two serial ports, the lower-numbered for the Cortex-A53 and the higher for the Cortex-M [GS, section 1.4]. That matches Zephyr's board using UART4 (the M7's console) and Linux and U-Boot using UART2 for the A53; it also matches the survey's finding that the A53 console is the adapter's second interface. Ball numbers of UART2's pads were not looked up; **to read from the schematic** (an NXP login is needed for the EVK's design files, so none was read).

### 2.4 Interrupt controller

GICv3 at 0x38800000 / 0x38880000, the same as the 8M Plus's, [L:imx8mn.dtsi:1293-1299; Z:nxp_mimx8mn_a53.dtsi:65-72]; the architectural timer's PPIs are 13, 14, 11, 10 [Z:nxp_mimx8mn_a53.dtsi:52-63]. Four Cortex-A53 cores, 1.2 GHz class, [Z:nxp_mimx8mn_a53.dtsi:23-50].

## 3. (c) Boot ROM, boot switches, and putting an image on the board

### 3.1 Boot modes and fuses (RM chapter 6.1, "System Boot")

`BOOT_MODE[3:0]` is sampled on the rising edge of POR_B and readable in `SRC_SBMR2` [RM:736].

| BOOT_MODE[3:0] | Mode | Source |
|---|---|---|
| 0000 | boot from fuses (BT_FUSE_SEL = 0: jump to serial downloader; = 1: normal flow with the fuses' device) | RM:736-738 |
| 0001 | USB serial download | RM:736 |
| 0010 | internal boot, eMMC, USDHC3 by default | RM:736, RM:749 (Table 6-8) |
| 0011 | internal boot, SD, USDHC2 by default | RM:736, RM:749 |
| 0100 / 0101 | NAND 8-bit, 256 / 512 pages per block | RM:736, RM:749 |
| 0110 / 0111 | FlexSPI 3B read / Hyperflash 3.3 V | RM:737, RM:749 |
| 1000 | eCSPI boot | RM:737, RM:749 |

Boot fuses (RM Table 6-2): `BT_FUSE_SEL` 0x470[28]; `SDP_DISABLE` 0x480[21] (serial download disable); `FORCE_BT_FROM_FUSE` 0x480[20]; `RECOVER_ECSPI_BOOT_EN` 0x480[25]; `BT_FREQ` 0x480[9]; low-power boot 0x480[15:14] [RM:740]. Serial download "can be disabled by fuse" [RM:789]. Whether any is blown on the board is **to read on the board** (the survey did not read fuses). The ROM jumps to the serial downloader if the internal boot fails [RM:738], and tries the SD/MMC manufacture mode first (enabled by default; a card whose detect pin is low is assumed to hold an image; `DISABLE_SDMMC_MFG` turns it off) [RM:791].

Image offsets the ROM reads [RM:787, Table 6-24]: SD 32 KB (GPT); eMMC 0 in a boot partition, 32 KB in the user area; FlexSPI NOR 4 KB. U-Boot's own board document puts `flash.bin` at 32 KB of the SD card [U:doc/board/nxp/imx8mn_evk.rst:47-51]. The eMMC boot partition is selected by the extended CSD's `BOOT_PARTITION_ENABLE` [RM:774].

USB boot is only on the USB OTG port, as a HID device, VID 0x1FC9, PID 0x013E (string "SE Blank 815") [RM:789]; the image must be contiguous [RM:789].

### 3.2 The EVK's switches

NXP's getting-started guide, Table 1 (section 1.6), "SW1101 [D1-D10]", `1 = ON, 0 = OFF, X = don't care`, SW1102 not used for boot [GS]:

| Boot media | SW1101 D1-D10 |
|---|---|
| eMMC / SDHC3 | `0100xxxxxx` |
| microSD / SDHC2 | `1100xxxxxx` |
| NAND | `0010xxxxxx` |
| SDP (serial download) | `1000xxxxxx` |

Read against RM Table 6-1 this is consistent if D1 is BOOT_MODE[0] and D4 is BOOT_MODE[3]: eMMC `0100` = BOOT_MODE 0010, SD `1100` = 0011, SDP `1000` = 0001, NAND `0010` = 0100 (the reading is this note's own inference from the two tables; no schematic was read). NXP's MCUXpresso SDK page gives the same download setting, "Set the board boot mode to Download Mode [ SW1101:1000[1-4] ]", and "the SERIAL port is J301 on the base board" for the USB cable [SDK]. The power connector is J302 and the power switch SW101 [a Segger page repeats this; not an NXP source, not relied on].

Caveats about these documents: the guide that is public is the one for the **LPDDR4** EVK (GS-8MNANOLPD4-EVK; no DDR4 guide turned up, see 2.2), its page states a "last modified" of 2019-11-19 and no revision number, and the board hardware user's guide and schematics are behind an NXP login and were not read. The boot switch table is the same for the two memory variants as far as the sources show; **to read on the board**: the switch positions actually set (the farm has no remote access to them; the survey names a person for any change).

### 3.3 Ways to put an image on the board without a person

| Path | What it needs | Source | Needs a person? |
|---|---|---|---|
| U-Boot `loady` / `loadb` over the console, then `go` or `booti` | the console at 115200 and a ymodem sender on the host; `CMD_LOADB` defaults to y, `loady`, `loadx` and `loadb` are one handler [U:cmd/Kconfig:1230-1235; U:cmd/load.c:1169-1190]. At 115200 baud the line moves at most about 11.5 kB/s (115200 bit/s over 10 bits per byte; this note's arithmetic), about 28 minutes for a 20 MB image. | U-Boot | no |
| `tftpboot` / `dhcp` | U-Boot's `BOOT_TARGET_DEVICES` lists `mmc 1`, `mmc 2` and `dhcp` [U:imx8mn_evk.h:16-19]; `CMD_TFTPBOOT` is a U-Boot command [U:cmd/Kconfig:1845]; the survey read a cabled Ethernet link with a lease (`survey` verdict 9) | U-Boot, survey | no, if the U-Boot on the board has the command and a TFTP server is reachable (**to read on the board**) |
| `fatload` / `ext4load` from the eMMC's boot partition (or the SD card) | the files already on the FAT partition; writing new files needs a way to put them there (the survey's restore path) | U-Boot distro boot | no, for files already there |
| `uuu` over USB | SDP mode (SW1101 `1000`) and a USB cable from the host to **J301**; "uuu -b emmc u-boot.imx" writes the eMMC boot partition and the U-Boot must have fastboot enabled [uuu:44-46]; the ROM's HID VID/PID is above [RM:789] | NXP | **yes**: a switch and a cable at the board; no flash path, boot-medium switch or USB host is registered on the farm |
| SD card with `flash.bin` at 32 KB | SW1101 `1100` and a card | RM:787; U:doc/board/nxp/imx8mn_evk.rst:47-56 | **yes** |

The two paths without a person are the console's and U-Boot's network. The mains plug and the two U-Boot paths cover a one-shot boot (nothing written to storage); a standalone boot from the board's own storage needs a write to the eMMC from U-Boot or from the running Linux, or `uuu`.

## 4. (d) The GPU part: Mesa's NXP database rows

Mesa 26.2.1's NXP file has twelve `gc7000*`-named rows (:7217, :8111, :11687, :12581, :13475, :14369, :15263, :17945, :18839, :19733, :20627, :21521); four carry the ChipID 0x7000 and ProductID 0x70003 of this GPU family: `gc7000UL_6200` (:15263), `gc7000ULN_v122` (:17945) and two `gc7000ULN_v123` rows (:18839, :19733). The other eight are other products by name (`gc7000nanoultra_*` have ProductID 0x70005, :7221, :8115; `gc7000L_*`, `gc7000XSVX_*`, `gc7000L_DEC400`); they were not compared field by field and no source ties them to the 8M Nano.

Which rows can an 8M Nano carry, by the ids the sources give:

- Linux's etnaviv hardware database has, for model 0x7000, the rows revision 0x6202 / product 0x70003 / customer 0 (`etnaviv_hwdb.c:73-76`), revision **0x6203** / 0x70003 / customer **0x4** (:105-108), and revision 0x6204 with product and customer matched as wildcards (:137-140). They are Mesa's `gc7000UL_6200`, `gc7000ULN_v122`, and (`gc7000ULN_v123`, eco 0 and 1) [L:drivers/gpu/drm/etnaviv/etnaviv_hwdb.c:73-76,105-108,137-140; M:15265-15269,17947-17951,18841-18845,19735-19739]. Linux's source names no SoC for any of them; the one hint is that its clock-gating workaround covers 0x6202 and 0x6203 alike and not 0x6204 [L:drivers/gpu/drm/etnaviv/etnaviv_gpu.c:645-653].
- No NXP or Linux source read here ties a revision to the 8M Nano: NXP's device tree and galcore name the SoC (`fsl,imx8mn-gpu`) and not the revision [N:imx8mn.dtsi:1376-1378]. The reference manual and the datasheet give "GC7000UL" [DS:3; RM:3339-3343].
- The board itself, as read by the survey (not a source), has ChipRevision 0x6203, CustomerID 0x4, EcoID 0: `gc7000ULN_v122` (`survey` verdict 3). That is the row to use; the 0x6202 row is listed because Linux knows it and an 8M Nano of an earlier silicon could carry it (the survey's board is silicon revision 1.0).

### 4.1 The fields `ChipProfile` reads

`ChipProfile` is `T:src/core/gpu/vivante/profile.rs:26-138`; the 8M Plus values are `GC7000UL_IMX8MP` (:141-175). Mesa lines for each row below:

| `ChipProfile` field (hwdb name) | `gc7000ULN_v123` eco 0 (8M Plus, :18839) | `gc7000ULN_v122` (0x6203, :17945) | `gc7000UL_6200` (0x6202, :15263) |
|---|---|---|---|
| `model` (ChipID) | 0x7000 :18841 | 0x7000 :17947 | 0x7000 :15265 |
| `revision` (ChipRevision) | 0x6204 :18842 | **0x6203** :17948 | **0x6202** :15266 |
| `product` (ProductID) | 0x70003 :18843 | 0x70003 :17949 | 0x70003 :15267 |
| `eco` (EcoID) | 0x0 :18844 (the second v123 row, :19733, has eco 0x1 :19738) | 0x0 :17950 | 0x0 :15268 |
| `customer` (CustomerID) | 0x11 :18845 | **0x4** :17951 | **0x0** :15269 |
| `temp_registers` (TempRegisters) | 0x40 :18849 | 0x40 :17955 | 0x40 :15273 |
| `threads` (ThreadCount) | 0x200 :18850 | 0x200 :17956 | 0x200 :15274 |
| `shader_cores` (NumShaderCores) | 2 :18851 | 2 :17957 | 2 :15275 |
| `instructions` (InstructionCount) | 0x200 :18852 | 0x200 :17958 | 0x200 :15276 |
| `constants` (NumberOfConstants) | 0x140 :18853 | 0x140 :17959 | 0x140 :15277 |
| `pixel_pipes` (NumPixelPipes) | 1 :18866 | 1 :17972 | 1 :15290 |
| `streams` (Streams) | 0x10 :18875 | 0x10 :17981 | **0x8** :15299 |
| `varyings` (VaryingCount) | 0x10 :18876 | 0x10 :17982 | 0x10 :15300 |
| `non_power_of_two` (REG_NonPowerOfTwo) | 1 :19036 | 1 :18142 | 1 :15460 |
| `wideline_triangle_emu` | 0 :19297 | 0 :18403 | 0 :15721 |
| `no_oneconst_limit` (SH_NO_ONECONST_LIMIT) | 0 :19246 | 0 :18352 | 0 :15670 |
| `no_index_const_on_a0` | 0 :19245 | 0 :18351 | 0 :15669 |
| `movai_movar_dirty_data_fix` | 1 :19645 | 1 :18751 | 1 :16069 |
| `texld_u_fix` | 0 :19272 | 0 :18378 | 0 :15696 |
| `tx_border_clamp_fix` | 0 :19291 | 0 :18397 | 0 :15715 |
| `evis` (REG_Evis) | 0 :19173 | 0 :18279 | 0 :15597 |
| `fe_draw_direct` | 0 :19315 | 0 :18421 | 0 :15739 |
| `multiview_render` | 0 :19314 | 0 :18420 | 0 :15738 |
| `pe_advance_blend_part0` | 0 :19275 | 0 :18381 | 0 :15699 |
| `tx_unnormalized_coord` | 0 :19317 | 0 :18423 | 0 :15741 |

`reads_lane_z_literals`, `fs_mul_zw_split`, `vs_mul_zw_split` and `line_width_range` are not hardware-database bits: they are measured on the board, and **to read on the board** for the 8M Nano (the 8M Plus profile's values are `T:profile.rs:160-162,174`). The `name`, `renderer` and `lookup` entries are the tree's own.

What differs from the 8M Plus row, whole-row (every field of the three rows compared, 890 fields each):

- `gc7000ULN_v122` against `gc7000ULN_v123` eco 0: **only** ChipRevision (0x6203 against 0x6204), CustomerID (0x4 against 0x11) and four bits: `MC_FCCACHE_BYTEMASK` (0 against 1, :18379 / :19273), `FE_PATCHLIST_FETCH_FIX` (:18382 / :19276), `DE_2D_FAST_CLEAR` (:18429 / :19323), `IMGLD_WIDTH_LT16_FIX` (:18457 / :19351). None is a `ChipProfile` field. (This agrees with the survey's own count of four bits.)
- `gc7000ULN_v123` eco 1 against eco 0: only EcoID.
- `gc7000UL_6200` against `gc7000ULN_v123` eco 0: ChipRevision, CustomerID; `Streams` 8 against 16 (:15299 / :18875); `LocalStorageSize`, `L1CacheSize`, `USC_MAX_PAGES` 0x10 against 0x8 (:15279,15282,15287 / :18855,18858,18863); and 25 more feature bits (the EVIS "no" set :15853-15860, `SH_ROBUSTNESS_FIX`, `TX_SEAMLESS_CUBE`, `TX_SNORM_SUPPORT`, `PE_A8B8G8R8`, `REG_ZCompression`, `VMSAA`, `V4Compression`, ...).

`streams` becomes the back end's `GC_MAX_VERTEX_ELEMENTS` (`T:src/core/gpu/vivante.rs`), which bounds both the streams and the vertex elements it programs; `GL_MAX_VERTEX_ATTRIBS` does not come from it but is the fixed `MAX_VERTEX_ATTRIBS` (`T:src/core/gl_limits.rs`). The 8M Nano's reference manual says "8 Vertex DMA streams" and "up to 16 programmable elements per vertex" [RM:3341]. Read on the board since: the GPU reports **8** vertex streams, which agrees with the manual and not with the v122 row's 16 (`docs/notes/imx8mn-gc-differences.md` section 4.2). The profile keeps the row's 16, and a small test's draws with 16 streams, not a stress test, come out right on the board (`T:tools/cts/log/2027-01-01-imx8mn-gltest-fa7426f5-streams16/README.md`).

## 5. (e) Zephyr's board for the part

Upstream Zephyr (commit `af17c0c8`) has `boards/nxp/imx8mn_evk` (`board.yml`: name `imx8mn_evk`, "i.MX8MN EVK (Cortex-A53)", SoC `mimx8mn6`, variant `smp`, cpucluster `a53`) with two files for the A53 [Z:boards/nxp/imx8mn_evk/board.yml:1-12]. Its SoC include is `dts/arm64/nxp/nxp_mimx8mn_a53.dtsi`, and the HAL has the device `MIMX8MN6` (`HAL:mcux/mcux-sdk/devices/MIMX8MN6/`, with `MIMX8MN6_ca53.h`).

| Item | Zephyr `imx8mn_evk/mimx8mn6/a53` | The X2 board (`driver/boards/atmark/armadillo_x2`) |
|---|---|---|
| Console / shell | UART4 [Z:imx8mn_evk_mimx8mn6_a53.dts:23-24,73-78] | UART2 [T:armadillo_x2_mimx8ml8_a53.dts:44-45,159-163] |
| RAM (`zephyr,sram`) | `dram: memory@93c00000`, 1 MiB [Z:...a53.dts:25-26,43-45]; the board leaves the rest of the DRAM to whatever loaded it | `memory@40000000` 1 GiB with `memory@60000000` 256 MiB as `zephyr,sram` [T:...a53.dts:54-60] |
| Cores | `cpu@0`, `cpu@1`, `cpu@2` `status = "disabled"`, one A53 left [Z:...a53.dts:29-41]; the `smp` variant has all four [Z:...a53_smp.dts] | SMP, 4 CPUs [T:armadillo_x2_mimx8ml8_a53_defconfig:21-23] |
| GIC | GICv3 0x38800000 / 0x38880000 [Z:nxp_mimx8mn_a53.dtsi:65-72] | same addresses (SoC include) |
| GPU, GPC | **none** (no node in the SoC include; CCM at 0x30380000 only [Z:nxp_mimx8mn_a53.dtsi:195-199]) | `gpu3d` node with `reg-names = "gpu", "gpc", "ccm"` [T:...a53.dts:78-86] |
| Memory attributes | `CONFIG_ARM64_VA_BITS_36`, `PA_BITS_36`, `CONFIG_XIP=n`, `AARCH64_IMAGE_HEADER` [Z:imx8mn_evk_mimx8mn6_a53_defconfig:3-15] | the same five [T:armadillo_x2_mimx8ml8_a53_defconfig:5-15] |
| How an image is loaded | `board.cmake` offers only the J-Link runner, `--flash-sram` [Z:board.cmake:5-8] | an `Image` booted by U-Boot or kexec (`board.yml` header) |
| Other | Ethernet (AR8031 PHY), I2C3 with a PCA6416, GPIO1 [Z:...a53.dts:48-71,84-99] | none of them |

The SoC include's UART2 and UART4 use compatible `nxp,imx-iuart`, the same as the 8M Plus include's [Z:nxp_mimx8mn_a53.dtsi:201-206,213-218]. Differences that touch a yakogl 8M Nano board: the console must be UART2 (the Zephyr board's UART4 is the Cortex-M's console on this EVK, section 2.3); the RAM section is not Zephyr's 1 MiB at 0x93C00000 but a region the loader and the GPU carve-out decide (a design question for the `zephyr-board` item, not decided here); the GPU and GPC nodes are the board's own, as the X2's are (a `yakogl` driver node with the GPU, GPC and CCM bases); and Zephyr has no runner for U-Boot, so the board file brings its own build row.

## 6. What the study left to read on the board, and what has answered it since

| Question | Why open | Where it lands |
|---|---|---|
| GPU ChipRevision, CustomerID, EcoID and feature words | no source ties a revision to the 8M Nano; the survey read 0x6203 / 0x4 / 0 (row `gc7000ULN_v122`) and no feature word | ids answered: `docs/notes/imx8mn-gc-differences.md` section 1, and the identity line of `tools/cts/log/2026-12-26-imx8mn-gltest-6fcd71dc/console.txt` (rev 0x6203, customer 0x4, eco 0); that console prints features, minor0 and minor1 only |
| `Streams`, line-width range, lane-z behaviour | measured values, not database bits | line width and lane-z answered: `docs/notes/imx8mn-gc-differences.md` section 4.1; `Streams` answered: the GPU reports 8 (section 4.2 there); the profile keeps 16, and a small test with 16 streams passed on the board (`tools/cts/log/2027-01-01-imx8mn-gltest-fa7426f5-streams16/`) |
| Core clock: GPU PLL at 600 MHz, SYSTEM_PLL1 /2 at 400 MHz | the RM's 600 MHz maximum, two devices trees with two rates | decided: GPU PLL 1200 MHz /2 = 600 MHz, `driver/rust/src/soc/imx8mn/gpu_power.rs`; `docs/notes/imx8mn-gc-differences.md` section 6 (6.4: not checked on the board) |
| Cold-boot order, the reset pulse, the two-bridge handshake | the RM's example is a different flow from the tree's | decided: `driver/rust/src/soc/imx8mn/gpu_power.rs` (order and reset pulse) and `driver/rust/src/soc/imx8mn/gpc.rs` (GPUMIX power-up, handshake), section 1.4; a cold GPU start and the need for the pulse are not shown |
| EVK variant (LPDDR4 or DDR4) | section 2.2 | label on the board |
| Fuses: `SDP_DISABLE`, `BT_FUSE_SEL`, `FORCE_BT_FROM_FUSE` | not read by the survey | needs a board session with U-Boot's `fuse` command or Linux's OCOTP; read-only |
| SW1101's present setting | the switches are not on the farm | a person, if a change is needed |
| Ball numbers of the UART2 pads, J901's FTDI channel mapping | EVK schematics need an NXP login | not needed by the code |

## 7. The differences, their evidence and what they touch

Parts of the tree: **profile** = `src/core/gpu/vivante/profile.rs`; **power and clocks** = `driver/rust/src/gpu/vivante/power.rs` and `driver/rust/src/soc/` (a new `imx8mn` module beside `imx8mp`); **Zephyr board** = `driver/boards/nxp/` (a new board directory, the plan's assumption); **runner** = `tools/board/` and `tools/board.sh` (the `access` item's files).

| # | Difference (8M Nano against 8M Plus) | Evidence | Touches |
|---|---|---|---|
| 1 | GPU base 0x38000000, SPI 3, GIC, CCM and GPC bases: the same | RM:23, RM:925; L:imx8mn.dtsi:1267-1270,1293; L:imx8mp.dtsi:2203-2206 | none (no difference) |
| 2 | No GPU2D block | L:imx8mn.dtsi:1267-1291; RM:3341-3343 | power and clocks (no CCGR69, no GPU2D domain) |
| 3 | GPU revision 0x6203 / customer 0x4 / eco 0 against 0x6204 / 0x11 (row `gc7000ULN_v122`, :17945); four unread feature bits differ; 0x6202 row exists in Linux and Mesa | M:17947-17951,18379,18382,18429,18457; L:etnaviv_hwdb.c:73-76,105-108; `survey` | profile (new `ChipProfile`, one Cargo feature) |
| 4 | `streams` 8 in the 0x6202 row, 16 in the 0x6203 row | M:15299,17981; RM:3341; `docs/notes/imx8mn-gc-differences.md` section 4.2 | profile (the board reports 8; it keeps 16, and a small test with 16 streams passed on the board, `tools/cts/log/2027-01-01-imx8mn-gltest-fa7426f5-streams16/`) |
| 5 | Core and shader clock root maximum 600 MHz, not 1000 MHz; the SYSTEM_PLL1 value 800 MHz the tree writes exceeds it | RM:305; DS:3; N:imx8mn.dtsi:1333-1346 | power and clocks (`Root` table, `vivante-1000mhz` has no meaning) |
| 6 | GPU PLL (Anatop 0x64) as the 600 MHz source, mux 001 for core and shader and 010 for AXI and AHB | RM:305,307; L:clk-imx8mn.c:46-53,78-85,354-385 | power and clocks (Anatop GPU PLL programming; the 8M Plus path does not touch it) |
| 7 | Core and shader gate CCGR79 (8M Plus: CCGR70); bus gate CCGR87 (same); no GPU2D gate | RM:346-347,605; L:clk-imx8mn.c:566,572; L:clk-imx8mp.c:665,679 | power and clocks (`GATES`) |
| 8 | Root slices 3, 4, 24, 25, their offsets, and mux 010 / 001 for SYSTEM_PLL1: the same | RM:305,307; T:power.rs:61-65 | none (reuse `Root` data) |
| 9 | One GPC domain (GPUMIX, PGC 23, block 0xDC0, trigger bit 7, mapping bit 9); no GPU3D domain | L:gpcv2.c:28,65,130,240,1257-1269; RM:608 | power and clocks (`soc::imx8mn::gpc`) |
| 10 | GPC registers: PUP 0xF8, PDN 0x104, handshake 0x1FC, A53 mapping 0xEC (8M Plus 0xD8, 0xE4, 0x190, 0x1CC) | L:gpcv2.c:28,93-94,159; RM:605,610,612 | power and clocks |
| 11 | Two ADB400 bridges, request bits 9 and 11, acknowledge bits 27 and 29 (8M Plus: one pair, 9 and 25) | L:gpcv2.c:179-182; RM:605,687-688 | power and clocks (`PuDomain` in `driver/rust/src/soc/imx8mn/gpc.rs`, section 1.4) |
| 12 | GPU reset `SRC_GPU_RCR` 0x30390040 bit 0, pulsed in the RM's example; no reset in Linux's GPU node | RM:605,875,893; L:imx8mn.dtsi:1267-1291 | power and clocks (pulsed by default, section 1.5; whether a cold GPU needs it: the board) |
| 13 | No BLK_CTRL for the GPU | L:imx8m-blk-ctrl.c; L:imx8mn-power.h:11-14 | none |
| 14 | NXP's galcore limits GPU addresses to 4 GiB for the 8M Nano (and not the 8M Plus) | N:gc_hal_kernel_platform_imx.c:1935-1938; RM:22,3342 | profile / runner (placement of the GPU carve-out below 0xC0000000) |
| 15 | DRAM base 0x40000000 (same); EVK 2 GiB, ends 0xBFFFFFFF | RM:22; U:imx8mn_evk.h:52-54; L:imx8mn-evk.dtsi:38-41 | Zephyr board (memory node), runner (load addresses) |
| 16 | Console UART2 0x30890000, SPI 27: same as the X2; Zephyr's board uses UART4 | L:imx8mn-evk.dtsi:11,415; U:imx8mn_evk.h:38; Z:...a53.dts:23-24; GS | Zephyr board (`zephyr,console = &uart2`, copy the X2's pin block), runner |
| 17 | The board is, by the sources, the LPDDR4 EVK, not DDR4; SoC and GPU unaffected | DS:3; L:imx8mn-evk.dts:13; U:configs/imx8mn_evk_defconfig:27; U:imx8mn_evk.c:36-43 | none (record the order code) |
| 18 | Boot modes: eMMC 0010 and SD 0011 on USDHC3 and USDHC2; SW1101 `0100` / `1100` / `1000` for eMMC / SD / SDP | RM:736-737,749; GS; SDK | runner (what a person must set) |
| 19 | Serial download over USB-C J301 only; a switch and a cable | RM:789; GS; SDK | runner (no unattended `uuu` path) |
| 20 | Unattended image paths: U-Boot `loady`/`loadb` at 115200 (slow), `tftpboot`/`dhcp`, `fatload` of files already on the boot partition | U:cmd/load.c:1169-1190; U:imx8mn_evk.h:16-19 | runner (`tools/board/imx8mn.sh`), standalone-boot design |
| 21 | Zephyr's board: UART4, 1 MiB at 0x93C00000, one A53 enabled (the non-SMP variant), no GPU or GPC node, J-Link runner only | Z:imx8mn_evk_mimx8mn6_a53.dts:23-45; Z:board.cmake:5-8 | Zephyr board (a new directory modelled on the X2's, not a variant of Zephyr's) |
| 22 | Linux clock-gating workaround for revisions 0x6202 and 0x6203, none for 0x6204 | L:etnaviv_gpu.c:645-653 | power and clocks (to compare with the board's behaviour; not required by the register bring-up) |

## Sources that were not available

- The EVK's hardware user's guide, schematics and the design files are behind an NXP login; the getting-started guide and the reference manual and datasheet are public and were read.
- The i.MX 8M Plus reference manual was not re-read; its numbers are the tree's, with the tree's citations.
- No hal_nxp header was needed for values beyond `GPU3D_IRQn = 35` (SPI 3) [HAL:MIMX8MN6_ca53.h:111], `UART2_IRQn = 59` [:135], `CCM_BASE` 0x30380000 [:7380] and the `GPU_PLL_*` registers at Anatop offset 0x64 [:7427]; the HAL has no GPU or GPC register header for the part.
