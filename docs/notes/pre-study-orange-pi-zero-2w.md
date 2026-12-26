<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Pre-study: Orange Pi Zero 2W (Allwinner H618, Mali-G31)

The Orange Pi Zero 2W pre-study (Allwinner H618, an Arm Mali-G31: Bifrost, arch 7, job manager; the unit read reports one shader core): what the board and its boot chain are, what upstream Zephyr already has for it, why `gpu-mali` (Valhall CSF, arch 10) does not apply as it is, what a Bifrost back end and compiler tail consist of measured against Mesa, and the ordered items that follow.

Date 2026-12-23, main `b1d184e62b`. Apart from the **[board]** reads of one unit's Linux, nothing here has run on silicon, and no file under `src/`, `driver/`, `tools/` or `third_party/` changed. Stage 5 ('More boards', `ROADMAP.md`, issue #7).

## How to read this note

Every claim carries its source. All sources were read on the host, one file at a time, at a pinned tag:

- `linux:<path>` is Linux **v6.18** (`raw.githubusercontent.com/torvalds/linux/v6.18/`). "master" is commit `204d9a62039b` (2026-12-22), read only where the note says so.
- `mesa:<path>` is Mesa **26.2.1** (tag `mesa-26.2.1`, the release vendored in part under `third_party/mesa-26.2.1/`). `B/` abbreviates `src/panfrost/compiler/bifrost/`, `C/` `src/panfrost/compiler/`.
- `uboot:<path>` is U-Boot **v2026.10**. `tfa:<path>` is Trusted Firmware-A **v2.16.0**; its lines are cited by symbol where the line number was not pinned.
- `sunxi-tools:<path>` is linux-sunxi/sunxi-tools master `2549daa189bb`.
- `zephyr:<path>` is upstream Zephyr main at `25a3404639c4` (2026-12-23); `zephyr-pin:<path>` is the commit `west.yml` pins, `af17c0c8aa2a`.
- `repo:<path>` is this tree.
- **[board]** is a read on one 1 GB unit's Linux (Armbian, kernel `6.18.64-current-sunxi64`, panfrost 1.4): the registers through `DRM_IOCTL_PANFROST_GET_PARAM`, the device tree, the clock, regulator and thermal trees; read only, recorded in issue #31625.
- **[vendor]** is orangepi.org's product page and HTML wiki. **[wiki]** is linux-sunxi.org, read from web.archive.org snapshots because the site did not answer; it is a secondary source.

Not read: the board's schematic and user manual (the vendor's download answered "quota exceeded"), the H616 datasheet and user manual, the AXP313A datasheet, the vendor BSP. Every register fact below therefore comes from Linux, U-Boot or TF-A code, not from a vendor register description. Section 9 lists what else was not read.

Linux's panfrost driver is GPL-2.0 only; section 4.3 says what follows from that.

No count, score or pass rate appears: none exists.

## Verdict in ten lines

1. The SoC is an **Allwinner H618**, which mainline treats as an H616 (same dtsi, same compatibles); four Cortex-A53, GICv2 (GIC-400), LPDDR4 in four sizes. [linux][vendor]
2. The GPU is a **Mali-G31** (`PAN_PROD_ID(7, 0, 3)`): Bifrost, **arch 7**, **job manager**. Linux drives it with **panfrost**, not panthor. It loads **no firmware**. [mesa][linux]
3. **Upstream Zephyr has the SoC and the board** (`sun50i_h618`, `opi_zero2w`), and both are **inside the `west.yml` pin**. A console image needs no new SoC or board file and nothing carried from upstream. [zephyr-pin]
4. Everything from reset to our image is **open source**: mainline U-Boot SPL (with LPDDR4 training), TF-A BL31, U-Boot. No DDR blob, no SCP firmware. [uboot][tfa]
5. The GPU's power, reset and clock are **plain MMIO**: one PRCM bit, three CCU registers. No SCMI or SMC. The supply rail is always on. [linux]
6. `gpu-mali` **does not apply as it is**. The kernel side (`csf`, `fw`, `heap`, `sched`), the command stream of `src/mali`, and the instruction set of the compiler are all CSF/Valhall. What carries over is the GLSL front end, the NIR passes, most pre-RA BIR passes, the frame-descriptor shape, the AS register set and the board pattern. [repo][mesa]
7. The compiler's Bifrost tail is the hard part: after register allocation Mesa runs a **clause scheduler** (FMA/ADD tuples, constants per clause, staging registers) and a clause packer, where Valhall has a linear tail. Byte-equality with Mesa then depends on every scheduling choice. [mesa]
8. **Display is unknown ground**: no end-to-end H616 HDMI pipeline in Linux v6.18 or master (the HDMI PHY has no mainline source), and U-Boot has no video on H616, so no framebuffer is handed over. The unit's Armbian kernel does bind `sun4i-drm` with TCON-TOP and HDMI (`card0`); no picture was checked on it. A first image is read back without a screen. [linux][uboot][board]
9. The owner has decided the licence route for the kernel side, vendoring the Bifrost files into `third_party/` and Linux first; the first target's scope, the page-table format and the board remain (section 8).
10. Next: host-only items first (references, generators, the NIR forks), then the board's Linux, then Zephyr (section 7).

## 1. The hardware

### 1.1 Board

| Item | Value | Source |
|---|---|---|
| SoC | Allwinner H618, four Cortex-A53 | [vendor]; `linux:arch/arm64/boot/dts/allwinner/sun50i-h616.dtsi:23-85` |
| Device tree | `compatible = "xunlong,orangepi-zero2w", "allwinner,sun50i-h618"`; includes `sun50i-h616.dtsi`; there is no H618 dtsi | `linux:arch/arm64/boot/dts/allwinner/sun50i-h618-orangepi-zero2w.dts:8-17` |
| RAM | LPDDR4, 1 / 1.5 / 2 / 4 GB; the dts has no `memory` node, the SPL detects the size | [vendor]; `uboot:arch/arm/mach-sunxi/dram_sun50i_h616.c:1343-1362` |
| Storage | micro SD; 16 MiB SPI NOR on board; no eMMC | [vendor]; dts `:77-82`, `:152-164` |
| Display | one mini HDMI | [vendor] |
| USB | two Type-C (USB 2.0); PHY0 is peripheral-mode and its VBUS powers the board | dts `:172-186` |
| Debug UART | UART0 on the 40-pin header, pin 8 TX (PH0), pin 10 RX (PH1), pin 6 GND; 3.3 V, 115200 | [vendor]; `linux:drivers/pinctrl/sunxi/pinctrl-sun50i-h616.c:654-667` |
| PMIC | AXP313A at I2C 0x36 on `r_i2c` (I2C, not RSB) | dts `:96-105` |
| FEL | no FEL button; the factory SPI flash holds a bootable image, which keeps the BROM out of FEL without an SD card | [wiki] |

### 1.2 The GPU node

`linux:arch/arm64/boot/dts/allwinner/sun50i-h616.dtsi:153-166`:

| Item | Value |
|---|---|
| Compatible | `"allwinner,sun50i-h616-mali", "arm,mali-bifrost"` |
| MMIO | `0x01800000`, size `0x40000` |
| Interrupts | SPI 95 "job", SPI 96 "mmu", SPI 97 "gpu", level high |
| Clocks | `CLK_GPU0` "core", `CLK_BUS_GPU` "bus" |
| Reset | `RST_BUS_GPU` |
| Power domain | `<&prcm_ppu 2>` |
| Supply (board) | `mali-supply = <&reg_dcdc1>`: AXP313A DCDC1 "vdd-gpu-sys", 0.81 to 0.99 V, `regulator-always-on` (dts `:72-75`, `:128-133`) |
| OPP table | none, at v6.18 and at master |

panfrost's match data for this compatible is `allwinner_h616_data`: one PM domain, `pm_features = BIT(GPU_PM_RT)`, no `gpu_quirks` (`linux:drivers/gpu/drm/panfrost/panfrost_drv.c:856-861`, match `:953`). The GPU node has no `iommus` property: the Mali uses its own MMU only.

### 1.3 Power, reset and clock by register

**Power domain.** `prcm_ppu` at `0x07010250` (`sun50i-h616.dtsi:892-896`), driver `linux:drivers/pmdomain/sunxi/sun50i-h6-prcm-ppu.c`. The H616 table's entry 2 is `{ "GPU", PD_H6_GPU_REG (0x254), PD_H6_GPU_GATE (BIT(0)), FLAG_PPU_NEGATED }` (`:29-35`, `:59-64`). Power-on is one read-modify-write with no delay and no status poll (`:91-109`): **clear bit 0 of `0x07010254`**. TF-A sets the R_PRCM security switch to non-secure (`tfa:plat/allwinner/common/sunxi_security.c`).

**Clocks and reset.** CCU at `0x03001000`; all from `linux:drivers/clk/sunxi-ng/ccu-sun50i-h616.c`:

| Register | What | Lines |
|---|---|---|
| `0x030` PLL_GPU | enable bit 31, lock bit 28, N bits 15:8 (+1, minimum 12), input divider bit 1, output divider bit 0; parent osc24M; the probe also sets bit 29 (lock enable) and bit 27 (output enable) | `:115-128`, `:1161-1182` |
| `0x670` GPU_CLK0 ("gpu0", the core clock) | M bits 1:0, mux bit 24 (0 = pll-gpu, 1 = gpu1), gate bit 31 | `:325-330` |
| `0x674` GPU_CLK1 ("gpu1") | parent pll-periph0-2x, M bits 1:0, gate bit 31, critical; the probe forces M = 2 "to reach a safe 400 MHz"; gpu0 is reparented to it during PLL_GPU changes | `:332-340`, `:1217-1223`, `:1245-1250` |
| `0x67c` | bus gate bit 0; reset bit 16 (set = deasserted) | `:342-343`, `:1038` |

panfrost's resume order is reset deassert, core clock, bus clock (`linux:drivers/gpu/drm/panfrost/panfrost_device.c:416-428`). **Mainline gives no target GPU frequency**: with no OPP table the only number in the sources is the 400 MHz fallback. The unit's Armbian Linux runs `gpu0` at **432 MHz** from `pll-gpu` (parent `osc24M`) and `bus-gpu` at 200 MHz (parent `psi-ahb1-ahb2`), with no devfreq device and no GPU OPP table, so the clock stays fixed [board].

**Supply.** DCDC1 is always on and shared with VDD-SYS by its name. Mainline SPL programs only DCDC2 and DCDC3 on the AXP313 (`uboot:drivers/power/Kconfig:172-214`, `uboot:board/sunxi/board.c:602-610`); TF-A reports "no regulators to set up" (`tfa:plat/allwinner/sun50i_h616/sunxi_power.c`). DCDC1 therefore stays at the PMIC's power-on default, a value not found in any source read; on the unit's Armbian Linux `vdd-gpu-sys` reads **0.90 V** (constraints 0.81 to 0.99 V, always on) [board]. If the image never changes a voltage, it needs no PMIC or I2C code.

### 1.4 Interrupt controller, timer, console

- GIC-400 (GICv2): distributor `0x03021000`, CPU interface `0x03022000` (`sun50i-h616.dtsi:360-369`).
- Arch timer, PPIs 13/14/11/10; `osc24M` is 24 MHz (`:113-145`).
- UART0: `snps,dw-apb-uart` at `0x05000000`, `reg-shift 2`, `reg-io-width 4`, SPI 0 (`:443-454`). The SPL leaves it at 24 MHz input, 115200, gate and reset set, PH0/PH1 muxed (`uboot:arch/arm/mach-sunxi/clock_sun50i_h6.c:77-94`, `uboot:arch/arm/mach-sunxi/board.c:136-139`).
- PSCI 0.2 over SMC (`:129-132`), served natively by BL31: CPU on/off, system off, system reset; no suspend (`tfa:plat/allwinner/common/sunxi_native_pm.c`).
- Watchdog: `allwinner,sun50i-h616-wdt` at `0x030090a0` (`:231-237`). It is not a DesignWare WDT; `linux:drivers/watchdog/sunxi_wdt.c` was not read.

## 2. The boot chain

BROM (AArch32), then the SPL from sector 16 (8 KiB) of the SD card (`uboot:doc/board/allwinner/sunxi.rst:117-122`), then a FIT with TF-A BL31 and U-Boot.

- **Header.** eGON (`"eGON.BT0"`), a 32-bit additive checksum (`uboot:include/sunxi_image.h:34-81`, `uboot:tools/sunxi_egon.c:144-166`). A TOC0 (secure boot) form exists; whether a unit has the fuse burnt needs the board.
- **SPL.** Switches to AArch64 by an RMR warm reset (`uboot:arch/arm/mach-sunxi/rmr_switch.S`), runs at EL3, sets up the AXP313 over I2C, and trains the DRAM. The DRAM driver is GPL source with board parameters in `uboot:configs/orangepi_zero2w_defconfig:4-15`; its header says the PHY is "completely unknown" and the driver "has plenty of magic numbers" (`uboot:arch/arm/mach-sunxi/dram_sun50i_h616.c:1-14`). Open, complete, reverse-derived.
- **BL31.** Runs from DRAM at `0x40000000`, 256 KiB (`BL31_BASE`/`BL31_LIMIT`, `tfa:plat/allwinner/common/include/platform_def.h`); v6.18's dtsi reserves the same range (`sun50i-h616.dtsi:102-110`); the unit's Armbian device tree reserves 512 KiB (`secmon@40000000`, size `0x80000`) [board]. The BL33 entry is a **build-time constant**, `PRELOADED_BL33_BASE ?= 0x4a000000` (`tfa:plat/allwinner/common/allwinner-common.mk`); BL33 is entered at **non-secure EL2** (`SPSR_64(MODE_EL2, ...)`, `tfa:plat/allwinner/common/sunxi_bl31_setup.c`).
- **U-Boot proper** runs at EL2 and "can load any AArch64 code (using the "go" command)" (`uboot:board/sunxi/README.sunxi64:91-96`).

Three ways to start our image, none needing a closed blob:

| Route | How | Entry |
|---|---|---|
| (a) U-Boot `go` | mainline image on the card; `fatload mmc 0:1 <addr> zephyr.bin; go <addr>`. This is upstream Zephyr's recipe for the board (`zephyr:boards/xunlong/opi_zero2w/doc/index.rst:43-69`) and the form of the OK3572-C's typed one-shot (`repo:tools/board/ok3572-c.sh:10-19`) | non-secure EL2; the MMU, cache and interrupt state `go` leaves was not read |
| (b) BL33 in the FIT | our binary in place of U-Boot proper, loaded at `PRELOADED_BL33_BASE`; the FIT image keeps `os = "u-boot"` for the SPL to find it (`uboot:common/spl/spl_atf.c:268-311`) | non-secure EL2, PSCI available |
| (c) USB FEL | `sunxi-fel spl` runs the SPL and returns to FEL; `sunxi-fel uboot` loads the FIT's images and starts an AArch64 firmware through RMR (`sunxi-tools:fel.c:824-850`, `:994-998`, `:1566-1572`) | as (b); plain `reset64` enters at EL3 with no PSCI |

Route (c) needs the BROM in FEL: a card with `fel-sdboot.sunxi`, or the head of the SPI flash erased ([wiki]). The H618's die revision moves the RVBAR alias (`0x08100040` instead of `0x09010040`); U-Boot's stub and sunxi-fel pick it from `0x03000024` (`uboot:arch/arm/include/asm/arch-sunxi/boot0.h:44-50`, `sunxi-tools:soc_info.c:653-673`).

**Display.** `sun50i-h616.dtsi` has no mixer, TCON, TCON-TOP, HDMI or HDMI-PHY node at v6.18 or at master, and the board dts has no connector. The DE33 mixer and its clocks have H616 entries (`linux:drivers/gpu/drm/sun4i/sun8i_mixer.c:802-811`); `sun8i_hdmi_phy.c`, `sun8i_tcon_top.c`, `sun8i_dw_hdmi.c` and `sun4i_tcon.c` have none. U-Boot's `VIDEO_SUNXI` excludes `SUN50I_GEN_H6` (`uboot:arch/arm/mach-sunxi/Kconfig:977-985`) and nothing selects DE2 for the H616, so no scan-out is initialised and no simple-framebuffer exists. Our own HDMI would need DE33, TCON-TOP, TCON-TV, DW-HDMI and an H616 PHY sequence that only out-of-tree sources hold; none was read. The unit's Armbian kernel is such a source: it binds a display pipeline, `sun4i-drm` with TCON-TOP and HDMI (`card0`); no picture was checked on it [board].

## 3. Zephyr

### 3.1 What upstream has, at the pin

| Piece | Files | Note |
|---|---|---|
| SoC `sun50i_h618` | `zephyr-pin:soc/allwinner/sun50i_h618/` (6 files) | selects `ARM64`, `CPU_CORTEX_A53`, `ARM_ARCH_TIMER`; `NUM_IRQS` 160; no `soc.c`, no `mmu_regions.c` |
| SoC dtsi | `zephyr-pin:dts/arm64/allwinner/sun50i-h618.dtsi` | four CPUs, `arm,gic-v2`, timer, `uart0` (`snps,dw-apb-uart`, `ns16550`), GPIO banks |
| Board `opi_zero2w` | `zephyr-pin:boards/xunlong/opi_zero2w/` | console `uart0`; `zephyr,sram` at `0x40080000`; `ARMV8_A_NS`, `ARM64_BOOT_DISABLE_DCACHE`; interrupt-driven UART; one CPU |
| GPIO | `zephyr-pin:drivers/gpio/gpio_allwinner.c` | identical to main |

Merged upstream as PR #109887 (2026-06-02) and #110502. Main has since added the SID/OTP driver and a DW8250 `fifo_fill` fix (issue #117777) that the pin lacks; the fix matters only to the interrupt-driven TX path.

The generic parts apply as they are: the arm64 reset path handles an EL2 entry (`zephyr:arch/arm64/core/reset.S:261-293`), the arch core maps the image and the GIC with no SoC file (`zephyr:arch/arm64/core/mmu.c:1030-1056`), `intc_gic.c` is the driver the OK3572-C image already uses, and the ns16550 driver has the DW busy-detect read (`zephyr:drivers/serial/uart_ns16550.c:1557-1565`).

### 3.2 What upstream lacks

No sunxi CCU or pinctrl (PRs #112704 and #113247 were closed unmerged), no PPU power domain, no sunxi I2C, no AXP313A, no sunxi MMC, no sun6i watchdog, no HDMI/DE33, no Mali. The H618 dtsi has no `psci` node and the board does not set `CONFIG_SMP`: nothing read says four cores have run under Zephyr.

None of this blocks us: every Mali board here drives its SoC's GPU power and clock from the driver crate, uses the console as the boot loader left it, and runs one CPU (`repo:driver/boards/forlinx/ok3572_c/ok3572_c.dts:23-28`, `repo:driver/rust/src/soc/rk3572.rs:3-16`).

### 3.3 What a board port here adds

Modelled on the OK3572-C, whose SoC had to be defined here; the H618's does not.

| Piece | Model in this tree | Status for the H618 |
|---|---|---|
| Zephyr SoC and dtsi | `repo:driver/soc/rockchip/rk3572/`, `repo:driver/dts/arm64/rockchip/rk3572.dtsi` | none needed: the pin has them |
| Zephyr board | `repo:driver/boards/forlinx/ok3572_c/` (5 files) | either upstream's `opi_zero2w` as it is, or a board of ours under `driver/boards/xunlong/` with this tree's conventions (256 MiB window, `KERNEL_VM_SIZE`, a watchdog node, a `psci` node for `SYSTEM_RESET`); the name must not collide with the pin's |
| Board glue | `repo:driver/zephyr/lib/board/ok3572_c/` (watchdog in the early hook, marker, bounded feed, PSCI end) | new; the watchdog is the sun6i IP, so a new IP module beside `repo:driver/rust/src/ip/dw_wdt.rs` |
| SoC power module | `repo:driver/rust/src/soc/rk3572.rs` | new `soc::h618`: section 1.3's four registers; smaller than the RK3572's, with no SCMI part |
| Board GPU sequence | `repo:driver/rust/src/board/ok3572_c_gpu.rs` | new; only the power step and the `GPU_ID` read carry over (section 4) |
| Mali OSAL board half | `repo:driver/zephyr/lib/board/ok3572_c/ok3572_c_mali.c` (`repo:src/osal/zephyr_mali_board.h:38-57`) | new, after section 4's OSAL contract |
| Runner | `repo:tools/board/ok3572-c.sh`, `repo:tools/ok3572_uboot_console.py` | new `tools/board/<name>.sh`; route (a) or (b) of section 2 |
| `docs/standalone-boot.md` section | its "Raspberry Pi Zero 2 W" section | new |

The RAM window must stay clear of the secure monitor's reservation at `0x40000000` (256 KiB in BL31's limits and v6.18's dtsi, 512 KiB in the unit's Armbian device tree) and of wherever U-Boot relocates; U-Boot's relocation on this board was not read.

## 4. The GPU: runtime side

### 4.1 Identity and status in Mesa

- `BIFROST_MODEL(PAN_PROD_ID(7, 0, 3), "G31", "G31", MODEL_ANISO(ALL), MODEL_TB_SIZES(8192, 8192))`, no quirks (`mesa:src/panfrost/model/pan_model.c:79`). The arch revision is not part of the match (`mesa:src/panfrost/model/pan_model.h:118-127`).
- Mesa lists the G31 as OpenGL ES 3.1 and claims conformance for the G52, G57 and G610 only (`mesa:docs/drivers/panfrost.rst:5-27`).
- The largest effective tile is 16x16 below arch 10 (`mesa:src/panfrost/lib/pan_props.h:84-93`).
- Linux knows it as model `0x7003` with one revision row, r1p0, carrying `HW_ISSUE_TGOX_R1_1234` (`linux:drivers/gpu/drm/panfrost/panfrost_gpu.c:226-227`, `panfrost_issues.h:241-244`). The unit read is **r0p0** (`GPU_ID` `0x70930000`), so `HW_ISSUE_TGOX_R1_1234` is not set: panfrost's probe reports issues `0x400`, `HW_ISSUE_9435` only [board].

### 4.2 What differs from arch 10

| Subject | Arch 7 (G31) | Arch 10 (what `src/mali` does) |
|---|---|---|
| Submission | job chains: a job header with type, index, two dependencies and `next`; per frame a vertex/tiler chain, then a fragment job (`mesa:src/panfrost/lib/pan_jc.h:138-212`, `mesa:src/gallium/drivers/panfrost/pan_jm.c:189-297`) | a CSF command stream (`repo:src/mali/cs.rs`) |
| Draw | one INDEXED_VERTEX job (IDVS), or a COMPUTE (vertex) plus a TILER job; the pair is needed whenever the shader writes `gl_PointSize` (`pan_jm.c:950-1027`, `mesa:B/bifrost_nir.c:1170-1188`) | `RUN_IDVS` |
| Fragment state | one Renderer State descriptor plus a Blend descriptor per target (`mesa:src/gallium/drivers/panfrost/pan_cmdstream.c:670-706`) | shader program, DCD, resource tables |
| Attributes, varyings | Attribute and Attribute Buffer records; varyings are attribute records too (`pan_cmdstream.c:2289-2936`) | buffer descriptors, varying buffer offsets |
| Viewport, UBOs, textures | Viewport descriptor; Uniform Buffer records; textures with Surface With Stride payloads (`pan_cmdstream.c:828-844`, `:1437-1459`, `mesa:src/panfrost/lib/pan_texture.c:151-155`) | scissor/DCD fields, resource tables, plane descriptors |
| Framebuffer | the same shared emitter, v7 field positions; the tiler pointer is the 192-byte Bifrost Tiler Context (`mesa:src/panfrost/lib/pan_desc.c:1369-1514`) | same shape |
| Tiler heap | one growable buffer; Linux grows it in 2 MiB steps on an MMU translation fault (`linux:drivers/gpu/drm/panfrost/panfrost_mmu.c:544-655`, `:804-893`) | firmware-managed chunks (`repo:driver/rust/src/gpu/mali/heap.rs`) |
| Frame preload | a pre-frame draw; the G31 needs `SHADER_MODE_ALWAYS` for full-screen operations (`mesa:src/gallium/drivers/panfrost/pan_fb_preload.c:1194-1199`) | pre-frame DCD |
| Firmware | none: no `firmware` string in panfrost's sources | the CSF firmware (`fw.rs`, `csf.rs`) |

`v7.xml` and `v10.xml` go through the same `gen_pack.py`. Of the 43 enum names that both files have, 33 are identical (same attributes, values) and 10 differ: `Format`, `Block Format`, `Draw Mode`, `Texture Dimension`, `Attribute Type`, `Pixel Kill`, `Pre Post Frame Shader Mode`, `S Format`, `ZS Format` and `Color Buffer Internal Format`. Seven structs are identical as well (`Blend Function`, `Blend Equation`, `RT Buffer`, `RT Clear`, `Tiler Weights`, `Framebuffer Padding`, `Framebuffer pointer`), a struct only when every type its fields name is shared. So the enums that `blend.rs`, `program.rs` and `backend.rs` import from `genxml::v10` are mostly shared (blend equation and function, register file format, colour format, sample pattern, `Func`, `MSAA` and others), but not all: `Format` and `Pixel Kill` are not. The other descriptors exist only in one of them or differ in layout; `shared.rs` generated from both files holds the identical set.

Two facts of the v7 frame the tables above do not say. The framebuffer descriptor carries a ZS/CRC extension (`ZS CRC Extension`, `v7.xml:1124`) only when the frame has a depth or stencil view or an enabled CRC buffer: `has_zs_crc_ext` (`mesa:src/panfrost/lib/pan_desc.c:1384-1385`) sets `Has ZS CRC Extension` in the parameters (`:1447`) and `zs_crc_extension_present` in the tag that goes into the low bits of the descriptor's address (`:1507-1512`); the extension is emitted before the render targets (`:1502-1504`). And the IDVS job holds two Draw sections: the vertex one, built by `jm_emit_vertex_draw`, takes the **vertex** Renderer State (`batch->rsd[MESA_SHADER_VERTEX]`, `mesa:src/gallium/drivers/panfrost/pan_jm.c:477-489`), the fragment side takes the fragment one.

### 4.3 The kernel side, and its licence

Design decision 1 of the T6 port transcribes panthor under its MIT option (`repo:driver/docs/nanopc-t6-mali.md:2945-2951`). **panfrost has no such option**: every source file of `linux:drivers/gpu/drm/panfrost/` read is `GPL-2.0`, and `linux:drivers/iommu/io-pgtable-arm.c` is `GPL-2.0-only`. Only the UAPI header `linux:include/uapi/drm/panfrost_drm.h` is MIT. The same decision already says what to do with a GPL-only driver: "facts and file:line only", as for the RK3588's power-domain, clock and page-table drivers. The sequences below are stated in that form.

The minimal sequence, from panfrost (facts, with their lines):

1. SoC power, reset, clocks (section 1.3).
2. Soft reset: mask GPU interrupts, clear `RESET_COMPLETED`, `GPU_CMD` = soft reset, poll the raw status (`panfrost_gpu.c:60-102`).
3. Identify: `GPU_ID`, the feature words, `AS_PRESENT`, `JS_PRESENT`, the present masks (`panfrost_gpu.c:245-350`).
4. Quirk writes: for the G31 only `SC_TLS_HASH_ENABLE` in `GPU_SHADER_CONFIG`, and `GPU_TILER_CONFIG` read and written back (`panfrost_gpu.c:115-173`).
5. Power on L2, then **shader cores, then the tiler**, each by a `PWRON` write and a `READY` poll (`panfrost_gpu.c:421-450`). On CSF the firmware does the last two; `repo:driver/rust/src/gpu/mali/mod.rs:22-24` says so.
6. One address space: lock, flush, `AS_TRANSTAB`, `AS_MEMATTR`, `AS_TRANSCFG`, `UPDATE` (`panfrost_mmu.c:166-218`). The AS register offsets and commands are the numbers `repo:driver/rust/src/gpu/mali/mmu.rs:30-64` already has.
7. Submit: on slot 1 (vertex/tiler) or slot 0 (fragment) write `JS_HEAD_NEXT`, `JS_AFFINITY_NEXT`, `JS_CONFIG_NEXT`, `JS_FLUSH_ID_NEXT`, then `JS_COMMAND_NEXT` = start (`linux:drivers/gpu/drm/panfrost/panfrost_job.c:107-260`).
8. The job interrupt: read and clear `JOB_INT`, read the slot state (`panfrost_job.c:499-598`).

**Page-table format.** On this SoC panfrost uses the Mali LPAE format with the legacy `AS_TRANSCFG` (`panfrost_mmu.c:727-759`); `repo:driver/rust/src/gpu/mali/pgtable.rs` builds AArch64 4K stage-1 tables and says it is not that format. The G31's feature list has `HW_FEATURE_AARCH64_MMU` (`panfrost_features.h:99-110`), which panfrost uses only under a quirk the H616 data does not set. The AArch64 format would reuse `pgtable.rs` and `mmu.rs`'s builders, but it is not the configuration Linux exercises here; section 10.3 has the choice and the words of both.

### 4.4 This tree, piece by piece

(a) reusable as it is, (b) same shape with other values or packers, (c) CSF or arch 10 only.

| Piece | Class | Note |
|---|---|---|
| `src/mali/arena.rs`, `hooks.rs`, `trace.rs`, `genxml/pack.rs` | a | `pack.rs` gains the `padded` field type |
| `src/mali/blend.rs`, `program.rs`, `model.rs` | b | v7 adds alpha-zero-nop, alpha-one-store, the blend register format and return value; the Renderer State's uniform count and preloads; the G31 row |
| `src/mali/frame.rs`, `backend.rs` | b and c in one file | **no arch switch exists in `src/mali`**. Shared shape: tile size, hierarchy mask, framebuffer, render targets, ZS/CRC, TLS, UBO upload, preload. CSF only: queue init, heap descriptor, `emit_draw`, the kick and stream resume |
| `src/mali/cs.rs`, `genxml/v10.rs`, `v10_cases.rs`, the frame and backend tests | c | the tests assert v10 bytes |
| `tools/mali/gen_pack_rs.py` | b | refuses any `arch` but "10" (`:322-323`) and the `padded` type (`:196-197`), which `v7.xml` uses; "v10" is fixed in its output names and seed; v7's `count`/`element` attributes are unchecked |
| `src/core/osal/mali.rs` | b and c | the kick is one command stream, the heap is panthor's; a JM kick is two chain heads and the heap a VA range |
| `driver/rust/src/gpu/mali/mod.rs`, `mmu.rs`, `takeover.rs`, `mock.rs` | b | `identify` refuses arch < 10 by design (`repo:docs/notes/mali-gpu-model.md`); the host must power shader cores and tiler |
| `driver/rust/src/gpu/mali/pgtable.rs` | c or a | per the page-table question above |
| `driver/rust/src/gpu/mali/{csf,fw,heap,sched}.rs`, `sched/job.rs` | c | no v7 use |
| `driver/rust/src/board/nanopc_t6_{fw,mmu,osal,submit}.rs` | c | the shared CSF bring-up the other Mali boards reuse |
| `tools/mali/panthor/` | c | panthor's UAPI: a VM, bind at a chosen VA, a group, a sync-object fence. panfrost's has one VM per device with **kernel-chosen addresses** and no bind (`mesa:src/panfrost/lib/kmod/panfrost_kmod.c:521-621`); frames built at fixed VAs do not transfer |
| `tools/mali/drm_shim_ref.sh` | a | `--gpu g31`: the G31 id on panfrost's job-manager path, answering the unit's registers (`tools/mali/README-pan_shc.md`, "Bifrost v7") |
| `tools/mali/deqp_ref.sh`, `pan_tex_ref.sh`, `pan_zs_ref.sh`, `pan_ref_diff.py` | b | they read CSF traces and Valhall disassembly (`RUN_IDVS`, `RUN_FRAGMENT`, resource tables, shader program descriptors); a v7 trace has job headers, the Renderer State and Bifrost clauses |
| `third_party/mesa-26.2.1/` | n/a | holds `v10.xml` and the Valhall ISA files only; v7 needs `v7.xml`, the Bifrost ISA files and, for a Linux runner, `panfrost_drm.h` |

**References.** Mesa's drm-shim presents panfrost for an id below arch 10 (`mesa:src/panfrost/drm-shim/panfrost_noop.c:303-333`) and pandecode has the job-manager decoder for v7 (`mesa:src/panfrost/genxml/decode_jm.c`), so the reference method of the Valhall work extends. As shipped, the shim answers no `DRM_PANFROST_PARAM_L2_FEATURES` (`panfrost_noop.c:56-101`), which `mesa:src/panfrost/lib/kmod/panfrost_kmod.c:197-198` requires: no job-manager id makes a screen. It also answers fixed `SHADER_PRESENT`, `TILER_FEATURES` and `MMU_FEATURES` whatever the id (`panfrost_noop.c:67-72`, `:89-92`). `repo:tools/mali/mesa-drm-shim-g31.patch` answers, for the G31 id only, every `GET_PARAM` the unit answers and its DRM version 1.4 [board], so `drm_shim_ref.sh --gpu g31` builds frames for the unit's machine: one core, the unit's tile hierarchy, no AFBC, 512 threads per core and as many TLS instances, 10 tasks and 16384 registers per core.

## 5. The GPU: shader compiler

### 5.1 Where Mesa forks

Mesa has one compiler for Bifrost and Valhall: one NIR pipeline, one BIR, one register allocator. `bi_compile_variant_nir` (`mesa:B/bifrost_compile.c:4345-4657`) forks by `ctx->arch`:

| Stage | Arch 7 | Arch 9 and later |
|---|---|---|
| NIR to BIR, copy-prop, constant fold, mod-prop, CSE, DCE, push-UBO, `bi_lower_swizzle`, `bi_lower_mkvec_swz` | shared, with arch answers inside | shared |
| `bi_opt_message_preload` (`:4462-4467`) | arch 7 fragment shaders | not run |
| `va_lower_isel`, `va_optimize`, `va_lower_constants`, `va_repair_fau` (`:4480-4532`) | not run | Valhall only |
| `bi_lower_fau` (`:4560-4562`) | arch <= 8 | not run |
| pressure and iterator scheduling, `bi_register_allocate`, `bi_opt_control_flow` | shared | shared |
| after RA (`:4589-4604`) | `bi_schedule`, `bi_assign_scoreboard`, `bi_analyze_helper_terminate`, `bi_mark_clauses_td` | `va_assign_slots`, `va_insert_flow_control_nops`, `va_merge_flow`, `va_mark_last` |
| pack (`:4609-4613`) | `bi_pack_clauses` | `bi_pack_valhall` |

Two properties shape a port. The clause scheduler runs **after** register allocation, on registers. Immediates are in general not promoted to FAU on Bifrost; they live in the clause's constant pool. The exception is zero: a tuple that reads only `#0` has it demoted to the FAU zero entry and the constant is not packed (`mesa:B/bifrost/bi_schedule.c:1915-1932`), and an FMA reads `#0` through the stage passthrough (`:1860-1861`, `bi_rewrite_zero` at `:1450`).

### 5.2 The Bifrost-only tail

- **`bi_lower_fau`** (`mesa:B/bifrost/bi_schedule.c:2057-2144`): an instruction reads at most two constant words or one FAU pair, never both; what does not fit becomes a move. The exceptions and special cases: a zero source of an FMA-capable op that reads zero costs nothing (the fast-zero rule, `bi_reads_zero`, `:636-661`, `:2074-2076`); a staging source can be neither constant nor FAU (`:2069-2071`); CLPER's source 0 must be a register (`:2064-2067`); ATEST starts with its source 2 as the FAU pair (`:2119-2122`); the TEXC_DUAL descriptor takes a constant word before any source is looked at (`:2125-2131`); and no FAU on an instruction with a branch target, which needs a PC-relative constant (`:2100`).
- **`bi_schedule`** (2,201 lines): forms clauses per block, backwards. A clause holds up to eight tuples, each with an FMA and an ADD slot. A candidate must match its unit, respect one message instruction per clause, the staging registers, the tuple's single FAU-or-constant choice, three or four register reads per tuple, and the clause's flush-to-zero state (`:1097-1214`); ties go to the later instruction (`:1217-1268`). Constants are merged across the clause into 64-bit pairs (`:1495-1748`). Pseudo-ops (`CUBEFACE`, the atomics, `SEG_ADD.i64` and the `DTSEL_IMM` table ops) are split into FMA and ADD halves here (`:1308-1321`); the scheduler also rewrites an `+IADD.u32` placed on the FMA unit to `*IADDC` and a `+MUX` to `*CSEL` (`:1359-1371`).
- **`bi_scoreboard.c`** (293 lines): dependency slots and waits for the message clauses.
- **`bi_pack.c`** (740 lines) and **`bi_layout.c`** (131): the clause header, register ports per tuple, the clause formats for one to eight tuples, constants, branch offsets in quadwords, and `blend[rt].return_offset`.
- **The instruction set.** `mesa:B/bifrost/ISA.xml` (9,413 lines): 365 `<ins>`, of which 61 are IR-only pseudo instructions without an encoding (`pseudo="true"`); the 304 with an encoding are 98 on FMA and 206 on ADD (11 of them disassembly-only, `unused="true"`), with 388 encodings between them; one mnemonic can have several encodings chosen by modifier predicates, with derived fields. The BIR's ops come from three files, `IR_pseudo.xml`, `bifrost/ISA.xml` and `valhall/ISA.xml` (`mesa:B/meson.build:65-122`). Generators: `bifrost_isa.py`, `bi_packer.c.py`, `bi_opcodes.*.py`, `bi_printer.c.py`, `bi_builder.h.py`, `bi_swizzles.c.py`, `gen_disasm.py`.

Size, by `wc -l`: the Bifrost-only C is 3,368 lines without the disassembler, the Valhall-only C 3,556. They are the same size and not the same kind: the Valhall tail rewrites a one-to-one instruction list, the Bifrost tail solves a constrained packing.

### 5.3 Selection and NIR forks

Selection (`mesa:B/bifrost_compile.c`), arch 7 against Valhall: varyings by descriptor index (`LD_VAR_IMM`, `LD_VAR`) instead of buffer offsets; vertex outputs as `LEA_ATTR` plus `ST_CVT`; UBO reads as `LOAD` with a segment instead of `LD_PKA`; textures as `TEXS_2D`, `TEXS_CUBE` or `TEXC` with a descriptor, plus `VAR_TEX` and dual-texture fusion, instead of `TEX_SINGLE`; the blend return as `JUMP` to r48; derivatives as `CLPER_OLD` with a lane XOR, because the G31 has `BIFROST_LIMITED_CLPER` (`BIFROST_LIMITED_CLPER` is defined at `mesa:B/bi_quirks.h:26`, set for the G71, G72 and G31 by `bifrost_get_quirks`, `:28-42`); vertex id in r61 and instance id in r62. Arithmetic does **not** select alike: `bi_emit_alu` branches on the arch. `ishr` is `ARSHIFT` below arch 9 and `RSHIFT_OR` with the arithmetic flag from arch 9 (`mesa:B/bifrost_compile.c:3054-3058`); `fquantize2f16` sets the clause's flush-to-zero flag below arch 9 and uses a separate `FLUSH` from 9 (`:3081-3097`); an 8-bit `bitfield_select` is `MUX.i32` below arch 9 (`:3423`); 64-bit `iadd`, the 4x8 dot products, `load_core_id` and the other `_arm` core and warp queries, `load_ssbo` and the texture instructions assert arch >= 9 (`:2170-2215`, `:3308`, `:3442`, `:3449`, `:3642`). Comparisons reach selection as the `_pan` forms on every arch (`ieq_pan`, `flt_pan` and the rest) and select to `ICMP` or `FCMP` with result type `m1` (`:3253-3272`); only 8-bit ones are rewritten, and only from arch 11 (`bifrost_nir_algebraic.py:100-113`).

NIR: the option tables for arch 7 and 10 differ only in `lower_int64_options` and the 4x8 dot-product flags (`mesa:B/bifrost_compile.h:80-164`), and the late algebraic rule set is the same. The forks are a handful: `pan_nir_lower_vertex_id` runs; `nir_opt_if` with the phi flags does **not** run below arch 9, because of "an unknown scheduling issue" on the G52 (`mesa:B/bifrost_nir.c:259-265`); `bifrost_nir_opt_boolean_bitwise` runs; `pan_nir_resize_varying_io` does not; vertex outputs and fragment inputs lower to the descriptor forms; `pan_nir_lower_tex` takes its Bifrost half. Four more reach a GLSL ES 1.00 program: the gallium driver's `panfrost_nir_lower_res_indices` takes its Midgard/Bifrost half, which leaves the attribute, UBO and texture indices of ES 2 alone (`mesa:gallium/drivers/panfrost/pan_nir_lower_res_indices.c:263-269`); a vertex shader that writes gl_PointSize gets no IDVS (`mesa:B/bifrost_nir.c:1181-1183`); `pan_nir_fuse_io_cvt` fuses conversions into `load_var_pan` and `load_var_flat_pan` (`mesa:panfrost/compiler/pan_nir_fuse_io_cvt.c:53-73`); the image passes swap (`mesa:B/bifrost_nir.c:873, 879`). The pipeline's list, with what it does with each, is `docs/notes/mali-shader-nir.md` 5.6.

### 5.4 This tree's compiler

- **Reusable as it is:** the GLSL front end; `src/shaderc/online/nir/` (several passes already take `arch`); the shader-NIR pipeline order and its trace mechanism (`repo:src/shaderc/online/mali/snir/pipeline/mod.rs:113-119` has `Options.arch`; the product passes the literal 10); `rules_bifrost.rs`; `sched.rs`; copy-prop, constant fold, CSE, DCE, `control_flow`, `push_ubo`, `reorder_push`.
- **Same shape, Valhall baked in:** `bir.rs` (an op subset with Valhall-only ops and without the Bifrost ones; no FMA/ADD unit property; Valhall `flow` and `slot` fields); `snir/select.rs` and `emit.rs` (Valhall arms); mod-prop, swizzle, mkvec and branch lowering in `opt.rs`; `ra.rs`; `blend.rs`, `preload.rs`, `link.rs` (byte offsets in the varying buffer). The shader-NIR pipeline takes `Options.arch` 7 with the Bifrost forks of 5.3 (`pan_lower_tex`, `io_vs`, `io_fs` among them).
- **Valhall only:** `pack.rs`, `isa/`, `flow.rs` but for the helper analysis, `opt::lower_isel`, `fuse_add_imm`, `fuse_cmp`, `fau::lower_constants`, `ra::lower_split_64bit`; and the tools `gen_isa_rs.py`, `va_disasm_ref.sh`, `isa_ref.py`. `tools/mali/gen_nir_tables.py` fixes `GPU_ARCH = 10`. (`tools/mali/pan_shc.c` takes arch 7 and arch >= 9, with the v7 and v10 blend builders.)
- **Bifrost only, host tests:** the `yakogl-mali-bi-ir` crate (`src/shaderc/online/mali/bi_ir/`) holds Mesa's BIR as Mesa prints it and the arch-7 passes in Mesa's order: the pre-RA optimisations (`early/`), the late passes and the register allocator (`ra/`), the clause scheduler and scoreboard (`schedule/`) and the clause list (`to_clause.rs`) that `bifrost_isa`'s packer writes; each of DCE, CSE, liveness and the helper-invocation analysis is one module there. `snir/select_bifrost.rs` is the selection and `snir/compile_bifrost.rs` the one entry (`compile_bifrost`) from the pipeline's NIR to the program's bytes. Every stage is compared with Mesa's print and bytes (`tools/mali/testdata/v7`, `bir_refs.sh`). They stay host tests until the driver side exists: no Bifrost shader descriptor, varying descriptors, blend shader or IDVS split in the driver, no spilling, and an arch-7 NIR pipeline that still refuses some programs Mesa compiles (a uniform of a structure type, `gl_VertexID`, texture queries and fetches).

**The route.** A v7 back end attaches to the shader-NIR route (`repo:docs/notes/mali-shader-nir.md`), forking where Mesa forks. The older walks (`mali/nir/`, `mali/nir_fs/`) were fitted shape by shape to arch-10 reference words and have no arch parameter. So on v7 there is **no fallback**: a program the shader-NIR route refuses is refused outright, where on v10 it falls back to the walks.

### 5.5 Risks of the compiler part

1. **Byte-equality through the scheduler.** The words depend on the worklist order, the tie rule, the liveness used for temporaries, the constant merge order and where moves are spilled into other tuples. One divergence moves every later clause and branch offset. The pre-RA order that feeds it is reproduced for arch 10, and for arch 7 in `bi_ir`, whose scheduler is compared with Mesa's prints and bytes. The spill-to-move rule is the part the compared programs do not reach. The divergence the comparison did find was not in the order but in a field no print records: TEXC's `register_format`, which follows from the destination count. The post-RA inputs the board-values shim gives are the same as the earlier ones.
2. **Encoding selection has one reading.** Mesa ships no Bifrost encoding vectors like Valhall's `assembler-cases.txt`, and no Bifrost assembler; the table can be checked only through the transcribed disassembler and whole-shader references. The Valhall table has two independent XML readings. Mesa's own disassembler cannot read back every word its packer writes: the eight `BRANCH` types share one opcode and it takes the first (`BRANCH.f16`), and a compare whose encoding depends on the order of sources 0 and 1 reads equal selectors as `lt`; it prints `.reserved` there (`repo:src/shaderc/online/mali/bifrost_isa/tests.rs`).
3. **Hash-order dependence: none.** `bi_opt_fuse_dual_texture` and `bi_opt_cse` use hash sets only to look up an equal instruction (`_mesa_set_search_or_add`, `_mesa_set_remove`; `mesa:B/bi_opt_dual_tex.c:115-127`, `mesa:B/bi_opt_cse.c:142-177`) and never walk them, so the order of the set does not reach the output; what does is the equality (`mesa:B/bi_opt_cse.c`), which the transcription follows field by field.
4. **Spilling** is untranscribed for arch 10 too; with no second route, a program that needs it is refused.
5. **The reference has an open defect** in this area (the disabled `nir_opt_if` above).

## 6. Risks and open questions of the board

- **Display** has no mainline reference end to end (section 2).
- **The GPU clock and the DCDC1 voltage** are in no source read; the unit's Armbian Linux holds 432 MHz at 0.90 V with no OPP table [board] (section 1.3).
- **The GPU's registers** on the unit [board]: `GPU_ID` `0x70930000` (r0p0); `SHADER_PRESENT`, `TILER_PRESENT`, `L2_PRESENT`, `STACK_PRESENT` `0x1`, one core group; `CORE_FEATURES` 0; `AS_PRESENT` `0xff`; `JS_PRESENT` `0x7`; `L2_FEATURES` `0x07100206`; `TILER_FEATURES` `0x209` (512-byte bins, 2 hierarchy levels); `MEM_FEATURES` `0x1`; `MMU_FEATURES` `0x2821` (33-bit VA, 40-bit PA); `THREAD_FEATURES` `0x0a044000` (16384 registers per core, 10 tasks, as Mesa reads it); `MAX_THREADS` 512; `THREAD_TLS_ALLOC` 0; `THREAD_MAX_WORKGROUP_SZ` and `THREAD_MAX_BARRIER_SZ` 256; `COHERENCY_FEATURES` 0; `TEXTURE_FEATURES0..3` `0xf7fffffe`, `0xc3fff7ff`, `0xbfe1ff9f`, `0x10f6`; `JS_FEATURES0..2` `0x20e`, `0x4fe`, `0x7e` (3 to 15 are 0); `AFBC_FEATURES` `0x10001` (no AFBC); timestamp frequency 24 MHz. panfrost's probe reports features `0x27f7` (`AARCH64_MMU` and `TLS_HASHING` among them). `tools/mali/mesa-drm-shim-g31.patch` answers these values.
- **The board's Linux**: the unit's Armbian image runs mainline-type panfrost (DRM 1.4, `renderD128`), no kbase, and has no Mesa installed; its apt sources offer Mesa 27.0.0~git (Armbian beta), 25.0.7 (trixie) and 26.1.6 (trixie-backports), not 26.2.1 [board]. A Linux-first route and `tools/mali/mesa-board-ref.sh` need a Mesa on it.
- **Non-secure access.** TF-A notes that its "all peripherals non-secure" write does not work "unless a fuse is burnt" (`tfa:plat/allwinner/common/sunxi_security.c`). Linux at EL2 uses the GPU, which is the only evidence that our image can.
- **A settle time** after clearing the power gate: the Linux driver has none.
- **FEL.** No button, a booting SPI flash, and the FEL socket also powers the board; which of the two Type-C sockets is PHY0 was not found.
- **Thermal.** No throttling without our own code; critical trips at 110 °C in v6.18's dtsi (`sun50i-h616.dtsi:975-1014`), at 100 °C in the unit's Armbian device tree, whose `gpu-thermal` has one trip and no cooling device [board]; [vendor] recommends heat sinks.
- **DRAM.** Four sizes, one defconfig, reverse-derived training.
- **SD cards.** [vendor] reports cards that fail to boot the board.
- **Reset.** Whether the sun6i watchdog's reset restarts the whole boot chain was not read.

## 7. Proposed items, ordered

Host only (no board):

1. **References for a v7 id**: `tools/mali/drm_shim_ref.sh` and the reference scripts take a G31 id and the panfrost loader; `pan_shc` takes arch 7 (its driver half and a v7 blend builder).
2. **Vendoring**: `v7.xml`, the Bifrost ISA and generator files, the Bifrost disassembler, `panfrost_drm.h`, into `third_party/mesa-26.2.1/` (section 8).
3. **The descriptor generator takes an arch**: `gen_pack_rs.py` without the "10" checks, with `padded`; `genxml/v7.rs` beside `v10.rs`; the shared enums move to one place before two arches import them.
4. **The Bifrost ISA table** and its generator, with the disassembler as its check.
5. **NIR forks and v7 I/O and texture lowering** in the shader-NIR pipeline, checked against Mesa's printed NIR before any back end exists.
6. **BIR for Bifrost**: the BIR is its own step (the crate `bi_ir`: ops, unit properties, tuples and clauses). What remained of this item is the v7 selection, the pre-RA passes (`message_preload`, dual-texture fusion, `lower_fau`) and register allocation.
7. **The clause scheduler, scoreboard and packer**, then blend and preload shaders and the v7 program record.
8. **Frame descriptors, the job chain builder and draw emission** in `src/mali`, behind an arch split, against pandecode's v7 traces.

With the board's Linux:

9. **Identity read** (section 6's register list) and which driver the image runs.
10. **A runner over panfrost's UAPI** beside `tools/mali/panthor/`, with kernel-chosen addresses designed in; `gl_test` on it.

Zephyr:

11. **A console image** from the pin's `opi_zero2w` over route (a), then the board glue with the watchdog.
12. **`soc::h618`** and the GPU power step; the `GPU_ID` read from our own code.
13. **The job-manager kernel side** (identify, shader and tiler power, the AS, job slots, the job interrupt, the heap), the JM OSAL contract, and the first frame read back.
14. **dEQP-GLES2 with 0 Fail** and the benchmarks, recorded as slices, as stage 5 asks.

Items 1 to 8 are the larger part and need no hardware.

## 8. Decisions that are the owner's

1. **The licence route for the kernel side: decided by the owner.** panfrost is GPL-2.0 only; the kernel side takes decision 1's rule for GPL-only drivers, facts and file:line only (section 4.3).
2. **Vendoring: decided by the owner.** The Bifrost files of item 2 are vendored in `third_party/mesa-26.2.1/`, as `v10.xml` is.
3. **The first target's scope**: GLES2 `gl_test` only, or more. It decides whether CRC, MSAA, MRT, blend shaders and instancing are in the first v7 frame builder. AFBC is not among them: this GPU does not offer it (`AFBC_FEATURES` `0x10001` [board]; `mesa:src/panfrost/lib/pan_props.c:92-98`).
4. **Linux first: decided by the owner**, as decision 2 of the T6 port. It costs the panfrost runner (item 10) and separates back-end defects from kernel-side defects.
5. **The page-table format** (section 4.3), after one board experiment.
6. **Which board**: the RAM size, and whether one joins the farm with a console bridge.

## 9. Not read

- Vendor: the schematic, the user manual, the H616 datasheet and user manual, the AXP313A datasheet, the vendor BSP and its boot0.
- Linux: `sunxi_wdt.c`; the display drivers' internals; any mailing-list series for H616 HDMI; panfrost's headers `panfrost_job.h`, `panfrost_mmu.h`, `panfrost_gem.h`; `panfrost_gem.c`, `_devfreq.c`, `_perfcnt.c` and `_dump.c` beyond a grep; `io-pgtable-arm.c` outside its Mali LPAE lines.
- U-Boot: the state `go` leaves; relocation and load addresses on this board; the DRAM timing file in detail; whether SPL or TF-A writes `CNTFRQ_EL0`.
- TF-A: `sunxi_cpu_ops.c` and the die-variant handling in detail; the registers at BL33 entry.
- Mesa: `pan_shader.c`, `pan_screen.c`, `pan_format.c` and the AFBC files for v7; `bi_schedule.c` and `bi_pack.c` outside the ranges cited; `bifrost/ISA.xml` beyond three entries and its counts; `pan_blend.c`'s fixed-function conditions for arch 7.
- Zephyr: the diffs of the closed CCU and pinctrl PRs; whether upstream's `opi_zero2w` builds against the pin with this tree's module list (no build was run).
- This tree: `frame.rs` and `backend.rs` were outlined by function list and grep, so the shared-against-CSF split inside them is an estimate; the bodies of the compiler's `bir.rs`, `opt.rs`, `ra.rs` and `snir/select.rs` were read by header and function list.

## 10. The job-manager kernel side

What the code of issue #33058 relies on, and why it is built the way it is. What has run on the board is in the issue, with the open work.

### 10.1 Where it lives, and what it shares with the CSF side

- `repo:driver/rust/src/soc/h618.rs` (feature `h618`): the GPU's power domain, clock, reset and bus gate (`gpu_up`), and the SoC watchdog (`wdt_arm`, `wdt_feed`, `wdt_stop`). The C entries are `repo:driver/rust/src/ffi/h618.rs` (`yd_h618_*`, declared in `repo:driver/rust/include/yakogl_drivers.h`).
- `repo:driver/rust/src/gpu/mali/jm.rs` (feature `mali`): the job-manager kernel side, next to the CSF code; `jm/mock.rs` is its register model for the host tests.
- Shared with the CSF side by making it common, not by copying: the reset's clear-command-poll (`gpu::mali::reset_polled`, with the poll period and budget as a parameter: panthor's 1 µs and 100 ms, panfrost's 10 µs and 10 ms then 100 µs and 10 ms), the power of one block (`gpu::mali::block_power_on`, the L2's sequence, now also the shader cores' and the tiler's), the AS's configuration half and its lock (`gpu::mali::mmu::as_set_config`, `mmu::lock`), the page-table builder (`gpu::mali::pgtable`) and the carve-out's page runs (`gpu::mali::pages::PageRuns`, which `board::nanopc_t6_osal` now uses). The CSF side writes the same words in the same order as before; its tests are unchanged.
- `gpu::mali::identify` still refuses arch 7. A caller that wants a job-manager GPU asks `jm::identify_jm`, which takes the G31 (arch 7, product 3) only: another Bifrost or Midgard GPU needs its own quirk and issue rows first.

### 10.2 Facts the sequence follows

All from Linux v6.18's panfrost (GPL-2.0-only: facts with their lines, nothing transcribed), unless named.

- **Reset.** `GPU_CMD` takes 0x1 (soft) and 0x2 (hard) on a job-manager GPU (`panfrost_regs.h:47-49`), not the CSF's `GPU_CMD_DEF(1, n)`. The soft reset is polled every 10 µs for 10 ms, then the hard reset every 100 µs for 10 ms (`panfrost_gpu.c:60-102`). panfrost resets before it reads the identity (`:484-515`); the code reads the identity first so that a GPU it does not take sees no write.
- **Quirks of the G31 r0p0.** The model table gives features `0x27f7` and, below r1p0, only `HW_ISSUE_9435`, which every GPU has (`panfrost_features.h:99-110`, `panfrost_issues.h:141-142`, `:241-244`); the unit's panfrost printed the same pair [board]. From `panfrost_gpu_init_quirks` (`panfrost_gpu.c:115-173`) that leaves `SC_TLS_HASH_ENABLE` written to `SHADER_CONFIG`, `TILER_CONFIG` read and written back unchanged, and no `JM_CONFIG` write; the H616's match data adds no vendor quirk (`panfrost_drv.c:856-861`).
- **Power.** L2, then the shader cores, then the tiler, each a `PWRON` write and a `READY` poll, 20, 20 and 1 ms (`panfrost_gpu.c:421-450`). The host powers the shader cores and the tiler; on CSF the firmware does.
- **The address space.** A flush on a job-manager GPU is an `AS_COMMAND` (`FLUSH_MEM` or `FLUSH_PT`) after a `LOCK` of the region, not a `GPU_CMD` cache flush (`panfrost_mmu.c:138-152`). Enable: `FLUSH_MEM` over the whole VA, then `TRANSTAB`, `MEMATTR`, `TRANSCFG`, `UPDATE` (`:166-188`); disable: `FLUSH_MEM`, then 0, 0, `ADRMODE_UNMAPPED`, `UPDATE` (`:190-204`), which also kills the jobs running in the space (`:871-874`). The VM hands out 32 MiB to 4 GiB (`:745-746`).
- **Job slots.** Slot 1 vertex/tiler, slot 0 fragment (`panfrost_job.c:106-126`). A submit writes `HEAD_NEXT`, `AFFINITY_NEXT` (the shader cores), `CONFIG_NEXT` (the AS, thread priority 8, the caches cleaned and invalidated at both ends, flush reduction), `FLUSH_ID_NEXT`, then `COMMAND_NEXT` = START, and is refused while `COMMAND_NEXT` reads non-zero (`:198-262`). A slot's done and error bits are bits n and 16 + n of `JOB_INT_RAWSTAT` (`panfrost_regs.h:234-236`). After an error the slot's next command is cleared to NOP (`panfrost_job.c:521-527`); a stop is `COMMAND_NEXT` NOP then `COMMAND` HARD_STOP.
- **Order of a frame.** The vertex/tiler chain, waited for, then the fragment chain (Mesa 26.2.1 `src/gallium/drivers/panfrost/pan_jm.c:66-230`), which is what the job-manager back end's `OsalMaliJobKick` asks of an OSAL (`src/core/osal/mali.rs` on `land/zero2w-mali-jm-backend`). `jm::run_kick` takes the same two addresses, either 0.
- **Job headers.** The header and the write-value job's payload are `v7.xml`'s (Mesa 26.2.1, MIT): the type in bits 7:1 of word 4, `next` in words 6-7, the write-value payload at byte 32 (`v7.xml:1334-1351`, `:1378-1399`).

No interrupt is used: every wait polls the raw status, and the masks stay 0.

### 10.3 Choices the code states and the board settles

- **The page-table format.** Mali LPAE in the legacy address mode is the default (`jm::PtFormat::MaliLpae`), because it is what Linux ran on this unit: `AS_TRANSCFG` 0, `AS_TRANSTAB` the root with `READ_INNER` and `ADRMODE_TABLE`, `AS_MEMATTR` `0x888d88` (`panfrost_mmu.c:206-218`, `:727-736`; `io-pgtable-arm.c:144-145`, `:1213-1232`). Its walk has four levels whatever `MMU_FEATURES` says ("Mali seems to need a full 4-level table regardless of IAS", `io-pgtable-arm.c:1200-1204`), its last level has the block type, read and write in bits 6 and 7, no access flag, and outer shareability on every page (`:348-351`, `:480-549`). AArch64 4K (`Aarch64_4k`) is the second format, as Arm's kbase configures a job-manager GPU: also four levels, and no input size in `AS_TRANSCFG` (kbase of Rockchip's develop-5.10 tree, GPL-2.0: `mali_kbase_defs.h:100`, `mmu/backend/mali_kbase_mmu_jm.c:47-49`, `mmu/mali_kbase_mmu_hw_direct.c:331-346`). A three-level walk with `INA_BITS`, which 33 VA bits would allow, is what no driver runs on a Bifrost GPU, so it is not built.
- **The GPU clock.** PLL_GPU at 24 MHz x 18 = 432 MHz, the rate the unit's panfrost reported [board], so a setting the PLL runs; `gpu0` divides it by 2, 216 MHz, because the GPU's rail is whatever the boot left (the PMIC is not touched) and the 0.90 V read under Linux may be a value Linux raised. The PLL is written with `gpu0`'s gate closed and polled for lock every 100 µs for 70 ms (`ccu_common.c:25-39`), the reset deasserted, `gpu0` opened, the bus gate opened: Linux's order of reset, core clock, bus clock (`panfrost_device.c:29`, `:51`, `:67`; at runtime resume `:411-417`). The register holds N - 1 (`_SUNXI_CCU_MULT_MIN`, `ccu_mult.h:26-27`).
- **The power domain.** `PD_H6_GPU_REG` 0x254 of the PRCM, bit 0; on the H616 the domain is negated, so power-on clears the bit (`sun50i-h6-prcm-ppu.c:34-35`, `:63`, `:104-109`). Linux waits for nothing after the write; section 6's "settle time" is still the board's to read.
- **The watchdog.** The SoC's sun6i watchdog at `0x030090a0` (`sun50i-h616.dtsi:231-237`, `sunxi_wdt.c:220-227`), armed for its longest interval, 16 s, in Linux's order: the interval with a restart, the system-reset function, the enable (`sunxi_wdt.c:131-193`). The board glue arms it at `PRE_KERNEL_1` through the crate, so the window from `go` to that hook is unguarded; whether its reset restarts the boot chain is section 6's open point. PSCI's own reset is this same watchdog at its shortest interval (`tfa:plat/allwinner/common/sunxi_native_pm.c`, `sunxi_system_reset`; the H616's `sunxi_mmap.h` gives `SUNXI_R_WDOG_BASE` the address `0x030090a0`), but it does not restart the count, so an image never ends with it: a run ends by leaving the armed watchdog alone, with the GPU stopped and powered off first (`repo:tools/probes/orangepi_zero2w/noua/README.md`, "The end of a run"). On a unit without UART access the image is started and read by the route in `repo:tools/probes/orangepi_zero2w/noua/README.md`, whose U-Boot script arms this watchdog before `go`.
- **The board.** `repo:driver/boards/xunlong/orangepi_zero2w/` uses upstream's `sun50i_h618` SoC at the pin and its dtsi. Upstream's own board, `opi_zero2w`, exists at the pin; Zephyr refuses two boards of one name in its board roots, so this one is named after Linux's compatible. Its RAM window is 256 MiB at `0x40200000`, clear of the secure monitor's 512 KiB as Armbian reserves it; U-Boot's relocation on this board was not read (section 9).
- **How it is started.** The image is linked, loaded and entered at `0x40200000` (the first word of `zephyr.bin` branches to `__start`): `fatload mmc 0:1 0x40200000 zephyr.bin`, then `go 0x40200000`; upstream's `0x40080000` is wrong for it. Not `booti`: `zephyr.bin` begins with an arm64 `Image` header, which `booti` takes, but the header's flag bit 3 is clear and its text offset is 0, so `booti` moves the image to the base of DRAM, `0x40000000`, which is the secure monitor's (`uboot:arch/arm/lib/image.c`, `booti_setup`).

- **Memory the CPU shares with the GPU.** Mapped Normal non-cacheable on the CPU's side, as panfrost's write-combined objects are: the GPU is not coherent (`COHERENCY_FEATURES` 0 [board]). The CPU then owes a barrier before a register write and no cache operation; the caches of the GPU are cleaned and invalidated by the job's own configuration and by the address space's commands. An earlier cacheable mapping's lines are cleaned out once, before the first store.
- **The first jobs.** `repo:driver/rust/src/board/orangepi_zero2w_tri.rs`, the probe `opi_gpu_tri`: an address space, a write-value job whose virtual address is not its physical one, then `pf_tri`'s triangle. The driver crate has no dependency, so the frame is the bytes `src/mali/jm/` builds at the probe's addresses, generated and compared by `repo:tools/mali/panfrost/tests/opi_frame_blob.rs`; it differs from the frame Linux ran in the heap's size and end only. The heap is mapped whole: no kernel here grows it on a fault.

### 10.4 What stage 6 connects

The job-manager back end (`land/zero2w-mali-jm-backend`) asks an OSAL for `OSAL_QUERY_MALI_JM_HEAP` (one buffer, its GPU address and size) and submits `OsalMaliJobKick`. A Zephyr OSAL over this kernel side maps its carve-out through `jm::map` inside the window, enables one space with `jm::as_enable`, and takes the kick with `jm::run_kick`. Linux grows the heap on the tiler's translation faults (`panfrost_mmu.c:544-655`); `jm::wait` treats every fault as the end of the chain, so the OSAL hands out a heap mapped whole from the start.
