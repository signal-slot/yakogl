<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Pre-study: Forlinx OK3572-C (FET3572-C SoM, Rockchip RK3572, Mali-G310)

The Forlinx OK3572-C pre-study (Rockchip RK3572, Mali-G310): the SoC and the
GPU as the board's own Linux describes them, the boot chain as shipped and
the routes to start a Zephyr image without writing the eMMC, Zephyr's
Rockchip support, the GPU and its firmware against the tree's two Mali
boards, the display, what of the Verdin iMX95's G310 work this board can
carry, and the host and board items in order.

Date 2026-12-12, main `bcd80684`. The board is the farm resource
`ok3572-c` (its console is the resource `ok3572-c-console`, not used
here). It was read over ssh as root, read-only: `/proc`, `/sys`, the live
device tree, `dmesg`, debugfs, the kernel configuration, the partition
table and, with `dd` reading only, the loader and U-Boot areas and the
boot partition. Nothing on the board was written, started, stopped,
loaded or rebooted. The owner's two goals (issue #27010): use this board
for Mali-G310 work while the Verdin iMX95, the tree's G310 board, is held
for other work; and make the OK3572-C a supported board of its own.

Bare hexadecimal tokens in this note are register values, addresses,
checksums, upstream commits named with their repository, or firmware build
identifiers; none is a commit of this repository unless it says `repo:`.

## Verdict in nine lines

1. The SoC is a Rockchip RK3572 with six Cortex-A53 (CPUs 0-5) and two
   Cortex-A73 (CPUs 6-7) in three clusters, a GIC-400 (GICv2), 4 GiB of
   DRAM from `0x40000000`, and a 64 GB eMMC (58.3 GiB) booted from its user
   area (B: `/proc/cpuinfo`, the live device tree, `dmesg`). The boot CPU
   is a Cortex-A53, not the T6's Cortex-A55, and the interrupt controller
   is GICv2, not the T6's GICv3.
2. The GPU is a Mali-G310 at `0x2d000000` (2 MiB), SPI 334/332/333
   (GPU/MMU/JOB), with one shader core (`core_mask` `0x1`), arch 10.12
   revision 11, r1p0. Its power is PMU domain 1, its main clock a
   Rockchip SCMI clock over SMC, its supply the RK806's DCDC5
   (`vdd_gpu_s0`, always on). The shape is the RK3588's (the T6), not the
   i.MX 95's.
3. `0x0A0C0B04` is not a register. It is the vendor kbase's packed product
   number, one byte per field (arch major 10, minor 12, revision 11,
   product 4). The `GPU_ID` register that our `mali::ident` reads is
   predicted to be `0xACB4100x` (status nibble not known). Our kernel side
   (`identify`) and our back end (`model`) both take it as a G310; which
   G310 variant (the tile buffer size) is in `CORE_FEATURES`, which no
   read-only source on this image shows. Forlinx calls it "Mali-G310V2
   Mc1", Mesa's name for variant 1, the iMX95's: a hint to measure.
4. The vendor kbase embeds its CSF firmware in the kernel. Read out of the
   boot partition, it is a different build from the file the tree pins
   (same size, 282624 bytes; same header version `0x01050000`; same eight
   interface sections; different code bytes and build identifier). The
   pinned linux-firmware file is the one panthor names for arch 10.12 and
   has booted the iMX95's G310; that it boots this r1p0 is a board item.
5. The boot chain is Rockchip's: ROM, the idbloader in the eMMC's user
   area (DDR init v1.02 and U-Boot SPL "v5"), a FIT with TF-A BL31 v1.06,
   OP-TEE (BL32 v1.03, revision 4.8) and U-Boot "v5" (a 2025.04 base) of
   2026-06-03 in partition `uboot`, then the kernel FIT in partition
   `boot` (`bootcmd=boot_android …;boot_fit;bootflow scan -bl`,
   `bootdelay=0`).
6. kexec, the T6's first route, does not exist here: `CONFIG_KEXEC` and
   `CONFIG_KEXEC_FILE` are not set and there is no `kexec` program. The
   routes that write nothing to the eMMC are U-Boot's prompt (Forlinx
   documents SPACE and a menu entry "Exit to console") with an image sent
   over the console (`loady`), over TFTP or from a TF card or USB stick,
   and MaskROM over the OTG port. Each needs a reboot, the console lease and
   the owner's say; MaskROM also needs the OTG cable and a person at the
   buttons. Staging the image on `/userdata`, the iMX95's way, is the
   fastest prompt route and is a file write the owner has to allow.
7. Neither Zephyr (pin and `main`) nor mainline Linux, U-Boot or TF-A
   knows the RK3572; Rockchip's own kernel (`develop-6.12`), U-Boot (`v5`)
   and rkbin do. Our board needs an out-of-tree `rk3572` SoC under
   `driver/soc/` (as the tree already has for Broadcom, ST and TI parts)
   over Zephyr's GICv2 driver, the ns16550 console, the arch timer and
   PSCI; the GPU's power and clock code is new (an `rk3572` SoC module,
   with Zephyr's SCMI-over-SMC transport), modelled on `soc::rk3588`.
8. The display that is up is a 1024x600 MIPI DSI output on the VOP's
   video port 1 (whether a panel is fitted is the owner's to say); HDMI
   (by its driver names, the RK3588's DW HDMI QP and HDPTX PHY family) is
   disconnected. Nothing on the farm captures either output.
9. The GPU and compiler work of the iMX95 (gl_test and the dEQP-GLES2 tree
   on read-back, the G310 frame rules) carries over once an image runs
   here; the System Manager, WDOG3, the BBM record and the LVDS panel do
   not. The first board item that decides the plan is B1, U-Boot's prompt.

## What was read, and what was not

Prefixes used below. Line numbers are exact at the named version.

| Prefix | What, at what version |
| --- | --- |
| `B:` | the board `ok3572-c`, read on 2026-12-12 over ssh as root, read-only: Forlinx's factory image, Buildroot 2025.02.7 (`/etc/os-release`), Linux 6.12.58 built 2026-06-03 (`uname -a`). The live device tree is `/sys/firmware/fdt` decompiled with `dtc` on the host; node paths are cited as the kernel names them |
| `Z:` | Zephyr at the workspace pin `af17c0c8aa2a82a0b714a423915ad3610063ee68` (4.4.99) |
| `ZM:` | Zephyr upstream `main` at `467e846b12e6a6c2eb9436ba5e4894ed4d5c4395` (2026-12-11) |
| `L:` | mainline Linux master `4ec72f133408234710423aa2978cb6645137ea93` (`Makefile` 7.4-rc6) |
| `U:` | mainline U-Boot master `496cb67596cf83a0c75a9ccf138c6fb4069c730f` (`Makefile` 2027.01) |
| `TF:` | TF-A upstream `87cc230066271910096e025cf07376dba6c361d8` |
| `FW:` | linux-firmware `main` `3877dbee53565cc972197a5abaa8931122730498` (`gitlab.com/kernel-firmware/linux-firmware`) |
| `RK:` | Rockchip's public trees: `rockchip-linux/kernel` branch `develop-6.12` at `470f9dccbdc42e7b8a824d0a5c5640a10e9457d2` (`Makefile` 6.12.69) and `develop-6.1` at `77168c8d5ab82399f65a80e9f807b50ba37cf483`; `rockchip-linux/u-boot` branch `v5` at `18e35f2e75dd2c97c704c8a52ee9bffeef239165` (`Makefile` 2025.04) and `next-dev` at `1c535d65b8509f388d09e49fb6961f49fda35a1d`; `rockchip-linux/rkbin` `master` at `3e288fe814e059dd06833495f845cab04ac20a5c` |
| `FL:` | Forlinx's OK3572-C documents under https://docs.forlinx.net/rockchip/ok3572-c/ : the hardware manual `OK3572-C_User_Hardware_Manual.html` (`FL-HW`), the Linux 6.12.58 user manual `OK3572-C_Linux_6_12_58_User_Manual.html` (`FL-UM`), the compilation manual `OK3572-C_Linux_6_12_58_User_Compilation_Manual.html` (`FL-CM`), and the product page https://www.forlinx.net/product/rk3572-som-fet3572-c-179.html (`FL-PP`); cited by section title |
| `M:` | Mesa 26.2.1 (the tarball of `third_party/mesa-26.2.1/UPSTREAM`) |
| `repo:` | this repository at `bcd80684` |

The web sources (`ZM`, `L`, `U`, `TF`, `FW`, `RK`, `FL`) were read on
2026-12-11 through shallow `git` clones and `curl` into the task's own
temporary directory; this host refuses the web-fetch tool.

Not read:

- The board's U-Boot prompt, its console output and `bdinfo`: the console
  lease was not part of this session, and reaching the prompt needs a
  reboot (B1).
- The GPU's registers. kbase exposes the product number and the core mask
  (`B: /sys/class/misc/mali0/device/gpuinfo`, `core_mask`), not
  `CORE_FEATURES`, `L2_FEATURES`, `TILER_FEATURES`, `MMU_FEATURES` or the
  raw `GPU_ID`. Reading them through `/dev/mem` while the GPU's domain may
  be off risks an external abort on a live board, and an ioctl to
  `/dev/mali0` would be a second GPU client beside weston; neither was done.
- The bodies of Rockchip's RK3572 drivers: section 3.1 says where they
  are public; their power-domain table and clock register offsets were
  not read (U3). Upstream TF-A has no RK3572 and rkbin ships Rockchip's
  BL31 as a binary; no source of the board's BL31 (its SCMI clock server)
  was found (section 3.1).
- Arm's kbase source for the DDK `g29p1` (its sysfs and log formats are
  inferred from the board's own output, marked so where used).
- Issue #27010's comments beyond the task text, and the plan "#371" named
  in the task: no document of the tree names a plan 371 (`git grep -n -E
  'plan #?371'` at `bcd80684` finds nothing; `git grep '#371'` finds only
  dEQP case numbers in console records), and GitHub issue 371 is an
  unrelated V3D note item. Section 6 therefore takes the iMX95's items
  from `docs/notes/pre-study-imx95.md` section 8 and
  `docs/notes/mali-g310-vs-g610.md`.

## 1. The hardware

### 1.1 The SoC and the module

- **Cores.** `/proc/cpuinfo` lists CPU part `0xd03` (Cortex-A53, variant 0)
  on CPUs 0-5 and `0xd09` (Cortex-A73, variant 1) on CPUs 6-7 (B). The
  device tree has `cpu@0`..`cpu@3`, `cpu@100`, `cpu@101` as
  `arm,cortex-a53` and `cpu@200`, `cpu@201` as `arm,cortex-a73`, with
  three OPP tables `cluster0-opp-table`..`cluster2-opp-table` (B: `/cpus`,
  `/`). The boot CPU is `0x0000000000` with MIDR `0x410fd034`, a
  Cortex-A53 r0p4 (B: `dmesg`, "Booting Linux on physical CPU"). The
  cpufreq maxima are 2112000 and 2208000 kHz (B:
  `/sys/devices/system/cpu/cpu*/cpufreq/scaling_max_freq`). The two A73
  have erratum 858921 and trap `CNTVCT` (B: `dmesg`, "arch_timer: CPU6:
  Trapping CNTVCT access"); an image on CPU 0 is not affected.
- **Compatible strings.** `model = "Forlinx OK3572-C Board"`,
  `compatible = "forlinx,OK3572-C", "rockchip,rk3572"` (B: `/`). Several
  blocks carry RK3576 compatibles (for example the CAN controller at
  `0x2ab00000`, `rockchip,rk3576-canfd`, B: `/soc/can@2ab00000`), but the
  address map is not the RK3576's (inference from the addresses below
  against section 3.1).
- **DRAM.** The memory node, as U-Boot passed it, has three banks:
  `0x40200000` + `0x08200000` (130 MiB), `0x49400000` + `0xb6c00000`
  (2924 MiB) and `0x100000000` + `0x40000000` (1 GiB) (B: `/memory`).
  Linux counts 4175872 KiB and 3919252 KiB available (B: `dmesg`,
  "Memory:"); `free -m` shows 3896 MiB total. The two holes are
  `0x40000000`..`0x401fffff` (2 MiB, below the first bank: the SCMI shared
  memory at `0x4010f000` and the `ramoops` area at `0x40110000` are there,
  B: `/soc/scmi-shmem@4010f000`, `/reserved-memory/ramoops@40110000`) and
  `0x48400000`..`0x493fffff` (16 MiB). That the 16 MiB hole is OP-TEE's
  is an inference: U-Boot's `bootm_low` starts the boot area above it
  (`bootm_low=0x49400000`, B: `fw_printenv`), OP-TEE runs (section 2.1),
  and Rockchip's RK3572 trust configuration places BL32 at `0x48400000`
  (RK: rkbin `RKTRUST/RK3572TRUST.ini`).
- **The module.** Forlinx lists the FET3572-C with 2, 4 or 8 GB of LPDDR5
  and a 64 GB eMMC, the GPU as "ARM Mali-G310V2 Mc1" and an NPU of 4 TOPS
  INT8 (FL-PP, "FET3572-C System On Module Basic Parameters"); the A73 up
  to 2200 MHz and the A53 up to 2100 MHz for the commercial grade (FL-HW,
  "2.4.1 System Frequency"). This board has the 4 GB option (above). Linux
  reports `scmi_clk_ddr` at 2736 MHz (B: `clk_summary`), the LPDDR5 rate of
  rkbin's DDR blob name `lp4_2112MHz_lp5_2736MHz` (RK): LPDDR5 is
  consistent (inference).
- **Storage.** One eMMC on `mmc@2a010000` (Linux `mmc0`), HS400 enhanced
  strobe, name `C9A611`, 58.3 GiB, boot areas `mmcblk0boot0` and
  `mmcblk0boot1` of 4 MiB each and an RPMB of 16 MiB (B: `dmesg`,
  `/sys/block/mmcblk0/device/name`). Both boot areas are all zero bytes,
  and `EXT_CSD[179]` (`PARTITION_CONFIG`) is `0x00` (B: a `dd` read of each
  boot area; `/sys/kernel/debug/mmc0/mmc0:0001/ext_csd`): the ROM boots
  from the user area. Two more SD/MMC hosts are at `0x2a000000` and
  `0x2a090000` (B: `/proc/iomem`). The carrier's TF card socket P20 is
  on SDMMC0, "can support system boot and burn", and shares its pins with
  JTAG: with no card inserted the pins default to JTAG (FL-HW, "3.5.4",
  "3.5.8 TF Card"). Which Linux host is SDMMC0, and which U-Boot `mmc`
  number, is not read (U5).
- **Boot order.** A resistor divider on `SARADC_VIN0_BOOT` selects it; the
  module fits Config10: eMMC, then SDMMC0, then USB ("the SoM boots from
  eMMC by default"). A touch button pulls that pin to ground for MaskROM,
  and `SARADC_VIN1` to ground is the recovery key (FL-HW, "3.5.3 Boot
  Configuration"). With a valid loader on the eMMC the ROM never looks at
  an SD card (inference from the order).
- **PMIC.** An RK806 (`rockchip,rk806`) at address `0x23` on I2C0
  (`/soc/i2c@26520000`), the same PMIC as the T6's but on I2C, not on SPI
  (B: `/soc/i2c@26520000/pmic@23`; repo:
  `driver/rust/src/board/nanopc_t6_gpu.rs:63`, which drives the T6's over
  `rockchip_spi`).
- **Other blocks an image touches** (B, the live device tree):

| Block | Node | What |
| --- | --- | --- |
| Interrupt controller | `/soc/interrupt-controller@2a601000` | `arm,gic-400`: GICD `0x2a601000`, GICC `0x2a602000`, GICH `0x2a604000`, GICV `0x2a606000`; Linux uses split EOI/deactivate (B: `dmesg`, "GIC: Using split EOI/Deactivate mode") |
| Timer | `/timer` | `arm,armv8-timer`, PPIs 13, 14, 11, 10; 24.00 MHz (B: `dmesg`, "arch_timer: cp15 timer(s) running at 24.00MHz") |
| PSCI | `/psci` | `arm,psci-1.0`, SMC; the firmware reports PSCI 1.1 and SMCCC 1.5 (B: `dmesg`) |
| Console UART | `/soc/serial@2c130000` (alias `serial0`) | `rockchip,rk3572-uart`, `snps,dw-apb-uart`, `reg-shift = <2>`, `reg-io-width = <4>`, SPI 124; `status = "disabled"` in Linux because the FIQ debugger owns it (`/fiq-debugger`, `rockchip,serial-id = <0>`, `rockchip,baudrate = <1500000>`; the kernel console is `ttyFIQ0`, the early console `uart8250,mmio32,0x2c130000`, B: `/proc/cmdline`). `sclk_uart0` 24 MHz, `pclk_uart0` 100 MHz (B: debugfs `clk/clk_summary`) |
| Watchdog | `/soc/watchdog@2c0c0000` | `snps,dw-wdt`, SPI 25, `tclk_wdt0` 24 MHz, `pclk_wdt0` 100 MHz (B: `clk_summary`): the DesignWare watchdog, the IP of the T6's WDT0 (repo: `driver/boards/friendlyarm/nanopc_t6/nanopc_t6.dts:63-69`). Linux has `/dev/watchdog0` and the kernel thread `watchdogd`, with `CONFIG_DW_WATCHDOG=y` and `CONFIG_WATCHDOG_HANDLE_BOOT_ENABLED=y` (B: `/dev`, `ps`, `/proc/config.gz`); whether U-Boot or Linux leaves it running at a reboot is not read |
| CRU | `/soc/clock-controller@26090000` | `rockchip,rk3572-cru`, `0x26090000` + `0x60000` |
| PMU power controller | `/soc/power-management@26550000/power-controller` | `rockchip,rk3572-power-controller`; domain 1 is the GPU (section 1.2) |
| SCMI | `/firmware/scmi` | `arm,scmi-smc`, `arm,smc-id = <0x82000010>`, shared memory `0x4010f000` + `0x100`, one protocol declared: `0x14` (clock). Linux: "SCMI Protocol v2.0 'rockchip:' Firmware version 0x0", TX channel in polling mode (B: `dmesg`) |
| OP-TEE | `/firmware/optee` | `linaro,optee-tz`, SMC; Linux: "optee: revision 4.8 (41819bba8f5c9b35)" (B: `dmesg`) |
| Persistent store | `/reserved-memory/ramoops@40110000` | 896 KiB: two `dmesg` records, a 512 KiB console record and `pmsg` (B: `dmesg`, "ramoops:") |

The SCMI arrangement (SMC function `0x82000010`, a shared page in the
first megabytes of DRAM, the clock protocol only) is the RK3588's in form:
the T6's device-tree comment places its SCMI shared memory at `0x0010f000`
(repo: `driver/boards/friendlyarm/nanopc_t6/nanopc_t6.dts:26-27`), the
same offset from its DRAM base. That Rockchip's TF-A for this SoC is the
same code is an inference.

### 1.2 The GPU node

From the live device tree (B: `/soc/gpu@2d000000` and the nodes its
phandles name):

| Property | Value |
| --- | --- |
| `compatible` | `"arm,mali-valhall"` only. Panthor matches `arm,mali-valhall-csf` (section 4.3); this node is written for the vendor kbase |
| `reg` | `0x2d000000` + `0x200000` (2 MiB; the i.MX 95's node has `0x480000`, `docs/notes/pre-study-imx95.md:186`) |
| `interrupts` | SPI 334 "GPU", SPI 332 "MMU", SPI 333 "JOB", level high (Linux: GICv2 366, 364, 365 in `/proc/interrupts`) |
| `clocks` | `clk_mali` = SCMI clock `0x1ce` (Linux's `scmi_clk_gpu`); `clk_gpu_coregroup` = CRU `0x1cf`; `clk_gpu_stacks` = CRU `0x1d0`; `clk_gpu` = CRU `0x1ce` (the CRU's and SCMI's ids are both `0x1ce`; the names are from `clk_summary`) |
| `power-domains` | the PMU power controller, domain 1 (Linux's genpd `gpu`, `/sys/kernel/debug/pm_genpd/pm_genpd_summary`). The domain's node lists `pm_qos` (one QoS block) and `pm_shaping`, the RK3588's QoS restore in form (repo: `driver/rust/src/soc/rk3588.rs:529-540`) |
| `mali-supply` | RK806 `DCDC_REG5`, `regulator-name = "vdd_gpu_s0"`, `regulator-always-on`, `regulator-boot-on`, init 750000 µV, range 550000..900000 µV, ramp 12500 µV/µs, off in suspend; it read 712500 µV, enabled (B: `/sys/class/regulator/regulator.20/`) |
| `resets` | none |
| `dma-coherent`, `iommus` | none (non-coherent, no IOMMU: the T6's case, `COHERENCY_NONE`, repo: `driver/rust/src/gpu/mali/mod.rs:108-110`) |
| `operating-points-v2` | `/soc/gpu-opp-table`: 300, 400, 500, 600, 700, 800, 900, 1000 and 1050 MHz; 712500 µV up to 900 MHz, 825000 µV at 1000 MHz, 850000 µV at 1050 MHz, with per-leakage variants `opp-microvolt-L0`..`L7`; `rockchip,pvtm-pvtpll`, `rockchip,opp-clocks` = CRU `0x1ce` and `0x1d1` |

Runtime state (B): devfreq `2d000000.gpu`, governor `simple_ondemand`,
300 MHz at the first read; genpd `gpu` "on" at 300 MHz at one read and
"off-0" a few minutes later, with `scmi_clk_gpu` at 200 MHz: kbase powers
the GPU down when idle. At the first read, `clk_summary` showed
`scmi_clk_gpu` at 300 MHz while the CRU's `clk_gpu_src`, `clk_gpu`,
`clk_gpu_coregroup` and `clk_gpu_stacks` showed 250 MHz. On the RK3588
the SCMI clock puts the GPU on its PVTPLL (a ring oscillator) behind the
CRU's back (repo: `driver/rust/src/soc/rk3588.rs:125-140`, TF-A's
`rk3588_clk.c`); that the RK3572 does the same is an inference from the
OPP table's `rockchip,pvtm-pvtpll` and the two rates.

The kernel's `power_policy` is `coarse_demand` (choices `coarse_demand`,
`always_on`), `core_mask` reads `0x1` for every mask, and the quirk words
`quirks_gpu`, `quirks_mmu`, `quirks_sc`, `quirks_tiler` read 0 (B:
`/sys/class/misc/mali0/device/`, debugfs `mali0/`).

### 1.3 The partition layout as it is now

GPT on the eMMC's user area (B: `/sys/block/mmcblk0/mmcblk0p*/start`,
`size`, in 512-byte sectors; labels from `/dev/disk/by-partlabel`):

| Partition | Label | Start | Size | Content |
| --- | --- | --- | --- | --- |
| (none) | | 64 | up to 16384 | the idbloader: header magic `RKNS` (Rockchip's boot image header), the DDR init and U-Boot SPL (section 2.1) |
| (none) | | `0x3f8000` bytes | `0x8000` bytes | U-Boot's environment (`/etc/fw_env.config`: `/dev/mmcblk0 0x3f8000 0x8000`) |
| p1 | `uboot` | 16384 | 16384 (8 MiB) | the FIT "with ATF/OP-TEE/U-Boot/MCU" (strings) |
| p2 | `misc` | 32768 | 8192 (4 MiB) | Android-style boot control |
| p3 | `boot` | 40960 | 131072 (64 MiB) | a FIT: `fdt`, `kernel` (uncompressed, `0x2c62200` bytes), `resource` (logos), configuration `conf` signed `sha256,rsa2048`, `key-name-hint = "dev"` (B: the FIT header, decompiled) |
| p4 | `recovery` | 172032 | 262144 (128 MiB) | |
| p5 | `backup` | 434176 | 65536 (32 MiB) | |
| p6 | `rootfs` | 499712 | 29360128 (14 GiB) | ext4, `/` (13 GB free, the resource's description) |
| p7 | `oem` | 29859840 | 262144 (128 MiB) | ext4, `/oem` |
| p8 | `userdata` | 30121984 | 92102623 (about 44 GiB) | ext4, `/userdata` |

The kernel's command line has `androidboot.verifiedbootstate=orange`
(an unlocked verified boot) and
`androidboot.fwver=ddr-v1.02-b283e6d845-dirty,bl31-v1.06,bl32-v1.03,uboot-…-06/03/2026`
(B: `/proc/cmdline`).

## 2. The boot chain and the routes to our image

### 2.1 The chain as shipped

```
Boot ROM
  └─ eMMC user area, sector 64: idbloader ("RKNS")
       DDR init v1.02 (b283e6d845-dirty)
       U-Boot SPL "v5" (Jun 03 2026)
  └─ partition uboot: FIT "with ATF/OP-TEE/U-Boot/MCU"
       TF-A BL31 v1.06
       OP-TEE BL32 v1.03 (Linux: revision 4.8)
       U-Boot "v5" (Jun 03 2026), console 1500000 8N1
  └─ U-Boot: bootcmd = boot_android ${devtype} ${devnum}; boot_fit; bootflow scan -bl
       devtype=mmc devnum=0, bootdelay=0
  └─ partition boot: FIT (fdt + kernel 6.12.58 + resource), root=PARTUUID of rootfs
```

Sources (B): the idbloader's first sector (`dd` at sector 64: magic
`RKNS`), its strings ("U-Boot SPL v5 (Jun 03 2026 - 17:21:06 +0800)",
`ddr-v1.02-b283e6d845-dirty`, "SPL: A/B-slot"); the `uboot` partition's
strings ("FIT Image with ATF/OP-TEE/U-Boot/MCU", `bl31-v1.06`, "U-Boot v5
(Jun 03 2026 - 17:21:06 +0800)", "OP-TEE version: %s"); `/chosen`
(`u-boot,version = "v5"`, `u-boot,bootconf = "conf"`); `fw_printenv`
(`bootcmd`, `bootdelay=0`, `baudrate=1500000`, `boot_targets=mmc1 mmc0
nvme scsi usb pxe dhcp spi`, `fdtfile=rockchip/OK3572-C-Linux.dtb`,
`kernel_addr_r=0x40400000`, `fdt_addr_r=0x48300000`,
`ramdisk_addr_r=0x4a200000`, `bootm_low=0x49400000`,
`bootm_mapsize=0xb6c00000`, `stdout=vidconsole`, `stderr=vidconsole`, no
`stdin`); `/proc/cmdline` (the `fwver` list). Forlinx's eMMC table puts the
loader (`MiniLoaderAll.bin`) at block 0, `uboot` at `0x4000`, `boot` at
`0xa000` and `rootfs` at `0x7a000` (FL-UM, "1.2 EMMC Storage Partition
Table"), the starts read in section 1.3. U-Boot's base is 2025.04 (FL-CM,
"4.1.1 Environment Description"; section 3.1).

How it boots Linux: `boot_android` on `mmc 0` (the `misc` and `boot`
partitions), then `boot_fit`; `bootflow scan -bl` only if both fail (B:
`bootcmd`). The console is UART0 (`UART0_M0`) through a CP2102 USB-UART
bridge on the carrier's Type-C socket P16, at 1500000 8N1 (FL-HW, "3.5.5
JTAG and UART Debug Circuits"; FL-UM, "2.3.1 Serial Connection
Settings"). Forlinx documents the stop: at "Hit key to stop
autoboot('SPACE')" the space key opens a menu, "0 Exit to console", "1
Reboot", "2 Display type", "3 csi type" (FL-UM, "2.5.1 Dynamic Control via
U-Boot Menu"). The `stdout=vidconsole` in the stored environment says
U-Boot writes its output to the display, not to the UART, after the
environment is loaded; whether the prompt is then usable over the console
is not known (U1).

### 2.2 What U-Boot has

From the strings of the `uboot` partition (B: `dd` of the partition through
`strings`). A string is evidence that the code is linked in, not that the
command is enabled; each is to be confirmed with `help` at the prompt (B1).

| Need | Evidence |
| --- | --- |
| Stop the autoboot | "Hit key to stop autoboot('SPACE'): %2d"; Rockchip's "Hotkey: ctrl+%c" (in SPL and U-Boot proper); `bootdelay=0` |
| `go` | the usage "start application at address" (4 hits) |
| `booti`, `bootm` | the names |
| Load from a file system | `load`, `ext4load`, `fatload` and their usages |
| Load over the console | `loadb`, `loady`, `loadx`, "Ready for binary (ymodem) download to 0x%08lX at %d bps..." |
| Load over the network | "load file via network using TFTP protocol", "boot image via network using DHCP/TFTP protocol", `pxe` |
| USB | "USB sub-system", "Use the UMS", `rockusb`, "Enter bootrom download..." |
| Check a load | `md5sum`, `crc32` |
| Caches | no `dcache` or `icache` command name or usage found (the T6's build lacks them too, repo: `driver/tools/uboot-t6/README.md:21-22`) |

### 2.3 What the tree does on its other two Mali boards

- **NanoPC-T6 (RK3588).** The development route is kexec out of Armbian:
  `driver/tools/kexec-zephyr/nanopc-t6.sh` copies the loader and the
  image to `/tmp` on the board, loads the image at its link address with
  `kexec_load` and jumps; nothing under `/boot` changes; the image ends in
  PSCI `SYSTEM_RESET` or the WDT0 watchdog, back to Armbian (repo:
  `docs/standalone-boot.md:600-647`; the board's kernel has
  `CONFIG_KEXEC=y`, `driver/tools/kexec-zephyr/README.md:13`). The task's
  `tools/nanopc-t6.sh` is this script; no `tools/nanopc-t6.sh` exists at
  `bcd80684`. The second route types `go` at U-Boot's prompt on an image
  staged under `/boot` on the eMMC (repo: `driver/tools/uboot-t6/README.md`,
  "Session runbook"; `docs/notes/nanopc-t6-uboot-handover.md` section 5).
  `tools/board.sh nanopc-t6` has `BOOTS="kexec-dev"` only (repo:
  `tools/board.sh:756-781`).
- **Verdin iMX95.** Linux stages the image under `/var/yakogl` on the
  eMMC's root file system; at U-Boot's prompt the runner types
  `ext4load`, `md5sum` and `go`; nothing is stored in the environment
  (repo: `tools/imx95_uboot_console.py:1-30`; `tools/board.sh:694-724`,
  `BOOTS="uboot-tftp uboot-mmc"`).

Both stage files on the eMMC's file systems, which this session's rules
forbid and which needs the owner's say on this board.

### 2.4 Which routes exist here

| Route | What starts the image | Here | What it needs from the owner |
| --- | --- | --- | --- |
| kexec from Linux (the T6's) | `kexec_load` from the running Linux | **absent**: `# CONFIG_KEXEC is not set`, `# CONFIG_KEXEC_FILE is not set`, no `kexec` program in `PATH` (B: `/proc/config.gz`, `command -v kexec`) | a kernel built with kexec, which means writing the `boot` partition: a boot configuration change, not now |
| U-Boot prompt, image over the console | `loady <addr>` (YMODEM) at 1500000 baud, `md5sum`, `go` | present in the strings (section 2.2) | a reboot from Linux; the console lease (`ok3572-c-console`, 1500000 8N1) with typing at the prompt; a YMODEM sender in the runner (new); time: at most about 150 KB/s of payload at 1500000 baud, so tens of seconds for a gl_test-size image (4.4 MiB on the iMX95, `docs/notes/pre-study-imx95.md:737-738`) and a minute or more for a dEQP row image (12.1 MiB, `:739-740`) (inference from the line rate) |
| U-Boot prompt, image over TFTP | `dhcp`/`tftp` then `go` | the TFTP code is linked (section 2.2) | a TFTP server on the board's own Ethernet segment: U-Boot has no tailnet, and the board's only farm path is the tailnet in user-space networking from Linux (the resource's description) |
| U-Boot prompt, image from removable media | `fatload`/`ext4load` from a TF card or a USB stick, then `go` | `boot_targets` names `mmc1` and `usb` (B); the ROM boots the eMMC first, so a card is a medium to load from, not a boot device, while the eMMC's loader is valid (section 1.1) | the medium fitted by a person (a card also turns the shared pins from JTAG to SD, FL-HW "3.5.4"); writing it is a host job, not an eMMC write |
| U-Boot prompt, image staged on the eMMC's file system | Linux copies the image to `/userdata` (ext4, p8); `ext4load mmc 0:8`, `md5sum`, `go` (the iMX95's route) | the commands are present; `mmc 0` is the eMMC by `devnum=0` with `storagemedia=emmc` (inference) | the say for a file write on `/userdata` (a file system write, not a flash and not a boot configuration change). It is the fastest of the prompt routes |
| MaskROM over the OTG port | the ROM's USB download runs a loader from RAM: rkbin's `RK3572MINIALL.ini` sends entry 471 (the DDR init) and 472 (the USB plug-in) (RK); Forlinx flashes with RKDevTool over the OTG Type-C (FL-UM, "5.1 OTG System Flashing") | the OTG Type-C is the flashing port and is not wired to the farm (the resource's description). MaskROM is the button beside the RTC battery held while reset is pressed (FL-UM, "MASKROM Mode Introduction"). Whether a loader with our image in place of the USB plug-in runs is not read (U6) | the OTG cable to a farm host, a person at the MaskROM and reset buttons (the board has no power control), and the say. Recovery only, as on the iMX95 (`docs/notes/pre-study-imx95.md:405`) |
| Direct boot (TF-A starts our image as BL33) | our image in place of U-Boot in the `uboot` FIT | not tried | writing the eMMC: the product form, later, with the owner |

Every prompt route needs a reboot (`reboot` from Linux needs no power
control) and comes back to Linux through `bootcmd` when the image ends in
PSCI `SYSTEM_RESET`, as on the T6 and the iMX95. A hang needs the DW
watchdog armed by the image (section 3.3) or a person at the power switch
`S1`: the board has no remote power control. A wrong key at the prompt
costs nothing as long as nothing is saved (`saveenv` is never typed).

## 3. Zephyr

### 3.1 Upstream

At the pin (Z: `soc/rockchip/soc.yml:2-14`), Rockchip has the series
`rk3399` (SoC `rk3399`), `rk35` (`rk3588s`, `rk3568`, `rk3588`) and
`rv1106`, and the device trees `dts/arm64/rockchip/rk3399.dtsi`,
`rk3568.dtsi`, `rk3588.dtsi`, `rk3588s.dtsi`. No `rk3572` and no `rk3576`.
Boards using them: `firefly/roc_rk3568_pc`, `firefly/roc_rk3588_pc`,
`khadas/edge2`, `khadas/edgev`, `radxa/rock_3b`,
`xunlong/orangepi_5_ultra_rk3588` (Z: their `Kconfig.*`). The RK3399
SoC selects `CPU_CORTEX_A53` and the arch timer (Z:
`soc/rockchip/rk3399/Kconfig:7-10`); every Rockchip device tree there uses
`arm,gic-v3` (Z: `rk3568.dtsi:53-60`, `rk3399.dtsi:56-58`) and the ns16550
UART with `reg-shift = <2>` (Z: `rk3588.dtsi:77-81`). Zephyr's GICv2
driver is `GIC_V2`, "e.g. GIC-400" (Z:
`drivers/interrupt_controller/Kconfig.gic:18-23`), used on arm64 by the
BCM2711 (Z: `dts/arm64/broadcom/bcm2711.dtsi:64-65`), the Pi 4 the tree
already runs.

Upstream `main` (ZM) has the same three series (`soc/rockchip/soc.yml`)
and more boards on them (`radxa/rock_5b`, `radxa/rock_5b_plus` on the
RK3588, `luckfox/pico_ultra` on the 32-bit RV1106), and still no path
naming `rk3572`, `rk3576` or `rk357x`. Its Rockchip device trees all use
GICv3 (ZM: `dts/arm64/rockchip/rk3399.dtsi:79`, `rk3568.dtsi:69`,
`rk3588.dtsi:275`, `rk3588s.dtsi:85`). It has a CRU clock and reset
driver for the RK3588 only (ZM:
`drivers/clock_control/clock_control_rk3588_cru.c`,
`drivers/reset/reset_rk3588_cru.c`, `Kconfig.rockchip:4-7`); the pin has
none. Zephyr's GICv2 driver matches `arm,gic-v2` (ZM:
`drivers/interrupt_controller/intc_gic.c:26`), not the `arm,gic-400` the
Linux tree writes, so our device tree names the controller `arm,gic-v2`
as the BCM2711's does.

SCMI over SMC, the transport this SoC's clock firmware uses (section 1.1),
is in Zephyr at the pin: `ARM_SCMI_SMC_TRANSPORT` (Z:
`drivers/firmware/scmi/Kconfig:23`), `drivers/firmware/scmi/smc.c`, which
issues `arm_smccc_smc` with the node's `arm,smc-id` (Z: `smc.c:43, 117`;
binding `dts/bindings/firmware/arm,scmi-smc.yaml`), beside the clock
protocol client (Z: `drivers/firmware/scmi/clk.c`). The tree's own SCMI
user is the Verdin iMX95's layer over the mailbox transport (repo:
`driver/zephyr/lib/board/verdin_imx95/verdin_imx95_scmi.c:1-13`).

The other upstreams and Rockchip's own trees:

| Tree | RK3572 | Closest relative |
| --- | --- | --- |
| Mainline Linux (L) | nothing: no file name and no content under `arch/arm64/boot/dts/rockchip/`, `Documentation/devicetree/bindings/`, `drivers/gpu/drm/panthor`, `drivers/clk/rockchip`, `drivers/soc/rockchip`, `drivers/pmdomain/rockchip` | RK3576: `rk3576.dtsi` and 15 boards, `clk-rk3576.c`, `rst-rk3576.c`. Its GPU is `gpu@27800000`, `"rockchip,rk3576-mali", "arm,mali-bifrost"` (L: `rk3576.dtsi:1279-1295`), a Bifrost GPU for panfrost, not a Valhall CSF one; its GIC-400 is at `0x2a701000` (L: `rk3576.dtsi:2431-2432`), not `0x2a601000`. So the RK3572 is not an RK3576 with another GPU: the address map differs (inference from these two nodes) |
| Mainline U-Boot (U) | nothing | RK3576 since v2025.07 (`arch/arm/mach-rockchip/rk3576/`; absent at v2025.04) |
| TF-A upstream (TF) | nothing (`plat/rockchip/` holds px30, rk3288, rk3328, rk3368, rk3399, rk3568, rk3576, rk3588, rv1126b) | `plat/rockchip/rk3576/`, with its SCMI clock driver `scmi/rk3576_clk.c` |
| Rockchip's kernel (RK) | `develop-6.12`: `rk3572.dtsi` (5594 lines), `rk3572s.dtsi`, the EVB and other board files, `rk3572-rk806.dtsi`, `clk-rk3572.c`, `rst-rk3572.c`, the `rockchip,rk3572-cru.yaml` binding. Its GPU node (`rk3572.dtsi:5447-5467`) is the live one: `arm,mali-valhall`, `0x200000`, SPI 334/332/333, `power-domains = <&power RK3572_PD_GPU>`; its SCMI node (`:1179-1182`, `arm,smc-id = <0x82000010>`), shared memory (`:5587-5589`), GIC-400 (`:4437-4447`) and uart0 (`:5166-5178`) are the board's too. `develop-6.1` has no RK3572 | RK3576 in both |
| Rockchip's U-Boot (RK) | branch `v5` (2025.04): `arch/arm/mach-rockchip/rk3572/`, `arch/arm/dts/rk3572-u-boot.dtsi`, `board/rockchip/evb_rk3572/`, `drivers/clk/rockchip/clk_rk3572.c`, `drivers/pinctrl/rockchip/pinctrl-rk3572.c`, `configs/rk3572_defconfig` (`CONFIG_DEBUG_UART_BASE=0x2c130000` :26, `CONFIG_BOOTDELAY=0` :46, `CONFIG_BAUDRATE=1500000` :151) and `rk3572-usbplug_defconfig`. `next-dev` has none | RK3576 on `next-dev` |
| Rockchip's binaries (RK, rkbin) | `RKBOOT/RK3572MINIALL.ini` (and `_FSPI1`, `_RT`, `_ULTRA`), `RKTRUST/RK3572TRUST.ini` (BL32 at `0x48400000`), `bin/rk35/rk3572_*`: BL31 v1.10, BL32 v1.06, SPL v1.03, the USB plug-in v1.00, DDR `lp4_2112MHz_lp5_2736MHz` v1.07; release notes `doc/release/RK3572_EN.md` | — |

So the RK3572's facts are public in Rockchip's vendor trees (GPL kernel
and U-Boot sources: facts with file and line only, as the tree already
does for the RK3588, `driver/rust/src/soc/rk3588.rs:10-11`), and nowhere
upstream. Forlinx's compilation manual names its versions
"u-boot-2025.04" and "linux-6.12.58" (FL-CM, "4.1.1 Environment
Description"); that the board's U-Boot "v5" is Rockchip's `v5` branch is
an inference from the version and the name. The board's firmware is older
than rkbin's tip (B: BL31 v1.06, BL32 v1.03, DDR v1.02, against rkbin's
v1.10, v1.06, v1.07).

### 3.2 The tree's NanoPC-T6 board

- `driver/boards/friendlyarm/nanopc_t6/`: `board.yml` (SoC `rk3588`,
  :12-13), `Kconfig.nanopc_t6` (`select SOC_RK3588`), `nanopc_t6.dts`
  over Zephyr's `rk3588.dtsi` (:44) adding a 256 MiB `zephyr,sram` at
  `0x10000000` (:57-61), WDT0 (:63-69) and uart2 at 24 MHz and 1500000
  baud (:72-76); `nanopc_t6_defconfig` (`UART_NS16550_ACCESS_WORD_ONLY`
  :10, `AARCH64_IMAGE_HEADER` for kexec :14, `KERNEL_VM_SIZE` :25,
  `ARMV8_A_NS` :28) (repo).
- `driver/zephyr/lib/board/nanopc_t6/`: the board layer (`nanopc_t6.c`,
  the watchdog arm and the PSCI end; `nanopc_t6_mali.c`, the Mali OSAL's
  board half; `board_nanopc_t6.c`; the display record) (repo: directory
  listing).
- `driver/rust/src/soc/rk3588.rs` (CRU gates, the GPU clock, the PMU
  domains and QoS), `rk3588_display*.rs`, and `driver/rust/src/board/
  nanopc_t6_*.rs` (the GPU's power-on, MMU, firmware, submit) (repo).
- The Verdin iMX95 board is the newer pattern for a second Mali board: the
  board half `osal_zephyr_mali_board_up` in
  `driver/zephyr/lib/board/verdin_imx95/verdin_imx95_mali.c:1-60` with
  its own SoC power code, and the shared kernel side after the power-on.
- Out-of-tree SoCs already exist: `driver/soc/brcm/`, `driver/soc/st/`,
  `driver/soc/ti/`, through `soc_root: .` (repo:
  `driver/zephyr/module.yml:12-15`).

### 3.3 What a board for the OK3572-C needs

| Part | What | Source |
| --- | --- | --- |
| SoC | an out-of-tree `rk3572` (series `rk35` or its own) under `driver/soc/rockchip/`: `soc.yml`, `Kconfig.soc` selecting `ARM64`, `CPU_CORTEX_A53`, the arch timer; a `rk3572.dtsi` with CPU 0 (only the boot CPU is used, as on the T6), the GIC-400, the timer PPIs, PSCI over SMC, uart0 | section 1.1 |
| Interrupts | `arm,gic-v2` at `0x2a601000` (GICD) and `0x2a602000` (GICC); Zephyr's `GIC_V2` | B; Z: `Kconfig.gic:18-23` |
| Console | `ns16550` at `0x2c130000`, `reg-shift = <2>`, word access (`UART_NS16550_ACCESS_WORD_ONLY`), clock 24 MHz, 1500000 baud; the image takes the UART from the FIQ debugger's settings that U-Boot and Linux use | B: section 1.1 |
| Memory | a `zephyr,sram` window inside the second bank, clear of U-Boot's load addresses and of every reserved range: for example 256 MiB at `0x60000000` (Linux lists no reserved range between `0x49400000` and `0xf9f00000`, B: `/proc/iomem`). U-Boot's own relocation address (`bdinfo`) must be outside it (B1). Inference until then | B |
| Watchdog | the DW watchdog at `0x2c0c0000` (24 MHz), armed by the image at boot as the T6's WDT0 (repo: `nanopc_t6.dts:35-40`, `driver/zephyr/lib/board/nanopc_t6/`) | B |
| End | PSCI `SYSTEM_RESET` (SMC) | B: `/psci` |
| GPU power | PMU domain 1 on, with its QoS restore; the domain's register layout in the PMU at `0x26550000` | not read (U3) |
| GPU clocks | SCMI clock `0x1ce` over SMC `0x82000010` with the shared page at `0x4010f000`: the clock protocol's rate and enable requests, either through Zephyr's SMC transport (section 3.1) or built by our own code as the iMX95's layer builds its requests over the mailbox; and the CRU gates `0x1ce`, `0x1cf`, `0x1d0`, whose register offsets are in Rockchip's RK3572 clock driver | B; U3 |
| GPU supply | `vdd_gpu_s0` is `regulator-always-on` and read 712500 µV, the voltage of every OPP up to 900 MHz: no PMIC step if the image keeps the GPU at or below 900 MHz (inference) | B |
| Image header | `AARCH64_IMAGE_HEADER` is not needed for `go`; `booti` would need it | Z; section 2.2 |

## 4. The GPU against the tree's two Mali boards

### 4.1 The `GPU_ID` forms

The `GPU_ID` register (offset 0, panthor's layout, repo:
`driver/rust/src/gpu/mali/mod.rs:117-140`): bits 31:28 arch major, 27:24
arch minor, 23:20 arch revision, 19:16 product major, 15:12 version major,
11:4 version minor, 3:0 status.

| Board | Value | Form | Arch | Product | Version |
| --- | --- | --- | --- | --- | --- |
| NanoPC-T6 (RK3588, G610) | `0xa8670005` | the register | 10.8 rev 6 | 7 | r0p0, status 5 (repo: `mod.rs:26-30, 112-115`) |
| Verdin iMX95 (G310) | `0xac740001` | the register, read by our `imx95_ident` | 10.12 rev 7 | 4 | r0p0, status 1 (`docs/notes/pre-study-imx95.md:649-654`) |
| OK3572-C (G310) | `0x0A0C0B04` | **not the register**: the vendor kbase's packed product number, one byte per field | 10.12 rev 11 | 4 | r1p0 (from `dmesg`) |

Why `0x0A0C0B04` is not the register: read with the register's layout it
would be arch 0, which no Mali has. Read one byte per field it is arch
major `0x0a`, arch minor `0x0c`, arch revision `0x0b`, product major
`0x04`, which is what the same kernel prints in two other forms: "GPU
identified as 0x4 arch 10.12.11 r1p0 status 0" and "Register LUT 000a0a00
initialized for GPU arch 0x000a0c0b" (B: `dmesg`;
`/sys/class/misc/mali0/device/gpuinfo` = "Mali-G310 1 cores r1p0
0x0A0C0B04"). The kbase source that packs it was not read; the layout is
an inference from these three agreeing prints.

The register, predicted from the same fields: arch 10, minor 12, revision
11, product 4, version major 1, minor 0 gives `0xACB41000` with the status
nibble added. The status is not known: on the iMX95 kbase printed "status
0" while the register's nibble read 1 (`docs/notes/pre-study-imx95.md:629-630`
against `:649`). So the prediction is `0xACB4100x` (U7).

### 4.2 What our code accepts

- The kernel side: `identify` keys on arch major and product major only,
  `(10, 4)` is `Model::G310` (repo: `driver/rust/src/gpu/mali/mod.rs:213-224`);
  the firmware directory is `(arch major, arch minor)` = `(10, 12)`
  (`:226-232`); `ident` reads `GPU_ID`, `L2_FEATURES`, `CORE_FEATURES`,
  `TILER_FEATURES`, `MEM_FEATURES`, `MMU_FEATURES`, `AS_PRESENT`,
  `CSF_ID`, the present masks, `COHERENCY_FEATURES`, `GPU_STATUS` and
  `MCU_STATUS` (`:282-299`). The predicted register is taken as a G310
  whatever its revision, version and status.
- The back end: `model` finds the row by `PAN_PROD_ID(10, 12, 4)` and
  `CORE_FEATURES & 0xff`; every G310 variant 0-4 (Mesa's G310v1-v5) has a
  row (repo: `src/mali/model.rs:17-27, 104-108, 116-118`). A variant above
  4 has no row and is refused, not drawn with another GPU's numbers
  (`docs/notes/mali-g310-vs-g610.md`, section 5).
- What is board-specific is the power-on before `ident` and the OSAL's
  board half (section 3.3), not the identity.

### 4.3 The CSF firmware

- **What the vendor kbase loads.** The kernel is built with
  `CONFIG_MALI_VALHALL_CSF_SUPPORT=y` and `CONFIG_MALI_CSF_INCLUDE_FW=y`
  (B: `/proc/config.gz`); it prints "use 'driver built-in firmware'
  directly", "Loading Mali firmware 0x1050000" and "Mali firmware git_sha:
  365922c1f829b985a2a45f88117e9e0467f42cd1" (B: `dmesg`). No
  `mali_csffw.bin` is on the root file system (B: `find / -xdev`). The
  image is in the kernel: the `kernel` image of the `boot` partition's
  FIT holds one CSF firmware header (magic `0xc3f13a6e`, repo:
  `driver/rust/src/gpu/mali/fw.rs:31-37`) at offset `0x2a71f98`. Its
  interface sections end at byte 282624; those 282624 bytes have sha256
  `5abeba91d882584ad9b4e2bc337f55e90bfb340bb9195917ce474b60cbf3a08c`
  (B: a read-only `dd` of `/dev/mmcblk0p3` to the host; the FIT header
  gives the kernel's offset and size).
- **The tree's pinned file.** `MALI_CSFFW` is linux-firmware's
  `arm/mali/arch10.8/mali_csffw.bin` at `930ef904`, 282624 bytes, sha256
  `a27847ea11f8efb3136340c3ba8aab413ae25145eeb4a7f64ff5edd829a2405b`,
  and the deps note records that `arch10.12` is the same bytes (repo:
  `tools/cts/deps.toml:478-492`; `docs/notes/pre-study-imx95.md:502-513`).
  It booted on the iMX95's G310 (arch 10.12.7 r0p0) and answered with the
  GLB interface version 1.5.0 (`docs/notes/pre-study-imx95.md:655-656`).
- **The two compared** (the pinned file fetched from its URL in
  `deps.toml` and checked against its sha256):

| | Vendor kernel's | Pinned (linux-firmware) |
| --- | --- | --- |
| Size | 282624 | 282624 |
| sha256 | `5abeba91…a08c` | `a27847ea…405b` |
| Header | magic `0xc3f13a6e`, minor 3, major 0, version hash `0x01050000`, header size `0x318` | the same |
| Interface sections | 8, with the same flags and VA ranges | the same |
| Code section (VA `0x00800000`) data | `0x0026c4`..`0x0169e8` | `0x0026c4`..`0x016ac8` (`0xe0` bytes longer) |
| Build identifier ("git_sha:") | `365922c1f829b985a2a45f88117e9e0467f42cd1` | `95a25d71030715381f33105394285e1dcc860a65` |
| Bytes that differ | 58327 of 282624 | |

  So the two are different builds of Arm's firmware with the same binary
  layout and the same header version. Which GLB interface version each
  reports is read only when it runs (B4). The vendor's bytes are not a
  file the tree can fetch from a public place and are not proposed for
  the tree.
- **What panthor names.** Panthor requests `arm/mali/arch<major>.<minor>/
  mali_csffw.bin` from `GPU_ID` (`docs/notes/pre-study-imx95.md:502-505`;
  repo: `driver/rust/src/gpu/mali/mod.rs:226-232`), so `arch10.12` for
  this GPU, the same file as for the iMX95 (L:
  `drivers/gpu/drm/panthor/panthor_fw.c:811-814`; the `MODULE_FIRMWARE`
  lines for arch10.8, 10.10, 10.12, 11.8, 12.8, 13.8 and 14.8 at
  `:1559-1565`). linux-firmware's `arch10.8`, `arch10.10` and `arch10.12`
  files are still one blob, `9c2a9728107d9eee3da8fb85f204866de599f87f`,
  282624 bytes, sha256 `a27847ea…405b`, the pinned file (FW: the three
  files; `WHENCE:11724-11741`, `arch10.12` at `:11729-11730`). The pinned
  `MALI_CSFFW` therefore serves this GPU by panthor's naming, as it does the
  iMX95's; that it boots this revision is U11.
- **Panthor and this node.** Panthor's match table is
  `mediatek,mt8196-mali`, `rockchip,rk3588-mali`, `arm,mali-valhall-csf`
  (L: `drivers/gpu/drm/panthor/panthor_drv.c:1882-1887`), and it names
  `GPU_PROD_ID_MAKE(10, 4)` "Mali-G310" (L: `panthor_hw.c:134-135`). The
  board's node says only `arm,mali-valhall`, and the stock kernel has
  `# CONFIG_DRM_PANTHOR is not set` (B). So the tree's other route, our
  user-space library over panthor on the board's Linux
  (`docs/notes/imx95-linux-panthor.md`), needs a kernel and a device tree
  of our own on this board: a boot configuration change, and no mainline
  RK3572 support to start from (section 3.1).

### 4.4 Configuration registers: known and not known

| Value | iMX95 (measured) | OK3572-C |
| --- | --- | --- |
| `GPU_ID` | `0xac740001` | predicted `0xACB4100x` (section 4.1) |
| `SHADER_PRESENT` | `0x1` | one core: kbase "1 cores", `core_mask` available `0x1` (B). The register's value is likely `0x1` (inference) |
| `CORE_FEATURES` (Mesa's variant) | `0x1` (G310v2) | **not read** (U8): it picks the tile buffer, 16 KiB (v1-v3) or 32 KiB (v4-v5). Forlinx names the GPU "ARM Mali-G310V2 Mc1" (FL-PP), and Mesa's table names variant 1 "G310v2" (`docs/notes/mali-g310-vs-g610.md:71`, M: `src/panfrost/model/pan_model.c:93`). If the two names mean the same thing (inference), the variant is 1, the iMX95's, with one core ("Mc1") |
| `L2_FEATURES`, `TILER_FEATURES`, `MMU_FEATURES`, `MEM_FEATURES`, `AS_PRESENT`, `COHERENCY_FEATURES`, `THREAD_FEATURES`, `TEXTURE_FEATURES_0` | `0x07110306`, `0x809`, `0x2830`, `AS_PRESENT 0xff`, `0x0`, … (`docs/notes/pre-study-imx95.md:649-654`) | not known (U8); the node has no `dma-coherent`, so `COHERENCY_NONE` is what panthor would write either way |
| Clock | 500/800/1000 MHz, ran at 500 | 300..1050 MHz, idles at 200-300 (section 1.2) |

### 4.5 What carries over from `docs/notes/mali-g310-vs-g610.md`

- **Unchanged.** The shader side: every reference's shader words, FAU and
  descriptors are the same on the G310 and the G610 (that note's
  section 5, "`src/shaderc/online/mali/`": "No G310 path is needed"). The
  compiler keys on arch major 10, which this GPU has. The kernel side's
  sequences, the firmware interface (if B4 confirms the GLB version) and
  the per-register reads (`SHADER_PRESENT` into the core masks,
  `TILER_FEATURES` into the hierarchy) are the same code.
- **To be measured again.** The variant (`CORE_FEATURES & 0xff`): if it is
  0-2 the frame rules of the iMX95 (the smaller tile budget for frames of
  12 bytes a pixel or more) apply, and if it is 3-4 the G610's do (that
  note, "Frame probes", `:347-358`). Forlinx's "G310V2" points to 1
  (section 4.4), which would make this board's frames the iMX95's. Also
  to be read: `TILER_FEATURES` (the levels), `MMU_FEATURES` (VA and PA
  widths, which `pgtable::Shape` serves or refuses, repo:
  `mod.rs:268-272`), the L2 line, and the firmware's group and stream
  counts. The row times of the dEQP images are this board's own: the
  iMX95's ran at 500 MHz against the T6's G610, and this GPU runs from 300
  to 1050 MHz under its own clock (section 1.2).
- **What the G310 rows here would add.** A second G310 with another
  revision (rev 11 r1p0 against rev 7 r0p0) and another SoC: a result
  that differs between the two G310 boards is either the revision, the
  variant, or the SoC glue, not the compiler.

## 5. The display

- **Outputs in the device tree** (B): `/soc/vop@27500000`
  (`rockchip,rk3572-vop`, two video ports, power domain 13, `okay`),
  `/soc/vop@27100000` (`rockchip,rk3572-vop-lit`, `disabled`),
  `/soc/hdmi@27680000` (`rockchip,rk3572-dw-hdmi`, `okay`; the driver logs
  `dw-hdmi-qp-hdcp` and the PHY `rockchip-hdptx-phy-hdmi 2c310000.hdmiphy`),
  `/soc/edp@276b0000` (`disabled`), `/soc/dsi@276d0000`
  (`rockchip,rk3572-mipi-dsi`, `okay`) with `panel@0`
  (`simple-panel-dsi`, 4 lanes, `dsi,flags = <0xa03>`, 1024x600, pixel
  clock 45 MHz), and `/edp-panel` (`disabled`). The Forlinx node
  `forlinx_control` names `video_hdmi = "hdmi"`, `video_mipi = "mipi"`,
  matching the U-Boot environment's `video_hdmi`/`video_mipi`.
- **Outputs on the carrier** (FL-HW, "3.4 Carrier Board Interfaces",
  "3.5.17 Video Output Interface"): two. MIPI DSI, one 4-lane D-PHY 1.2
  port up to 2560x1600 at 60 Hz, for Forlinx's 7-inch 1024x600 panel; and
  HDMI TX (HDMI 2.1) on a standard socket, up to 4096x2160 at 60 Hz. The
  SoC's HDMI/eDP combo PHY could run eDP, but the carrier routes only
  HDMI; no LVDS. The device tree's 1024x600 DSI panel is therefore
  Forlinx's 7-inch panel (inference from the mode).
- **What is up** (B: `/sys/class/drm`, debugfs `dri/0/summary`):
  `card0-DSI-1` connected and enabled at 1024x600; `card0-HDMI-A-1`
  disconnected; `card0-Writeback-1`. Video port 0 disabled; video port 1
  active on DSI-1, "1024x600p56", `dclk[45000 kHz] real_dclk[44000 kHz]`,
  window `Esmart1-win0` with an `XR24` buffer of pitch 4096; the backlight
  at 200. weston runs (B: `ps`).
- **What that does not prove.** A DSI connector has no hot-plug: Linux
  reports it "connected" whether a panel is fitted or not. Whether a panel
  is on the DSI connector, and which, is the owner's to say (U9). Nothing
  on the farm captures the DSI or the HDMI output of this board.
- **What the tree has.** The T6's route is HDMI from Zephyr through VOP2,
  the HDMI QP controller and the HDPTX PHY, cold or adopting what Linux
  left (repo: `driver/docs/nanopc-t6-display.md`, status paragraph). This
  SoC has a VOP of the same family (`rockchip-vop2` binds it, B:
  `dmesg`) and the same HDMI PHY driver; that the T6's register sequences
  apply is an inference to check against the RK3572's register map
  (U10). The iMX95's route (`driver/docs/imx95-display.md`) is NXP's and
  does not apply. DSI from Zephyr is new on Rockchip in this tree.
- **For a first picture**: read-back carries the GL work first, as on the
  T6 and the iMX95 (`docs/notes/pre-study-imx95.md:724-729`); the display
  is a later item and needs a way to see it (a capture on the HDMI, as the
  T6 and the reTerminal have, or a person).

## 6. A stand-in for the iMX95's G310 work

What the iMX95 does today, from `docs/notes/pre-study-imx95.md` section 8
and `docs/notes/mali-g310-vs-g610.md`:

| iMX95 work | Kind | On the OK3572-C |
| --- | --- | --- |
| The compiler's lowering items, checked on the G310 by the host equivalence runs (`tools/mali/g310_equiv2/`, that note's extensions) | host, GPU-independent | needs no board at all |
| B5 `gl_test` on read-back | GPU and back end | yes, once B5 here passes; the same sample with this board's layer |
| B8 the dEQP-GLES2 tree (the T6's rows, `tools/cts/imx95-deqp-images.sh`) | GPU and compiler | yes, once B6 here passes: the same rows, built for this board; slices `tools/cts/log/<date>-ok3572-c-gles2-<set>-<sha8>/` |
| The G310 frame rules (the tile budget by variant) | GPU | if this board's variant is 0-2 (U8; Forlinx's "G310V2" points to 1); if it is 3-4 the frames are the G610's |
| glmark2-es2 (first run on 2026-11-28) | GPU, compiler, display | read-back scenes yes; on a display only after section 5 |
| B2-B3 identity and firmware | per board | measured again here (B3, B4) |
| The SCMI GPU power through the System Manager, WDOG3, the BBM GPR record, the Toradex U-Boot one-shot | i.MX 95 and Verdin | no |
| The X12 LVDS panel and the X4 DSI path, the direct-boot container | i.MX 95 and Mallow | no |

So the stand-in is, in order: the board runs our image (B2), the GPU
comes up and identifies (B3), the firmware boots (B4), a frame reads back
(B5), then gl_test and the dEQP-GLES2 rows (B6). From B6 on, a G310
question that the iMX95 would have answered by a run can be answered here,
with the two differences named (revision, variant). Until B6 nothing of
the iMX95's board work moves here.

## 7. Unknowns

| # | Question | What answers it |
| --- | --- | --- |
| U1 | Forlinx documents SPACE at "Hit key to stop autoboot('SPACE')" and a menu with "0 Exit to console" (FL-UM, "2.5.1"). Does that work over the farm's console with `bootdelay=0`, and does the prompt answer on the UART when the stored environment says `stdout=vidconsole`? Is "v5" exactly Rockchip's `v5` branch (2025.04)? | B1: a reboot with the console lease, the runner sending SPACE from the SPL banner on; `version`, `coninfo` |
| U2 | Which commands are enabled (`go`, `loady`, `tftp`, `dhcp`, `usb`, `ext4load`, cache control), and what `bdinfo` says (relocation address, DRAM banks) | B1: `help`, `bdinfo` |
| U3 | The RK3572's PMU power-domain registers for domain 1 (`RK3572_PD_GPU`) and its QoS block, the CRU offsets of the GPU gates `0x1cf`, `0x1d0`, `0x1ce`, and the SCMI clock's behaviour (rates, the PVTPLL). The sources are public in Rockchip's `develop-6.12` kernel (`clk-rk3572.c`, the power-domain driver) and `v5` U-Boot (`clk_rk3572.c`), section 3.1; their contents were not read. The SCMI side is a binary BL31 with no public source | H4 reads them; B3 checks under our image against Linux's `clk_summary` |
| U4 | Answered by Forlinx and the board: LPDDR5 (FL-PP), the 4 GB option (B), at 2736 MHz (B: `scmi_clk_ddr`) | answered |
| U5 | Which Linux and U-Boot MMC host is SDMMC0, the TF card (FL-HW names the socket, not the host) | `mmc list` at B1 |
| U6 | Can the ROM's USB download start our image (a loader with our code in place of the USB plug-in, entry 472 of `RK3572MINIALL.ini`), and does the DDR blob of rkbin's tip suit this module | a trial with the OTG cable and a person, only if the routes of B1 fail |
| U7 | The `GPU_ID` register's value (status nibble) | B3 |
| U8 | `CORE_FEATURES` (the Mesa variant; "G310V2" in Forlinx's product page suggests variant 1), `L2_FEATURES`, `TILER_FEATURES`, `MMU_FEATURES`, `COHERENCY_FEATURES` | B3 |
| U9 | Is a DSI panel fitted, which, and can the farm see it? | the owner |
| U10 | Does the T6's VOP2 and HDMI QP sequence apply to the RK3572's VOP and HDMI? | Rockchip's RK3572 display sources; a capture on HDMI |
| U11 | Does the pinned linux-firmware CSF file boot on this r1p0, and which GLB version does it report? | B4 |
| U12 | Does a DW watchdog timeout bring the board back to Linux (a full SoC reset through the CRU, or a CPU reset only)? | B2 with a proof image that arms and never feeds, with a person at `S1` the first time |

## 8. Proposed items, ordered

The finished work to size against: the T6's kernel side went from Z1 to
Z4 in about four weeks and the iMX95's from B1 to `gl_test` on read-back
in two days (2026-11-24 to 2026-11-25), because the GPU code was already
shared (`docs/notes/pre-study-imx95.md` sections 6 and 8). Here the GPU
code and the firmware are shared; the new parts are the SoC (GICv2,
Cortex-A53), the RK3572's GPU power and clocks, and the route.

Host items (no board):

| # | Item | Size | Depends on | Done when |
| --- | --- | --- | --- | --- |
| H1 | The `rk3572` SoC under `driver/soc/rockchip/` (GIC-400, arch timer, uart0, PSCI, CPU 0) and its build-only row in `driver/soc/check.rows` | S | — | a hello image builds; the row is green |
| H2 | The board `driver/boards/forlinx/ok3572_c/` (vendor prefix from the device tree's `forlinx,OK3572-C`): console uart0 at 1500000, the `zephyr,sram` window, the DW watchdog | S | H1 | the board's build row in `driver/boards/check.rows` |
| H3 | The board layer `driver/zephyr/lib/board/ok3572_c/`: the watchdog self-arm at boot (the T6's WDT0 code over `0x2c0c0000`), its marker line, the PSCI end; the console is the record (the board has one) | S | H2 | a hello image with the marker builds in its row |
| H4 | The RK3572 GPU power and clocks: `soc::rk3572` (PMU domain 1 and its QoS, the CRU gates, the SCMI clock over SMC) with host tests over a mock, modelled on `soc::rk3588` and `board::nanopc_t6_gpu`. Its facts come from Rockchip's `develop-6.12` kernel and `v5` U-Boot (GPL: facts with file and line, nothing transcribed, as `soc::rk3588` does); the SCMI clock's behaviour has no source and is measured (B3) | M | U3 read from those sources | the sequence pinned in a test |
| H5 | The OSAL board half `osal_zephyr_mali_board_up` for the board (the iMX95's file as the pattern) and gl_test's board conf | S | H3, H4 | gl_test builds for the board, a build row |
| H6 | The route in `tools/board.sh` (entry `ok3572-c`): the typed prompt route of B1's answer (`loady` over the console, or `ext4load` from `/userdata` if the owner says yes), `YAKO_ADDR`/`LOAD_END` from the board's `zephyr,sram`, the marker, `NB_WATCHDOG` | M | H3, B1 | `tools/board_selftest.sh` passes with the entry |
| H7 | The dEQP-GLES2 row images for the board (`tools/cts/imx95-deqp-images.sh`'s pattern) | S | H5 | the images build |

Board items:

| # | Item | Size | Depends on | Needs from the owner | Done when |
| --- | --- | --- | --- | --- | --- |
| B1 | U-Boot's prompt: reboot from Linux with the console lease, stop the autoboot, then `version`, `help`, `bdinfo`, `printenv`, `mmc list`, `mmc part`; then `boot` to Linux. Nothing saved | S | — | the say to reboot; the console lease; a person at `S1` if the board does not come back | U1, U2, U5 answered in the board's issue |
| B2 | A hello image by the chosen route: console banner, watchdog armed, PSCI reset back to Linux; once, a watchdog proof (U12) | S | H3, H6, B1 | as B1; for the route, the say on `/userdata` staging or a TFTP server or a medium | the marker and the return to Linux recorded |
| B3 | The GPU's power-on and identity from our image (`mali::ident`): `GPU_ID`, `CORE_FEATURES`, `SHADER_PRESENT`, `L2_FEATURES`, `TILER_FEATURES`, `MMU_FEATURES`, `COHERENCY_FEATURES` printed and recorded | S | H4, B2 | as B2 | U7, U8 answered |
| B4 | The firmware's boot with the pinned file (the T6's Z3 path) | S | B3 | as B2 | the GLB version and CS features (U11) |
| B5 | First frame read back, then `gl_test` on read-back | M | B4, H5 | as B2 | the board record |
| B6 | The dEQP-GLES2 tree as on the iMX95 | L (shared compiler work) | B5, H7 | as B2 | the slices under `tools/cts/log/` |
| B7 | The display: DSI panel or HDMI from Zephyr | L | B5, U9, U10 | which panel is fitted; a capture (an HDMI capture unit, as the reTerminal's NanoKVM) or a person | a picture seen |
| B8 | The product form: U-Boot starting our image from the eMMC by itself, or TF-A starting it directly | M | B5 | the say to write the eMMC or the boot configuration | a cold boot into our image recorded |

What the farm lacks for unattended runs:

- **Power.** No remote power control; `S1` on the carrier is the only
  switch (the resource's description). Every route depends on a reboot
  from Linux and on the image ending in PSCI or the watchdog; a hang
  before the watchdog is armed, or a watchdog that does not reset the SoC
  (U12), needs a person. A switched supply for the 12 V input is the
  missing piece.
- **The OTG port.** The flashing and MaskROM port is not connected to a
  farm host, so recovery from a bad eMMC write is a person's job, which is
  one more reason the routes above write nothing to the eMMC.
- **A network path for U-Boot.** The board's farm link is the tailnet in
  Linux's user-space networking; U-Boot has none. TFTP needs a server on
  the board's Ethernet segment.
- **Seeing the display.** No capture of the DSI or HDMI output.
- **The console.** The console resource exists; this pre-study did not use
  it. Whether its line holds 1500000 baud for YMODEM is a B1 read (the T6's
  sessions lost time to an adapter at the wrong rate, repo:
  `driver/tools/uboot-t6/README.md:23-33`).

Order logic: B1 comes first because U1 decides between the routes and
needs nothing of ours. H1-H3 and H6 are the only items that gate B2; H4
gates B3 and needs the RK3572 sources of U3. B7 does not block B5 or B6:
read-back carries the GL work, as on the T6 and the iMX95.

## Appendix A. The first pre-study, as main had it

Two pre-studies of this board were written from the same main (`bcd80684`).
The shorter one reached main first under this file's name; the note above
is the longer one, whose section numbers and item names (H1-H6, B1-B7,
U1-U12) the board's code and tools cite. The shorter one is kept here
whole, its sections renumbered A.n so that the two numberings do not
collide; its words are otherwise unchanged. It alone holds the run of
`panthor-gl` and `panthor-gltest` under the board's Linux (A.4) and the
kbase-against-panthor reading (A.3).

Where the two disagree, neither is corrected here: this appendix names the
GPU_ID family `0xac74xxxx`, BL31 "v2.12" and a "U-Boot 2017.09 derivative"
(A.1.1, A.1.5, A.2); the note above predicts `0xACB4100x` (section 4.1) and
reads BL31 v1.06 and a 2025.04 base off the board's own partitions (section
2.1). The register read (B3) and U-Boot's banner on the console (B1,
`ok3572-c-uboot-route.md`) are the measurements that settle them.


The OK3572-C pre-study (Rockchip RK3572, an Arm Mali-G310 of arch 10.12, one core): what the board's own Linux shows, which kernel driver runs the GPU (Rockchip's mali_kbase CSF, not panthor), where gpu-mali and gl_test stop under it, and the ordered items of stage 5 that follow.

Date 2026-12-11, main `bcd806843`. The board arrived 2026-12-12 on the plan's calendar; nothing in the tree mentioned it before this note. Board observation only: nothing was flashed, no boot file or U-Boot variable was changed, nothing was kexeced, and no file under `src/`, `driver/` or `tools/` changed. Stage 5 ('More boards', `ROADMAP.md`, issue #7).

### A.0 How to read this appendix

Every claim carries its source in brackets:

- **[observe]** read on the board under Forlinx's factory Buildroot (Linux 6.12.58) over ssh and the serial console, read-only: the live device tree, `/proc/iomem`, sysfs, dmesg, `lsmod`, the process list.
- **[sources]** read on the host in public sources: Rockchip's BSP kernel (`develop-6.12` device tree), rkbin, Mesa, mainline Linux and U-Boot. Not Forlinx's tree; where [observe] and [sources] disagree, [observe] wins.
- **[gltest]** the two yakogl binaries `panthor-gl` and `panthor-gltest`, cross-built on the host and run on the board once, as an ordinary user process.
- **[kbase-vs-panthor]** host reading of Rockchip's `develop-6.1` kbase UAPI headers (UK 1.30). Not the 6.12 driver the board runs; see section A.6.
- **[repo]** a file in this tree.

No board address, port, UART path or credential is written here; they are the farm's, not the tree's. No count, score or pass rate appears: none exists, as section A.4 says.

### A.V Verdict in eight lines

1. The GPU is a **Mali-G310** (Valhall, arch 10.12, one shader core, `core_mask` 0x1), the product line of the NanoPC-T6 comparison and the i.MX 95, not a G610. [observe][sources]
2. The kernel driver is **Rockchip's mali_kbase CSF** through `/dev/mali0`, not panthor. The `/dev/dri/renderD128` node belongs to the `rockchip` display driver. [observe][gltest]
3. The firmware is **CSF** (command stream frontend, Arm's `arch10.12` firmware), not job manager. [observe][sources]
4. **gpu-mali does not get past device open** on this kernel: its OSAL refuses the driver name `rockchip`, and pointed at `/dev/mali0` the first `DRM_IOCTL_VERSION` fails. No frame was drawn. [gltest]
5. The compiler, frame builder and Mali model of `src/mali/` and `src/shaderc/online/mali/` apply unchanged to a G310 (`mali-g310-vs-g610.md`); what is missing is the kernel-facing back end (kbase OSAL or panthor on this SoC) and the RK3572 SoC module (clocks, reset, power domain). [repo][sources]
6. The boot chain is Rockchip's closed idbloader, then a FIT with ATF BL31, OP-TEE and a U-Boot 2017.09 derivative, then a boot FIT with the kernel. kexec is unavailable. [observe]
7. Everything that would put our image or a panthor kernel on the board needs the owner's say (eMMC or boot configuration); they are listed as open questions in section A.6.
8. Next: a gpu-mali kbase-or-panthor decision, a standalone boot route, then dEQP-GLES2 with 0 Fail and the benchmarks (section A.7).

### A.1 The hardware

#### A.1.1 SoC and GPU identity

| Item | Value | Source |
|---|---|---|
| SoC | Rockchip RK3572 on Forlinx's OK3572-C | [observe] |
| GPU | Arm Mali-G310, Valhall, product 4 of arch 10.12; dmesg reports `arch 10.12.11`, one core (`core_mask` 0x1), revision r1p0 | [observe] |
| `GPU_ID` | `0xac74xxxx` family (arch 10.12, product 4 = G310); the variant is expected to be v2 (`CORE_FEATURES` 0x1) as on the Verdin iMX95 | [sources] |
| Firmware | CSF, Arm's `arch10.12` firmware | [observe][sources] |

Open question: the full `GPU_ID` word and `CORE_FEATURES` as read from the registers by our own code; the observation read the kernel's decoded line, and `src/mali/model.rs` needs no change only if the variant is the v2 one Mesa lists (`mali-g310-vs-g610.md`, "The variant is measured, not assumed").

#### A.1.2 Kernel driver, with the evidence

On this board the GPU is driven by Rockchip's **mali_kbase** (CSF flavour) and appears as `/dev/mali0`. Panthor is not in use. The evidence: [observe]

- the GPU's character device is `/dev/mali0`, and the vendor userland (`libmali`, EGL, GLES2, Vulkan; all Rockchip blobs) is installed and weston uses it;
- `/dev/dri/renderD128` is the `rockchip` DRM driver (display only), not a GPU render node;
- the BSP device tree's GPU node is `arm,mali-valhall`, the compatible kbase binds, not `arm,mali-valhall-csf` that panthor matches [sources];
- [gltest] confirms from the other side: our panthor OSAL stops on the driver name `rockchip`.

#### A.1.3 GPU resources from the live device tree [observe], cross-checked with [sources]

| Item | Value |
|---|---|
| MMIO base | `0x2d000000`, 2 MiB window (`0x200000`) |
| IRQs | SPI 334 (GPU), 332 (MMU), 333 (JOB) |
| Clocks | through SCMI (`CLK_GPU`); the BSP node also names `COREGROUP` and `STACKS` clocks |
| Power domain | id 1 (`RK3572_PD_GPU` in the BSP) |
| Regulator | `vdd_gpu_s0` |
| OPPs | 300 to 1050 MHz |
| Power state at idle | `gpu off-0`; it turns on when a context opens |

The IRQ order in the BSP is by number; the GPU/MMU/JOB assignment above is the live one. The MMIO base and the interrupts match the BSP `develop-6.12` `rk3572.dtsi` [sources]; the live `/proc/iomem` and `/proc/device-tree` are the authority.

#### A.1.4 Display path [observe]

VOP2 to DSI to a 1024x600 panel on video port 1. HDMI is wired on the carrier but untested. Our own code would need the VOP2 and DSI programming, or the display could stay with the SoC's own scanout through a framebuffer U-Boot leaves.

Open question: the carrier board's DSI connector location, and the HDMI path (the RK3572 has a combo HDMI/eDP PHY). [sources]

#### A.1.5 Boot chain [observe][sources]

BootROM, then the idbloader (Rockchip's DDR blob and SPL), then a FIT holding ATF BL31 v2.12, OP-TEE 4.8 and a U-Boot 2017.09 derivative ("v5"; U-Boot from eMMC LBA 0x4000 per [sources]), then the boot FIT: the kernel (44.4 MiB, loaded at `0x40400000`) and the device tree (`0x48300000`). rkbin carries BL31, the DDR blob and the SPL for the RK3572; mainline U-Boot and Zephyr have no RK3572 support.

- **kexec is unavailable** on the board's kernel, so a running Linux cannot hand over to our image.
- Starting our image therefore means U-Boot (`go` or `bootm`) or replacing the FIT in the `boot` partition 3. Both change the boot configuration: section A.6.
- A standalone image must call ATF through SMC for the GPU's SCMI clock and power, because the GPU clock is not a plain register gate. [observe][sources]

### A.2 The open-source stack [sources]

- **Kernel.** Mainline has panthor for CSF Mali but, as far as read, no RK3572 clock, reset and power-domain support, and none of its device tree. Rockchip's BSP (`develop-6.12`) has the SoC and a kbase node.
- **Mesa.** Panfrost/PanVk cover G310 (arch 10.12) through the same Valhall CSF path used for the NanoPC-T6's G610; `src/panfrost/` is the reference our back end is byte-compared against.
- **Firmware.** Arm's `arch10.12` CSF firmware; the driver loads it from the root filesystem.
- **Bootloaders.** Rockchip rkbin (closed idbloader parts); U-Boot is the vendor 2017.09 tree. No mainline U-Boot or Zephyr port for the RK3572. The datasheet and TRM are the missing pieces for any own register programming.

### A.3 What yakogl already has that applies

- `gpu-mali` is the Valhall CSF back end over panthor, proven on the RK3588 (NanoPC-T6, G610; `driver/docs/nanopc-t6-mali.md`). The shader side does not differ between G310 and G610; the one generated difference is the tile-buffer budget on G310 v1 to v3 (`docs/notes/mali-g310-vs-g610.md`). The i.MX 95 port already carries a G310 identity. [repo]
- A new SoC module is needed for the RK3572 (CRU, PMU, power domain, SCMI) beside `soc::rk3588`. [sources]

#### The kbase-versus-panthor ABI gap [kbase-vs-panthor]

gpu-mali's panthor OSAL (`tools/mali/panthor/src/osal.rs`) is DRM-shaped: it opens a DRM node, checks the driver name, and issues `DRM_IOCTL_PANTHOR_*`. kbase has a different character-device ABI on `/dev/mali0`, read from Rockchip `develop-6.1`, UK 1.30:

- every panthor ioctl the OSAL issues has a kbase counterpart or none; the table of the study maps each (device version and queries, context/VM creation, buffer allocation and mapping, queue-group creation, queue binding and doorbells, tiler heap, sync/fence handling);
- kbase has no DRM version call, no GEM handles (buffers are kbase memory with its own flags and a mmap offset cookie), and different group-create layout and ring/doorbell rules;
- the study read headers only: not `base_csf_notification` fields, ring-wrap and doorbell semantics, or kernel `.c`. The board runs 6.12.58, so the ioctl set and `GROUP_CREATE` layout may differ from the 6.1 headers read.

Port options:

- **(a) a kbase OSAL** beside the panthor one, keeping gpu-mali's frame builder; works on the board as shipped, but the 6.12 ABI must be dumped from the live driver first.
- **(b) panthor on the RK3572**: a kernel with panthor and the SoC's clock/power glue, which means flashing or changing the boot configuration. Open question: needs the owner's say.
- **(c) the standalone route**: our own image drives the GPU registers without Linux; no kbase or panthor ABI at all, but the SCMI/SMC calls and the boot route come first.

### A.4 How far gpu-mali and gl_test got under the board's Linux [gltest]

`panthor-gl` and `panthor-gltest` were cross-built on the host and run once as ordinary user processes on the board, weston still running and holding its context. Nothing on the board was changed. The runs stopped at device open; no frame, no case and no measurement exist, so there is nothing to record as a slice and no count, score or pass rate is given here. The verbatim stopping lines:

```
panthor-gl ... ERROR eglInitialize failed
panthor-gltest verdict case 0 ?: FAULT no case ran: gl_test_run returned -19
```

Why the kbase driver stops them: the panthor OSAL's `init` checks the DRM driver name and refuses `rockchip` (ENODEV, -19). Pointed at `/dev/mali0` instead (an extra read-only probe), the first `DRM_IOCTL_VERSION` fails with EPERM because kbase is not a DRM driver. The failing call sites are the driver-name check in `init` in `tools/mali/panthor/src/osal.rs` and that first ioctl. Not done: the vendor-blob comparison (a gl_test built against the board's `libmali`), and checking which process holds the GPU.

### A.5 What needs the board

- The full `GPU_ID`, `CORE_FEATURES` and `TILER_FEATURES` read by our own code, and the live kbase ioctl numbers and version (to port against 6.12 rather than 6.1).
- If option (a): every kbase ioctl of the OSAL's flow, run on the board, with weston stopped only if needed and restored afterwards (it starts from an init script at boot).
- The blob path for comparison: a gl_test built against `libmali`.
- The board has no compiler, python or dtc; everything is cross-built on the host and copied over. About 13 GB is free on `/`.
- The display: which connector the panel is on, and HDMI.

### A.6 Risks and open questions

The board's description forbids flashing the eMMC or changing the boot configuration without the owner's say. Everything below needs it, and none was done.

- Open question: may a kernel with panthor (and RK3572 clock, reset and power-domain glue) replace or sit beside Forlinx's kernel? It is the cheapest route to our gpu-mali as written, but changes the boot FIT or the kernel module set.
- Open question: may U-Boot start our image (`go` from the console, or a changed boot script/env)? How is the Forlinx U-Boot configured (autoboot, environment)? Does it allow `go` without changing boot files?
- Open question: may the FIT in `boot` partition 3 be replaced for a standalone image, with a recovery route?
- Open question: is an SD-card boot route possible that leaves the eMMC alone (the carrier supports boot from it and has boot-order resistors; can `SARADC_VIN0_BOOT` be set without a hardware change)?
- Open question: is a Zephyr SoC and board port for the RK3572 wanted, since Zephyr has none?
- Open question: one software `reboot` with the console captured and no key sent to U-Boot, to read its banner; not done.
- Risk: the ABI read is of 6.1 headers, the board runs 6.12.58. Risk: the BSP device tree is Rockchip's, not Forlinx's; the live tree is the authority. Risk: the GPU is shared with weston, so a measurement competes for it. Risk: the datasheet and TRM are not in hand.

### A.7 Proposed items, ordered

1. **Identity read and ioctl dump** (board, no change): read `GPU_ID`/`CORE_FEATURES` and dump the live kbase driver's ioctl numbers and version; decide kbase OSAL against panthor from them. Small.
2. **gpu-mali port**: the SoC module for the RK3572 and, per the owner's choice, either (a) a kbase OSAL or (b) panthor on this kernel. The first target is `gl_test_run` getting past device open.
3. **Standalone boot**: the route from section A.6 the owner approves (U-Boot `go`, FIT replacement or SD boot), the SCMI/SMC calls to ATF for the GPU clock and power, and a console.
4. **dEQP-GLES2 with 0 Fail** on the board, the slice under `tools/cts/log/` as the record.
5. **The benchmarks** on the same image.
