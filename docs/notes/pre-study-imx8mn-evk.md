<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Pre-study: NXP i.MX 8M Nano EVK (i.MX8MN, Vivante GC7000UL rev 0x6203)

The first, read-only survey of the NXP i.MX 8M Nano EVK (8MNANOD4-EVK, `imx8mn` in the tree): the serial console, the GPU's identity words read on the board (a GC7000 of revision 0x6203, customer 0x4, Mesa's hwdb row `gc7000ULN_v122`, against the i.MX8MP's 0x6204 / 0x11), memory, boot chain and boot device, the eMMC's partition table with the boot partition's file list and sha256, the image release, network and USB, and the restore path for each change a later item may make.

Date 2026-12-24, main `4b3a28444`. Stage 5 ('More boards', `ROADMAP.md`, issue #7). Board observation only: nothing was written to the eMMC, no SD card was used, no U-Boot variable was changed and no `saveenv` was run, no image of ours was booted, and no file under `src/`, `driver/` or `tools/` changed. The one state change was a clean `reboot` from the shell (to read U-Boot), stopped at the U-Boot prompt and continued with `boot`; the mains plug was never switched.

The board's boot chain was found changed on 2026-12-28 (section 2.2). A statement marked *(as surveyed; see section 2.2)* is what was read on 2026-12-24 and no longer describes the board, or has not been read again since; it stays as the restore reference.

The USB devices and the HDMI cable were likewise found changed on 2026-12-28. What sections 1.4 and 4 and verdict line 9 say of 2026-12-24 is the state at the time of the pre-study; each newer statement there has its own date and slice. The cabling can change again.

## How to read this note

Every claim carries its source in brackets:

- **[observe]** read on the board over its serial console (root shell of NXP's demo image, U-Boot's prompt) and, on 2026-12-24, its HDMI picture through the farm's KVM: `/proc`, sysfs, debugfs, the live device tree, dmesg, `mmc extcsd`, U-Boot's `printenv`, `bdinfo`, `mmc` commands, and registers read through `/dev/mem` (read-only `mmap`).
- **[sources]** public sources read on the host: Mesa 26.2.1's NXP hwdb (`src/etnaviv/hwdb/nxp/gc_feature_database.h`, cited `H:line`), U-Boot v2023.10, NXP's IMXLINUX download page.
- **[repo]** a file in this tree.

No board address, port, UART path, MAC address, serial number or credential is written here; they are the farm's, not the tree's. The raw console text stays under `records/imx8mn/` on the host (gitignored).

## Verdict in ten lines

1. Serial: the A53 Linux console and U-Boot are on the serial adapter's **second** interface, **115200 8N1** (no flow control); Linux names it `ttymxc1` (UART2). The first interface was not checked in this session. [observe]
2. SoC: **i.MX8MNano Quad**, silicon revision 1.0 (`soc_id` `i.MX8MN`), four Cortex-A53 (part 0xd03 r0p4) at 1200 MHz, consumer grade. [observe]
3. GPU: **ChipID 0x7000, ChipRevision 0x6203, ProductID 0x70003, EcoID 0x0, CustomerID 0x4**, ChipDate 0x20180816, ChipTime 0x09364500, read from its registers and matching galcore's own report. That is exactly Mesa's NXP hwdb row `gc7000ULN_v122` (`H:17946`). [observe][sources]
4. Against the i.MX8MP's GC7000UL (`gc7000ULN_v123`, revision 0x6204, customer 0x11, `H:18839`): the hwdb rows differ in four feature bits and nothing else (section 1.2). The `vivante` back end therefore fits, with a profile for revision 0x6203. [sources]
5. Memory: **2 GiB DDR4** at 3200 MT/s; Linux sees 0x40000000..0xbfffffff less OP-TEE's 32 MiB at 0x56000000. [observe]
6. Boot: boot ROM, then NXP's U-Boot SPL and U-Boot 2026.04 (`lf_v2026.04`) with TF-A v2.14.1 and OP-TEE, from **eMMC boot partition 1**; kernel and device tree from the eMMC's FAT partition, root on its ext4 partition. No SD card is present. [observe] *(as surveyed; see section 2.2)*
7. Image: **NXP i.MX Distro with Wayland and XWayland 6.18-wrynose**, kernel `6.18.20-2.0.0`, i.e. NXP's **Linux 6.18.20_2.0.0** release; Weston with GoPoint, galcore 6.4.11.p4 built in. [observe]
8. U-Boot runs its default environment (the stored one has a bad CRC), autoboot after 2 s, any key stops it; `bootflow scan` looks at USB, the SD slot and the eMMC before NXP's `bsp_bootcmd`. [observe] *(as surveyed; see section 2.2)*
9. Network: Ethernet is cabled with link, has an IPv4 lease, a default route and reaches the internet with DNS; Wi-Fi is down. USB, as surveyed on 2026-12-24: no device of any kind was enumerated (the one USB controller was in OTG/gadget mode). On 2026-12-28 a hub with the Waveshare panel's touch controller and a Stream Deck was on the board's USB, and HDMI went to that panel, not to the KVM (`tools/cts/log/2026-12-28-imx8mn-display-b5b51ed7/`). On 2026-12-29 the same devices were enumerated on the board's USB and the panel showed the board's HDMI picture (`tools/cts/log/2026-12-29-imx8mn-display-06f8cfba/`). [observe]
10. A later item may boot our image one-shot from the U-Boot prompt with nothing to restore; every change to storage has its undo in section 5. Three things need a person (section 6). *(as surveyed; see section 2.2)*

## 1. The hardware

### 1.1 SoC, board and memory [observe]

| Item | Value |
|---|---|
| Board | `/proc/device-tree/model` "NXP i.MX8MNano EVK board"; compatible `fsl,imx8mn-evk`, `fsl,imx8mn`. U-Boot's `board_name` is "DDR4 EVK", `board` `imx8mn_evk`. |
| SoC | `/sys/devices/soc0`: machine "NXP i.MX8MNano EVK board", family "Freescale i.MX", soc_id `i.MX8MN`, revision 1.0. U-Boot: "NXP i.MX8MNano Quad Rev1.0 A53 at 1200 MHz", "Consumer temperature grade (0C to 95C)". |
| CPUs | 4 x Cortex-A53 (implementer 0x41, part 0xd03, variant 0, revision 4); `fp asimd evtstrm aes pmull sha1 sha2 crc32 cpuid`. |
| DRAM | U-Boot SPL "DRAM rate 3200MTS", U-Boot "DRAM: 2 GiB". `bdinfo`: bank 0 0x40000000 size 0x16000000, bank 1 0x58000000 size 0x68000000 (the same two ranges in the live `memory@40000000` node). The gap 0x56000000..0x57ffffff is OP-TEE (`optee_core@56000000` 30 MiB, `optee_shm@57e00000` 2 MiB in the kernel log). Linux `MemTotal` 1988248 kB; a 640 MiB CMA pool at 0x58000000. |
| eMMC | `mmc2` (U-Boot `FSL_SDHC: 2 (eMMC)`): manufacturer 0x45, name DG4032, eMMC 5.1, 29.1 GiB user area, HS400ES 8-bit DDR, two 4 MiB boot partitions, 4 MiB RPMB, life time estimate A and B 0x01. |
| SD slot | `mmc1` (`mmc@30b50000`): no card (Linux shows no card on the host; U-Boot says "MMC: no card present"). |
| SPI NOR | `mtd0` "30bb0000.spi", 32 MiB, erase size 64 KiB; not used by the boot chain read here. |
| Wi-Fi | SDIO on `mmc0` (NXP `moal`/`mlan` driver, interfaces down). |

The kernel was given `imx8mn-evk.dtb` (U-Boot `fdtfile`), the device tree NXP's BSP names for the EVK; the DDR4 variant's `imx8mn-ddr4-evk.dtb` is also on the boot partition but is not the one loaded. Which of the two describes this board is the 'sources' item's question; the GPU node is the same SoC node in both.

### 1.2 GPU identity

The running system's report [observe]: dmesg "Galcore version 6.4.11.p4.1190909" and "[drm] Initialized vivante 1.0.0 for 40000000.imx8_gpu_ss"; `/sys/kernel/debug/gc/info` "model 7000, revision 6203, product 70003, eco 0"; `/sys/kernel/debug/gc/clk` "mc clock 600 MHz, sh clock 600 MHz". galcore is built into the kernel (not in `lsmod`); no `gpuinfo` tool is installed; etnaviv is not used.

The registers, read through `/dev/mem` at the GPU base 0x38000000 from the device tree while `weston-simple-egl -b` drew without vsync (so galcore kept the GPU powered) [observe]:

| Offset | Register | Value |
|---|---|---|
| 0x020 | ChipID | 0x00007000 |
| 0x024 | ChipRevision | 0x00006203 |
| 0x028 | ChipDate | 0x20180816 |
| 0x02c | ChipTime | 0x09364500 |
| 0x030 | CustomerID | 0x00000004 |
| 0x0a8 | ProductID | 0x00070003 |
| 0x0e8 | EcoID | 0x00000000 |
| 0x01c | features | 0xe0687ca5 |
| 0x034 | minor features 0 | 0xc9799eff |
| 0x074 | minor features 1 | 0xfefbfadb |
| 0x084 | minor features 2 | 0xeb9d4fbf |
| 0x088 | minor features 3 | 0xedfffcfd |
| 0x094 | minor features 4 | 0xdb0dafc7 |
| 0x0a0 | minor features 5 | 0xbb5ac733 |
| 0x0d8 | minor features 6 | 0x00000000 |

Five passes were made, two beside a vsync-paced `weston-simple-egl` and three beside `weston-simple-egl -b`; one pass read the whole list, the other four ended with SIGBUS (not a hang: the shell came back at once) part way, at the moment galcore gated the GPU between frames (its power-off timeout is 300 ms). Every identity and feature word read in more than one pass read the same; only the clock and idle registers 0x000 and 0x004 moved. A later reader must hold the GPU on (a GL client drawing without vsync, or our own power code) before it reads. [observe]

The feature words 0x1c, 0x34 and 0x74 are the same words the i.MX8MP's and the STM32MP257F's Vivante parts report ([repo] `docs/notes/imx8mp-gc-driver-notes.md`, `docs/notes/stm32mp257f-dk-bringup.md`); as that note says, the registers do not tell these parts apart and the hwdb is the source of the feature set.

Against Mesa's NXP hwdb [sources]: the identity (0x7000, 0x6203, 0x70003, eco 0, customer 0x4) is the row `gc7000ULN_v122` (`H:17946`). The i.MX8MP's rows are `gc7000ULN_v123` (`H:18839`, eco 0, and `H:19733`, eco 1), revision 0x6204, customer 0x11. Compared field by field, the v122 row differs from both v123 rows in the identity and in four feature bits, all 1 on the i.MX8MP and 0 here; every value field (temp registers 0x40, threads 0x200, two shader cores, 0x200 instructions, 0x140 constants, one core, and the rest) is the same:

| Feature bit | i.MX8MN (v122) | i.MX8MP (v123) |
|---|---|---|
| `gcFEATURE_BIT_MC_FCCACHE_BYTEMASK` (`H:18379`) | 0 | 1 |
| `gcFEATURE_BIT_FE_PATCHLIST_FETCH_FIX` (`H:18382`) | 0 | 1 |
| `gcFEATURE_BIT_DE_2D_FAST_CLEAR` (`H:18429`) | 0 | 1 |
| `gcFEATURE_BIT_IMGLD_WIDTH_LT16_FIX` (`H:18457`) | 0 | 1 |

Whether any of the four reaches a path of `src/vivante/` (the back end keys on revision 0x6204 in its comments, [repo] `src/vivante/regs.rs`, `src/vivante/state.rs`) is the 'gc-profile' item's.

### 1.3 GPU resources from the live device tree [observe]

| Item | Value |
|---|---|
| Node | `/soc@0/gpu@38000000`, compatible `vivante,gc`; the NXP wrapper `/imx8_gpu_ss` (compatible `fsl,imx8mn-gpu`, `fsl,imx8-gpu-ss`) points at it (`cores`) |
| MMIO | 0x38000000, size 0x8000 |
| Interrupt | GIC SPI 3, level high |
| Clocks | `reg`, `bus`, `core`, `shader` (four CCM clocks) |
| Assigned rates | 600 MHz, 600 MHz, 800 MHz, 400 MHz, 1200 MHz on the five `assigned-clocks`; galcore reports core and shader at 600 MHz |
| Power domain | the GPC's `pgc/power-domain@2` (reg 2) |
| GPU memory | `imx8_gpu_ss` `reg`: `phys_baseaddr` 0x40000000 size 0x80000000, `contiguous_mem` size 0x08000000 (128 MiB, base left to the driver); galcore's module parameters `baseAddress` 0x40000000, `physSize` 0x80000000, `contiguousSize` unset (0xffffffff, so the device tree's value is used), `powerManagement` 1, `registerBases` 0x38000000 |

The power-domain index, clock ids and their meaning in the CCM and GPCv2 are the 'sources' and 'soc-power' items'.

### 1.4 Display [observe]

As surveyed on 2026-12-24: DRM connector `HDMI-A-1` (card1, `vivante` is card0) connected, current mode 1920x1080 at 60 Hz (148.5 MHz) through LCDIF, MIPI-DSI and the ADV7535 bridge (U-Boot "Video Link 0 (1920 x 1080)": `lcdif@32e00000`, `dsi@32e10000`, `adv7535@3d`). On 2026-12-24 the KVM showed Weston's desktop with the GoPoint and terminal icons before the reboot. Modes are the 'display-survey' item's.

On 2026-12-28 the HDMI output no longer went to the farm's KVM but to the Waveshare 3.4-inch panel: NXP's Linux reported `HDMI-A-1` connected, read an EDID with monitor name `WSD034` and listed 800x800 first. The KVM's screenshot calls answered that capture was unavailable (`tools/cts/log/2026-12-28-imx8mn-display-b5b51ed7/`, `README.md` and `linux-reads.txt`). [observe]

On 2026-12-29 HDMI still went to the panel: our `imx8mn_display800` sent 800x800 at 59.4 MHz, the panel's preferred mode, which it took from the EDID, and the camera `tailvision-imx8mn` saw its picture on the panel (`tools/cts/log/2026-12-29-imx8mn-display-06f8cfba/`, `README.md`). The monitor name was not read that day, and the KVM was not tried. [observe]

## 2. Boot chain [observe]

*As surveyed on 2026-12-24; see section 2.2 for the chain found on 2026-12-28.*

| Stage | What the console said |
|---|---|
| Boot ROM | `SRC_SBMR1` (0x30390058) = 0x00000000, `SRC_SBMR2` (0x30390070) = 0x02040009 |
| SPL | "U-Boot SPL 2026.04-lf_v2026.04+g6eeef838dac+p0 (Jun 02 2026)", DDR init 3200 MT/s, "Trying to boot from BOOTROM", "Boot Stage: Primary boot", "image offset 0x0, pagesize 0x200, ivt offset 0x0" |
| TF-A | "BL31: v2.14.1(release):lf-6.18.20-2.0.0-rc1-5-g0779f89a5" |
| OP-TEE | `tee.bin` on the boot partition; reserved at 0x56000000 |
| U-Boot | "U-Boot 2026.04-lf_v2026.04+g6eeef838dac+p0", aarch64-poky-linux-gcc 15.2.0; "Loading Environment from MMC... Reading from MMC(2)... *** Warning - bad CRC, using default environment"; "flash target is MMC:2"; "Hit any key to stop autoboot" from 2 *(as surveyed; see section 2.2)* |
| Kernel | `fatload mmc 2:1` of `Image` and `imx8mn-evk.dtb`, `booti`; command line `console=ttymxc1,115200 root=/dev/mmcblk2p2 rootwait rw` *(as surveyed; see section 2.2)* |

**Boot device.** The eMMC's `PARTITION_CONFIG` is 0x08 ("Boot Partition 1 enabled", no access to boot partition selected), `BOOT_BUS_CONDITIONS` 0x00, `BOOT_INFO` 0x07. The SPL's "image offset 0x0" is the image at the start of a boot partition (it sits 32 KiB into the user area on SD-style layouts). `mmcblk2boot0` starts with an IVT (`d1 00 20 41`), and its first 2 MiB are byte-identical with the copy 32 KiB into the user area; so the boot ROM loaded the SPL from **eMMC boot partition 1**, and a second copy of the same boot image lies in the user area before partition 1.

**Boot mode bits.** The raw words are above. `SRC_SBMR1` (the BOOT_CFG word) is 0: no boot configuration is latched from fuses or pins. In `SRC_SBMR2` the field at bits 27:24 is 0b0010; NXP community answers give BOOT_MODE 0b0010 on this SoC as the eMMC on uSDHC3, which matches what the board did [sources: NXP community, not the reference manual]. The remaining set bits (0, 3 and 18) are not interpreted here: the reference manual's SRC_SBMR2 table was not in hand, and the bit meanings belong to the 'sources' item. The positions of the board's boot switches were not seen (no camera); see section 6.

**kexec.** The kernel has `CONFIG_KEXEC=y` and `CONFIG_KEXEC_FILE=y`, and `/sbin/kexec` is installed; not used here. `/dev/mem` is `CONFIG_STRICT_DEVMEM=y` without `IO_STRICT_DEVMEM`, so MMIO reads as root work.

### 2.1 U-Boot's default environment [observe]

*This whole subsection is as surveyed; see section 2.2. The environment in force is now a stored one, with another `bootdelay` and `bootcmd`.*

The environment in force is the built-in default (nothing stored). The variables a later item needs:

```
bootdelay=2
boot_targets=usb0 mmc1 mmc2 dhcp
bootcmd=run sr_ir_v2_cmd;bootflow scan -lb; run bsp_bootcmd
bsp_bootcmd=setenv opteeoverlay yes;echo Running BSP bootcmd ...; mmc dev ${mmcdev}; if mmc rescan; then if run loadimage; then run mmcboot; else run netboot; fi; fi;
mmcdev=2  mmcpart=1  sd_dev=1  emmc_dev=2
image=Image  fdtfile="imx8mn-evk.dtb"  boot_fit=no
loadaddr=0x40400000  kernel_addr_r=0x40400000  fdt_addr_r=0x43000000
initrd_addr=0x48080000  scriptaddr=0x43500000  pxefile_addr_r=0x40100000
mmcargs=setenv bootargs ${jh_clk} ${mcore_clk} console=${console} root=${mmcroot}
mmcroot=/dev/mmcblk2p2 rootwait rw  console=ttymxc1,115200
nodes=/usbg1 /wdt-reboot /mcu_rdc /soc@0/gpu@38000000 ... (removed from the control DT by sr_ir_v2_cmd)
```

`bootflow scan` ran first and found nothing: "No USB controllers found" (the USB port is not available to U-Boot), "MMC: no card present" for the SD slot, no extlinux file or boot script on the eMMC, and "Unknown uclass 'dhcp'"; then `bsp_bootcmd` booted. So a `boot.scr` or `extlinux/extlinux.conf` on the SD card or on the eMMC's FAT partition would be taken before NXP's boot (section 5). `bdinfo`: U-Boot relocated to the top of DRAM (0xbecea000), its framebuffer at 0xbee00000 (1920x1080x32).

### 2.2 The boot chain as found on 2026-12-28 [observe]

Read by a later session that wrote nothing to the board and changed no setting. The files cited here are those of the slice `tools/cts/log/2026-12-28-imx8mn-display-b5b51ed7/`. The board had been set up differently by someone other than that session [`README.md`]. A second read-only session, on 2026-12-30 (issue #35901), read what that slice does not show; it made no slice, and what it found is marked [observe: read-only session of 2026-12-30]. A third board session, on 2027-01-01 (the one that read section 3's hashes again), also made no slice; what it read is in section 3, and what else it saw is marked [reported: session of item `bootpart-hashes`, 2027-01-01].

| Stage | What was found | File of the slice |
|---|---|---|
| SPL and TF-A | The SPL and BL31 banners are those of the table above: "U-Boot SPL 2026.04-lf_v2026.04+g6eeef838dac+p0 (Jun 02 2026 ...)", "Boot Stage: Primary boot", "BL31: v2.14.1(release):lf-6.18.20-2.0.0-rc1-5-g0779f89a5" | `console.txt` |
| First U-Boot | "U-Boot 2026.04-g35ccdb119a1d-dirty (Dec 28 2026 - 20:01:39 +0900)", "Loading Environment from <NULL>... OK", no autoboot line. On 2027-01-01 boot partition 1 held a later build, of Dec 29 2026 - 02:54:59 +0900 (section 3) | `console.txt` (the Dec 28 build) |
| jog image | The first U-Boot loads and starts a Zephyr image ("jog: the Jog Display at 800x800") from `/root/jog-display.bin` on the eMMC's second partition | `README.md` |
| Way to the second U-Boot | The jog image hands over to it only when a key comes at the right moment; the console then says "jog: full U-Boot" (the first U-Boot's own conditions, read on 2026-12-30, are below) | `README.md`, `console.txt` |
| Second (full) U-Boot | "U-Boot 2026.04-g35ccdb119a1d-dirty (Dec 28 2026 - 09:30:09 +0900)", "Loading Environment from MMC... Reading from MMC(2)... OK", "Hit any key to stop autoboot: 0" | `console.txt` |
| Its environment | A stored environment, `bootdelay=0`, and a `bootcmd` that runs `jog_boot`, then `linux_bootcmd` | `README.md` |
| NXP's Linux | Still on the eMMC. Started by hand with `run linux_bootcmd`: kernel `6.18.20-2.0.0-gb096ce610e95`, command line `console=ttymxc1,115200 root=/dev/mmcblk2p2 rootwait rw` | `README.md`, `linux-reads.txt` |

**Where the two U-Boots lie.** The first is in eMMC boot partition 1, the full one in boot partition 2. [observe: read-only session of 2026-12-30]

**What the first U-Boot does.** It has no `bootflow`, `boot.scr` or hush string. On a normal start it loads `/root/jog-display.bin` from the eMMC's second partition and jumps to it. When bit 30 of the register at 0x30390098 is set, or (read from the disassembly) a key arrived, it writes a stop mark and starts the full U-Boot, which stops at its prompt. When `jog-display.bin` does not load it starts the full U-Boot without the mark; that path was read from the disassembly, not tried. [observe: read-only session of 2026-12-30]

**The full U-Boot's stored environment** [observe: read-only session of 2026-12-30]:

- `bootcmd`: if the word at 0x9ffff000 is 0x504f5453, clear it and stop; else run `jog_boot`, then `linux_bootcmd`.
- `jog_boot`: `ext4load mmc 2:2 0x60000000 /root/jog-display.bin`, then `go 0x60000000`.
- `linux_bootcmd`: `run sr_ir_v2_cmd; bootflow scan -lb; run bsp_bootcmd`.

**When `/boot.scr` is taken.** `bootflow scan`, which takes `/boot.scr`, runs only inside `linux_bootcmd`. So with nothing typed, a power cycle never reaches an armed `/boot.scr` while the jog image loads; and while `/boot.scr` is armed, running `linux_bootcmd` by hand starts that script's image, not NXP's Linux. [observe: read-only session of 2026-12-30]

**Reaching U-Boot's prompt.** Ctrl-C and space were sent continuously from the start of SPL. That reached the full U-Boot's prompt after most cold power cycles, and after none of the warm reboots tried from NXP's Linux: each of those started the jog image [`README.md`].

**What a reset does.** A power cycle or a reboot with no key sent no longer leads straight to NXP's Linux: the first U-Boot starts the jog image [`README.md`].

**Where the stored environment lies.** At byte 0x700000 of the eMMC's user area. Neither the slice's session nor that of 2026-12-30 showed this; it was read on 2027-01-01 (section 3, and section 9.1 for a restore). [observe]

**NXP's root filesystem since the survey.** It has been modified since the survey of 2026-12-24 and runs a service whose description starts "Keep the 800x800 HDMI LCD" and concerns the pixel clock PLL and a connector poll. The service is not ours. [reported: session of item `bootpart-hashes`, 2027-01-01]

**Open: U-Boot and BL31 on a warm reboot.** On that session's warm reboot no U-Boot or BL31 banner was printed between SPL and the Zephyr image's own lines. Whether the console was silent or SPL now starts the image directly was not investigated. The table above is what the slice's console showed on 2026-12-28. [reported: session of item `bootpart-hashes`, 2027-01-01]

## 3. Storage record [observe]

*Surveyed on 2026-12-24. The four hashes outside the filesystems and the boot partition's file list were read again on 2027-01-01 (the table and the paragraphs below carry their date). The partition table (`sfdisk -d`), the filesystem figures and the image's release were not read again; they stay as surveyed (see section 2.2).*

**eMMC user area** (`/dev/mmcblk2`, `sfdisk -d`; DOS label, disk id 0x076c4a2a, 512-byte sectors):

| Partition | Start | Sectors | Type | Filesystem | Label | PARTUUID | Mounted |
|---|---|---|---|---|---|---|---|
| p1 | 16384 | 524288 (256 MiB) | 0x0c, bootable | vfat (UUID EB94-FA78) | boot | 076c4a2a-01 | `/run/media/boot-mmcblk2p1`, 36 MiB used |
| p2 | 540672 | 19369292 (9.2 GiB) | 0x83 | ext4 (UUID d6c7e1ce-82cf-451b-8650-21b84f48f2b3) | root | 076c4a2a-02 | `/`, 5.2 GiB used, 3.3 GiB free |

About 19.6 GiB after p2 is unpartitioned. `mmcblk2boot0` and `mmcblk2boot1` are 4 MiB each, `force_ro` 1, not write protected.

**Hashes of the areas outside the filesystems** (sha256). The second column is what the survey read and what a restore to the surveyed state has to match; the third is what the eMMC held on 2027-01-01, read from NXP's Linux without a write:

| Area | sha256, 2026-12-24 | sha256, 2027-01-01 | |
|---|---|---|---|
| `mmcblk2boot0` (whole, 4 MiB) | `b94bb06a29af9e05ce6c326d64355ed0b77d64772ebf8fbe96aefac70462b261` | `4781bbda3dcce9755d5804fd22f810320006b3044ccd7a280449ed5ea1088cbd` | **changed** |
| `mmcblk2boot1` (whole, 4 MiB) | `bb9f8df61474d25e71fa00722318cd387396ca1736605e1248821cc0de3d3af8` | `a3891665985055c2eb487fe4fe0cdc5b404ec40c61fc2d37d82405cacd653e89` | **changed** |
| `mmcblk2` sector 0 (MBR) | `75ea28aee355c26b32caf23078c84af77e35c8957acd62d461152895a3e9e7ca` | `75ea28aee355c26b32caf23078c84af77e35c8957acd62d461152895a3e9e7ca` | unchanged |
| `mmcblk2` sectors 64..16383 (boot image copy and the environment area) | `b5d91466fccee748cc5726e030f00c7db4f467b548a886f37a9d981ef764f6af` | `fd9f676f02877401c8ceb9556b14e3e86b516e68122bfd646235f77189ea6412` | **changed** (the environment only) |

What the changed areas hold, as read on 2027-01-01 [observe]:

| Area | Version strings (`strings`, with their byte offset in the area) |
|---|---|
| `mmcblk2boot0` | 0x12825 `U-Boot SPL 2026.04-lf_v2026.04+g6eeef838dac+p0 (Jun 02 2026 - 15:03:39 +0000)`; 0x868a1 `U-Boot 2026.04-g35ccdb119a1d-dirty (Dec 29 2026 - 02:54:59 +0900)`, newer than the first U-Boot of section 2.2 |
| `mmcblk2boot1` | 0xc7a47 `U-Boot 2026.04-g35ccdb119a1d-dirty`; 0xd164f `U-Boot 2026.04-g35ccdb119a1d-dirty (Dec 28 2026 - 09:30:09 +0900)`; 0x133573 and 0x13c4f5 `U-Boot 2026.04-lf_v2026.04+g6eeef838dac+p0` (the latter dated Jun 02 2026) |
| `mmcblk2` from sector 64 | SPL and U-Boot `2026.04-lf_v2026.04+g6eeef838dac+p0` (Jun 02 2026) only: NXP's boot image |

- **Sectors 64..16383.** The stored environment lies at byte 0x700000 of the user area (`jog_boot=` and `linux_bootcmd=` are found there), and nothing non-zero follows its 3576th byte up to 8 MiB. With the 16 KiB from 0x700000 replaced by zeros, in memory only, the area hashes to the survey's `b5d914...f6af` exactly. So the environment is the one thing written here, and the boot image copy is as surveyed.
- **`mmcblk2boot1`.** The survey's `bb9f8d...3af8` is the sha256 of 4 MiB of zeros: the partition was empty.
- **`mmcblk2boot0`.** The survey's hash was not rebuilt. The first 2 MiB from sector 64 of the user area, which the survey found identical to those of `boot0` (section 2), have the sha256 `287ae45de3e19fcf2870d932ded70d109b101744a6cbfcf976c02dcd86feca5c` for `boot0` today and `4ec46cbe874faf60b3d476a4acf19e1619b82ecd6b8e78294db9517960c570f8` for the user area; the two first differ at byte 360455. The unchanged user-area copy followed by zeros to 4 MiB does not give `b94bb0...b261`, at any length in steps of 512 bytes from 1 MiB.
- **EXT_CSD** (`mmc extcsd read`): `PARTITION_CONFIG` 0x08 (boot partition 1 enabled, no access to a boot partition), `BOOT_BUS_CONDITIONS` 0x00, `BOOT_INFO` 0x07, `BOOT_WP` 0x00, as surveyed. Both boot partitions have `force_ro` 1.

**Boot partition** (`mmcblk2p1`), every file, size in bytes and sha256 (all dated 2011-04-05, the image builder's fixed date). Read again on 2027-01-01: the same 37 files with the same sizes and sha256, and no other file (no `boot.scr`, no `yakogl/`), so one column serves both dates:

| File | Size | sha256 |
|---|---|---|
| `Image` | 35678720 | `81a5b4ef160c1e4e3990a68e35fe86a30782c9e23b6ffe987f9618d9eebb755a` |
| `imx8mn-ddr3l-evk-ak5558.dtb` | 39799 | `b70c2e7a02f38269b3c6d0b0c421860ca78a97e76cc775f49a0f9944868f97c5` |
| `imx8mn-ddr3l-evk-rpmsg.dtb` | 41049 | `0ee1f79c599c7b6d6ff4bef7ca808f32aff70064937e9524f54af0cd660ea6e1` |
| `imx8mn-ddr3l-evk.dtb` | 39783 | `81e620c051802bc00149f8b5a89a32437063fc1099d1a80188cf6d9b9842f571` |
| `imx8mn-ddr4-evk-ak5558.dtb` | 41847 | `679aef5c5bdc63f6fb703732b3f328185a8a4d48a0550d2c001f7f3ff41328ef` |
| `imx8mn-ddr4-evk-lk.dtb` | 42555 | `a813a032acf3e62e447c2ba8988c3396cf7a431f5010328c1ea17cb46c6cafd1` |
| `imx8mn-ddr4-evk-rm67191-cmd-ram.dtb` | 42303 | `31a25201d8ea107a450e0eeefb7a4b87dbdf5b8b8bd9c1fe520e90f7da5ee539` |
| `imx8mn-ddr4-evk-rm67191.dtb` | 42303 | `21a05887fa7005483bb365e42e7b8d5fd4b8d4dcba046afb03a307226517c730` |
| `imx8mn-ddr4-evk-rm67199-cmd-ram.dtb` | 42377 | `ed1be2028aec48aface3bfb9cbf0ba5e0b81b5e6a97bcbb6eff311a55363e231` |
| `imx8mn-ddr4-evk-rm67199.dtb` | 42377 | `07e3bd6403dde212f6097ed997dfb499a819f77bd3be40471ca44ea2c166fb80` |
| `imx8mn-ddr4-evk-rm692c9.dtb` | 41973 | `1656d8e33c301ba141c4a261853dad6eb4f925c969c9b2328947f1d1d7fd257b` |
| `imx8mn-ddr4-evk-rpmsg.dtb` | 43060 | `3ac5e54a75377f481b5756cfd338b1e456fdf3ef17a5bcbf0b8e3c0fbd6de508` |
| `imx8mn-ddr4-evk-usd-wifi.dtb` | 41882 | `d0d4b34d0b1ad95c0f0dffcf585c213a755c087a5c748a6d76baf7ac8f506444` |
| `imx8mn-ddr4-evk.dtb` | 41831 | `e1c7bd47496958b973af1e5baa1ec32175a1137e3a1a1b4e0940c92c23911f85` |
| `imx8mn-evk-8mic-revE.dtb` | 44495 | `cca1f6a2c10240f927338a9abb1ee8817922625f4ee625ccea5b157a29960051` |
| `imx8mn-evk-8mic-swpdm.dtb` | 44828 | `9fed996fb4ff8b2f217a09929d47e375e55b1de848655591fe88ebc3db6fab13` |
| `imx8mn-evk-ak5558.dtb` | 41783 | `cdc868ae3ea928c17efd8fc99b3238bc020112172f76e220c44a45cb08fb21b2` |
| `imx8mn-evk-inmate.dtb` | 3238 | `36cac6c3bf6cae009cfac155fc81eefa49f8dd53f7fee6b0b2f2b7d81c95f635` |
| `imx8mn-evk-lk.dtb` | 42491 | `d17ee6422bb76c6afeb62f76a89ce6056f6a63d764e4e1683b35880702d730ad` |
| `imx8mn-evk-rm67191-cmd-ram.dtb` | 42239 | `ced393814b38e4c2c1dcdc05786bef6bc608b4b707233076e74b6bded8b7c9b5` |
| `imx8mn-evk-rm67191.dtb` | 42239 | `a56f38516e45a43f4afb9b7650e722723ae79c24f71fe88b82afe4505ef5fd4c` |
| `imx8mn-evk-rm67199-cmd-ram.dtb` | 42313 | `b0379bc4ff99c44bddca56536cead0a650711fae7cfa0e6c45ad62320e8c789b` |
| `imx8mn-evk-rm67199.dtb` | 42313 | `bd94b00842932fc7550c86ebc66b697371f728477401f647e7827dbb795c0bea` |
| `imx8mn-evk-rm692c9.dtb` | 41909 | `dfce08dff713fda9b184bac6d0e589ba2185a3c0da96d5da23266e377e1066c5` |
| `imx8mn-evk-root.dtb` | 42352 | `58472008a6bc1a2454a58cea334c9bb8a2678d0c508cdf12c18690aa8f69d9d4` |
| `imx8mn-evk-rpmsg.dtb` | 43033 | `6f862a6d02e62a4b0959bcf3cd4d52eebb7eece27cb51663a01e847b7be42758` |
| `imx8mn-evk-usd-wifi.dtb` | 41646 | `bfbfbde5b97fd3c60e1616af36383493b079d7eefb187c881c8e273f2fe4a33c` |
| `imx8mn-evk.dtb` (the one loaded) | 41767 | `7f55170b9ae2b6a74e6ea22e72827aabdea44252d55eee5a1414630c348a53f9` |
| `mcore-demos/imx8mn_m7_DDR_hello_world.bin` | 9236 | `947859ea5d8da7d3bd80565e6bf4fe55246114d34a0d9e3ef747abe6e59c6c40` |
| `mcore-demos/imx8mn_m7_DDR_rpmsg_lite_pingpong_rtos_linux_remote.bin` | 23572 | `f60198e825348ce493e063bc158f09c17a6983bd9a89b3549774d2671c178ba7` |
| `mcore-demos/imx8mn_m7_DDR_rpmsg_lite_str_echo_rtos.bin` | 22956 | `650e25fa05fcd641d65c4be13368def2af8ea90567ad4524154846fbfc13f9a1` |
| `mcore-demos/imx8mn_m7_DDR_sai_low_power_audio.bin` | 55812 | `adcce4bcb91e11b95ee43eb57d57711015ef75e45d563329fe8597ab2aa70b22` |
| `mcore-demos/imx8mn_m7_TCM_hello_world.bin` | 6620 | `d3fbd3347191669190bd64598dca7b5d5b2975d5d61c148f5b8c34269d40e94b` |
| `mcore-demos/imx8mn_m7_TCM_rpmsg_lite_pingpong_rtos_linux_remote.bin` | 20212 | `4f78b9a8cfc988ee42ccd4ed17330bb36345703dc355eb96458193c738258f56` |
| `mcore-demos/imx8mn_m7_TCM_rpmsg_lite_str_echo_rtos.bin` | 19344 | `578193e4f858fc9e30ff0d2297e5e020af1df30cb915420802911b3be9f9d77f` |
| `mcore-demos/imx8mn_m7_TCM_sai_low_power_audio.bin` | 39992 | `a515472e0e76e83afc52d70ae8b13e67a3638babb1cd8fc7e4e28030f4ca177a` |
| `tee.bin` | 612336 | `861158353bef9380521aac6c11b9812c4248b51b56799cdcdddc65bca6fa7b62` |

The root filesystem was not hashed (it changes as Linux runs). One file of it, which the later chain boots from (section 2.2), was read on 2027-01-01; the survey has no value for it:

| File on `mmcblk2p2` | Size | Modified | sha256, 2027-01-01 |
|---|---|---|---|
| `/root/jog-display.bin` | 9724912 | 2026-12-28 12:11 UTC | `d8f6e93db67ca2c9e577b01559b835268b36d51c1d03314d317be1e8173d4a16` |

**The image.** `/etc/os-release`: `ID=fsl-imx-xwayland`, "NXP i.MX Distro with Wayland and XWayland 6.18-wrynose (wrynose)"; kernel `6.18.20-2.0.0-gb096ce610e95` (built Jun 9 2026); TF-A and U-Boot carry `lf-6.18.20-2.0.0` and `lf_v2026.04`. `/etc/version` holds only a placeholder stamp. The release is NXP's **Linux 6.18.20_2.0.0** [observe]. The image has GoPoint, containerd, gcc, python3, perl, glmark2 and the Weston demos; that fits NXP's full demo image (`imx-image-full`), not checked against a manifest. [observe]

## 4. Network and USB [observe]

- Ethernet (`eth0`, FEC): cabled, link up at 1 Gbit/s full duplex, an IPv4 address from DHCP, a default route, and both an address on the internet and a DNS name answered a ping. Wi-Fi (`mlan0`, `uap0`, `wfd0`) is down.
- USB on 2026-12-24: no USB bus was enumerated (`/sys/bus/usb/devices` was empty, `lsusb` printed nothing); the SoC's one USB controller (`ci_hdrc.0`) was a UDC with `dr_mode` `otg`, and U-Boot said "Bus usb@32e40000: Port not available. No USB controllers found". So on 2026-12-24 the KVM's USB keyboard did **not** reach the board, and the KVM gave the picture only. A shell was reached over the serial console, which needs no keyboard. *(as surveyed; the newer state follows)*
- USB on 2026-12-28: a hub was on the board's USB, with the Waveshare panel's touch controller (0483:5750) and a Stream Deck behind it (`tools/cts/log/2026-12-28-imx8mn-display-b5b51ed7/`, `README.md`). Whether the KVM's USB keyboard reaches the board in this setup was not tested. [observe]
- USB on 2026-12-29: the jog image (section 2.2) enumerated a 4-port hub (1a40:0101) with the touch controller (0483:5750, 800 x 800) and a Stream Deck (0fd9:0090) behind it (`tools/cts/log/2026-12-29-imx8mn-display-06f8cfba/`, the end of `console.txt`). NXP's Linux was not started that day, so its view of the USB was not read. [observe]
- Console login: the serial getty prints "Type 'root' to login with superuser privileges (no password will be asked)"; root logs in without a password.

## 5. What a later item may change, and how each is undone

| Change | Touches storage | How it is undone |
|---|---|---|
| Stop autoboot (any key within 2 s of "Hit any key to stop autoboot"), load our image into RAM and start it (`go`/`booti`) from the U-Boot prompt; the image comes over the network (`dhcp`/`tftp` need a server on the farm) or from a file already on the FAT partition | no (nothing is written; never `saveenv`) | a reset (`reset` at the prompt, or the mains plug when nothing answers) boots NXP's image again, because the environment is the built-in default *(as surveyed; see section 2.2)* |
| Linux `kexec` of our image from the running demo system | no | a reset *(as surveyed; see section 2.2)* |
| Add one file (our image) to the FAT partition `mmcblk2p1` | yes, one new file | delete it; then the file list and sha256 of section 3 must match again |
| Add `extlinux/extlinux.conf` or `boot.scr` on the FAT partition, so that `bootflow scan` boots our image without a key (the standalone route) | yes, new files | delete them; `bootflow scan` then finds nothing and `bsp_bootcmd` boots NXP's image as recorded in section 2.1 *(as surveyed; see section 2.2: on the later chain the scan runs only inside `linux_bootcmd`, so this route does not start without a key)* |
| A microSD card with our image and an `extlinux.conf` or `boot.scr` | no eMMC change; `boot_targets` scans `mmc1` (the SD slot) before `mmc2` | remove the card (a person; section 6) *(as surveyed; see section 2.2: on the later chain the scan runs only inside `linux_bootcmd`)* |
| `saveenv` of any variable | yes, the environment area in the user area (sectors 64..16383, hash in section 3) | `env default -a` then `saveenv` stores the default and leaves a valid CRC, which is not byte-identical to the recorded empty area; only re-writing the area restores the hash. Avoid it. *(as surveyed; see section 2.2)* |
| Re-writing the eMMC (boot partitions or the whole disk) | yes | write NXP's image again (below) |

The rows marked above rest on the surveyed chain. In particular, a reset now starts the jog image (section 2.2), and `env default -a` then `saveenv` would replace the stored environment that the later chain boots from. A `boot.scr` or `extlinux.conf` added there is not reached by a power cycle with nothing typed while the jog image loads, and `run linux_bootcmd` typed by hand takes an armed `/boot.scr` instead of booting NXP's Linux [observe: read-only session of 2026-12-30]. What is not known about that chain is in section 9.1.

**Fetching the present image again** [sources]: NXP's "Embedded Linux for i.MX Applications Processors" page (IMXLINUX) offers release Linux 6.18.20_2.0.0 with a prebuilt demo image for the i.MX 8M Nano EVK (and a separate one for the DDR3L EVK, which is the wrong one for this board). NXP's prebuilt image downloads require signing in to an NXP account and accepting its licence; this was not tried. The image is written with NXP's `uuu` over the USB serial downloader (boot switches to serial download and a USB cable from the board's USB-C port to a host: both need a person, section 6), or with `dd` from a running Linux to the eMMC's user area plus `mmcblk2boot0` for the boot image. The hashes in section 3 tell whether a re-written board matches what was there.

## 6. What needs a person at the board

1. **Boot switches**: read and report the position of the board's boot-mode switches (a photo is enough); this note has only the register words, not the switch positions.
2. **USB serial download path**: connect the board's USB-C (download/OTG) port to a farm host, so that a bricked eMMC can be re-written with `uuu` without a hand at the board; switching to serial download still needs the boot switches (or a fuse-free alternative to be found by the 'sources' item).
3. **A microSD card** (empty, 8 GiB or more) in the board's SD slot, if the plan wants a boot route that leaves the eMMC untouched (section 5).

On 2026-12-24 the KVM's keyboard could not reach the board (no USB host port in use). On 2026-12-28 a USB hub with the panel's touch controller and a Stream Deck was on the board (`tools/cts/log/2026-12-28-imx8mn-display-b5b51ed7/`); the KVM's keyboard was not tested then. On 2026-12-29 the hub and both devices were still enumerated (`tools/cts/log/2026-12-29-imx8mn-display-06f8cfba/`), and the KVM's keyboard was again not tested. It was not needed: the serial console gave the U-Boot prompt on both days, and a root shell from NXP's Linux on 2026-12-24 and 2026-12-28.

## 7. Not done here, and where it goes

- The first serial interface (probably the Cortex-M7's UART): not checked; only the second interface was leased to this session.
- The bit meanings of `SRC_SBMR2` and the boot switch table from NXP's reference manual and the EVK's user guide: the 'sources' item.
- The GPU's power domain, clocks and reset as registers: the 'sources' and 'soc-power' items.
- Display modes and the 800x800 question: the 'display-survey' item.

## 8. Boot switches, boot media and console settings [documents]

Every fact in this section is **[documents]**: read from NXP's and U-Boot's published text on 2026-12-25, **not read on this board**. Sections 1 to 7 are unchanged. The board's own state is in sections 2 and 3: it booted from eMMC boot partition 1 with `SRC_SBMR2` BOOT_MODE `0010`, and the switch positions were not seen.

Sources: *Getting Started with the i.MX 8M Nano EVK Board* (NXP document GS-8MNANOLPD4-EVK, web page; the guide for the LPDDR4 EVK, no guide for the DDR4 one turned up), NXP's 8M Nano EVK product page (8MNANOD4-EVK URL), U-Boot's `doc/board/nxp/imx8mn_evk.rst` and `arch/arm/dts/imx8mn-evk.dtsi` (v2023.10). The user guide IMX8MNEVKHUG itself was not read (NXP login); where only it would answer, the fact is listed as open.

### 8.1 Boot mode switch (SW1101)

The guide's Table 1 (section 1.6), `1` = ON, `0` = OFF, `X` = don't care. Section 1.2 of the guide says only SW1101 [1-4] are used for boot; SW1102 is `xxxxxxxxxx` in every row.

| Boot media | SW1101 D1-D10 | SW1102 |
|---|---|---|
| eMMC (uSDHC3) | `0100xxxxxx` | x |
| microSD (uSDHC2) | `1100xxxxxx` | x |
| NAND | `0010xxxxxx` | x |
| Serial download (SDP, USB) | `1000xxxxxx` | x |

QSPI is not a row of the guide's table. U-Boot's board document says "Set Boot switch to SD boot" and writes `flash.bin` to a microSD card at 32 KiB offset (`dd ... bs=1024 seek=32`); it gives no switch positions. The board's present switch positions are open (a photo; section 6).

### 8.2 Storage the EVK has

| Part | From documents | Where |
|---|---|---|
| LPDDR4 | 2 GB (the product page lists LPDDR4 x16 w/ 2 GB; the page does not mention DDR4 for the kit) | product page |
| eMMC | 5.0/5.1, "16 / 32 GB" (the page's wording; the fitted size is not settled by the text) | product page |
| QSPI NOR | 32 MB; U-Boot's device tree has it as `flexspi` with a `jedec,spi-nor` `flash@0`, 4-bit, 166 MHz | product page; `imx8mn-evk.dtsi` |
| microSD | slot on uSDHC2, 4-bit, card-detect on GPIO1_15 | `imx8mn-evk.dtsi` (`&usdhc2`) |
| eMMC bus | uSDHC3, 8-bit, non-removable | `imx8mn-evk.dtsi` (`&usdhc3`) |

The eMMC's size on this board is in section 3 [observe]; compare it with the "16 / 32 GB" above, and note that the product page text may describe the LPDDR4 kit.

### 8.3 Debug USB and console line settings

- The debug USB is the micro-B connector **J901** ("Debug UART port"); it enumerates **two** serial interfaces on the host [guide section 1.4 and 4.2].
- The lower-numbered one is the **Cortex-A53** console, the higher-numbered one the **Cortex-M7** console [guide, Tera Term and minicom sections].
- Line settings: **115200 bit/s, 8 data bits, no parity, 1 stop bit (8N1)** [guide section 4.2]; the guide names no flow control.
- U-Boot's device tree has `stdout-path = &uart2` and marks `uart2` "console" [`imx8mn-evk.dtsi`]. The i.MX 8M Nano's UART2 is the A53 console, which the board's kernel command line (`console=ttymxc1,115200`, section 2) agrees with; which of the two USB interfaces the farm's serial adapter is wired to is a farm fact, not read here, and section 1.1 says what was observed.

### 8.4 Open after this section

- The switch positions on the board, and the eMMC's size against 8.2: the board.
- Whether the guide's table holds unchanged for the DDR4 variant: IMX8MNEVKHUG, behind a login.

## 9. The facts in one place, with their sources

The facts an item that brings the board up needs, gathered from the sections above and from what later board sessions read. Each row names its source; nothing here is a result figure. The sessions' slices are the records; this note does not copy their counts.

| Fact | Value | Source |
|---|---|---|
| SoC variant | i.MX8MNano Quad rev 1.0 (`soc_id` `i.MX8MN`), four Cortex-A53 at 1200 MHz, consumer grade | section 1.1 [observe] |
| GPU identity as read on the board | ChipID 0x7000 (GC7000), ChipRevision 0x6203, ProductID 0x70003, EcoID 0x0, CustomerID 0x4 (galcore's report: "model 7000, revision 6203, product 70003, eco 0") | section 1.2 [observe]; read again by our own image after a GPUMIX power-up in the slice `tools/cts/log/2026-12-25-imx8mn-gltest-9c390ea8` (commit `73671c36d`) |
| GPU against the i.MX8MP | Mesa hwdb row `gc7000ULN_v122`; the i.MX8MP's rows are v123 (revision 0x6204, customer 0x11) and differ in four feature bits | section 1.2 [sources]; `docs/notes/imx8mn-soc-vs-imx8mp.md` |
| Memory | 2 GiB DDR4 at 3200 MT/s | section 1.1 [observe] |
| Boot media now | eMMC boot partition 1 (`SRC_SBMR2` BOOT_MODE `0010`); no SD card present | section 2 [observe] |
| Boot switch setting (SW1101) | published table: eMMC `0100`, microSD `1100`, serial download `1000`, NAND `0010` (1 = ON). The physical position on this board: **not read yet** | section 8.1 [documents: NXP GS-8MNANOLPD4-EVK Table 1; NXP MCUXpresso SDK page]; section 6 |
| Console | debug USB (micro-B J901), second interface = A53 console (`ttymxc1`, UART2), **115200 8N1, no flow control**; the farm's adapter reports the same line settings | sections 1 and 8.3; slice `tools/cts/log/2026-12-25-imx8mn-gltest-9c390ea8` README (commit `73671c36d`) |
| U-Boot as found | `2026.04-lf_v2026.04`, BL31 v2.14.1; default environment, `bootflow scan` runs before NXP's `bsp_bootcmd` | section 2; slice README above *(as surveyed; see section 2.2)* |
| The boot chain since 2026-12-28 | first U-Boot in eMMC boot partition 1, full U-Boot in boot partition 2; `bootflow scan` runs only inside the full U-Boot's `linux_bootcmd`, after `jog_boot` | section 2.2 [observe: read-only session of 2026-12-30] |
| What is on the storage | NXP i.MX Distro (Wayland, 6.18-wrynose), Linux 6.18.20-2.0.0; FAT boot partition (`mmcblk2p1`, U-Boot `mmc 2:1`) with kernel and device trees, ext4 root; partition table and sha256 of the boot files in section 3 | sections 2 and 3 [observe] *(as surveyed; see section 2.2)* |
| A boot script on the FAT partition is taken | `boot.scr` on `mmc 2:1` started our image with nothing typed; the script then removed itself and NXP's Linux booted | slice `tools/cts/log/2026-12-26-imx8mn-standalone-bf40577f` (commit `9ea22790b`); `docs/standalone-boot.md`, "NXP i.MX 8M Nano EVK" *(as surveyed; see section 2.2: on the later chain, not with nothing typed while the jog image loads)* |

### 9.1 How to restore

**What differs from the survey** (section 3, read on 2027-01-01). "Copy" means bytes, or a way to make them, that give back the recorded hash.

| Area | Against 2026-12-24 | Back to the surveyed state | Today's content, if it is lost |
|---|---|---|---|
| `mmcblk2boot0` | changed | **No byte-exact copy is known.** The user area from sector 64 still holds NXP's boot image, unchanged, and writing it to `boot0` is the way to an NXP boot image there; that it gives the recorded hash is not shown (section 3), and it was not tried. | **No copy is known**: the U-Boot built Dec 29 is not in this tree. |
| `mmcblk2boot1` | changed | Zeros over the whole 4 MiB give the recorded hash. | **No copy is known** of the U-Boot built Dec 28. |
| `mmcblk2` sector 0 | unchanged | Nothing to do. | The same. |
| `mmcblk2` sectors 64..16383 | changed, in the environment only | Zeros over the 16 KiB at byte 0x700000 (sectors 14336..14367) give the recorded hash; U-Boot then uses its default environment. | **No copy is known** of the stored environment. Section 2.2 gives its `bootcmd`, `jog_boot` and `linux_bootcmd` only, not the rest. |
| Files on `mmcblk2p1` | unchanged | Nothing to do. | NXP's image (below). |
| `/root/jog-display.bin` | not there at the survey | Delete it, together with the boot partitions and the environment that start it. | **No copy is known**: its source is not in this tree. |

The three changed areas belong to the later chain (section 2.2). Restoring any of them to the surveyed state removes a part of it that cannot be put back, so **copy `boot0`, `boot1`, the 16 KiB at 0x700000 and `jog-display.bin` off the board first**. No such copy was made on 2027-01-01, and they are not to be committed. Who installed the chain and whether it is to stay are still not known (the slice `tools/cts/log/2026-12-28-imx8mn-display-b5b51ed7/`, `README.md`); until they are, do not restore. The zero writes above are derived from the hashes; none was tried on the board.

- **Our image started from U-Boot** (`run`, `run --staged`, `loady` and `go`): nothing was written to the eMMC by the start. The image's reset (watchdog) starts the jog image, not NXP's Linux (section 2.2); `tools/board.sh imx8mn linux` brings NXP's Linux up, after a power cycle when the jog image runs.
- **Files staged on the eMMC's FAT partition** (`/yakogl/*`, `/boot.scr`): `tools/board.sh imx8mn disarm` removes them; each write prints its `UNDO:` line first. With them gone the partition is to match section 3's list again. An armed `boot.scr` is taken by `run linux_bootcmd`; the runner's `linux` verb looks for it and does not start it.
- **The eMMC re-written or broken**: NXP's prebuilt demo image (release Linux 6.18.20_2.0.0, NXP account needed) is written with `uuu` over USB serial download (SW1101 `1000` and a cable to the USB-C port, both a person's work: section 6) or with `dd` from a running Linux [section 5]. That gives back NXP's image, not the chain or the jog image, and no hash of a rewritten board has been compared with section 3.
- **U-Boot's variables**: the survey found none saved. An environment is stored now; this tree's runner never saves one. Do not run `env default -a` and `saveenv`: it replaces the stored environment and does not give back the surveyed, empty area.

To see whether anything has moved since 2027-01-01, read section 3's areas again from NXP's Linux and compare them with its newer column.

### 9.2 Not read yet

- SW1101's physical position (needs a person at the board or a photo).
- Whether the guide's switch table holds for the DDR4 variant (the user guide IMX8MNEVKHUG is behind an NXP login).
- The first serial interface (probably the Cortex-M7's console).
