<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# OK3572-C: what the board's own Linux shows of the GPU, its clocks, the display and the console

The Forlinx OK3572-C (Rockchip RK3572, Mali-G310) read on its factory Linux,
read-only, to answer the unknowns of the pre-study
(`docs/notes/pre-study-ok3572-c.md`, commit `b4bb42c21`, section 7) that need
none of our code: how far the vendor kbase shows `GPU_ID` and the feature
registers (U7, U8), the GPU's SCMI and CRU clocks, its devfreq and its power
domain idle and under a vendor GL load, the VOP and HDMI blocks against the
NanoPC-T6's VOP2 and HDMI QP sequence (U10), and the serial console at
1500000 baud. U7 and U8 stay open (the kbase of this image shows none of the
registers); the clocks show the RK3588's PVTPLL pattern; the VOP is a newer
generation than the T6's with another register map; the HDMI PHY is the T6's
IP; the console holds 1500000 baud with a root shell on it and no getty.

Date 2026-12-12, main `a499d96d`. The board is the farm resource `ok3572-c`
with its console `ok3572-c-console`, both leased for this session.

Bare hexadecimal tokens in this note are register values, addresses, clock
or phandle ids and firmware or library build identifiers; none is a commit of
this repository unless it says `repo:`.

## How it was read

| Prefix | What, at what version |
| --- | --- |
| `B:` | the board `ok3572-c`, read on 2026-12-12 over ssh as root: Forlinx's factory image, Buildroot 2025.02.7 (`/etc/os-release`), Linux 6.12.58 built 2026-06-03 (`uname -a`), the vendor kbase "Kernel DDK version g29p1-11eac0" (`dmesg`), the user-space `libmali-valhall-g310-g29p1-wayland-gbm.so` ("arm_release_ver: g29p1-11eac1"). The live device tree is `/sys/firmware/fdt`, copied off the board and decompiled with `dtc` on the host; node paths are cited as the kernel names them |
| `C:` | the board's serial console (resource `ok3572-c-console`), on the same day, at 1500000 8N1 as the farm sets it |
| `repo:` | this repository at `a499d96d`; `T6-display` is `driver/docs/nanopc-t6-display.md` |
| `PS:` | the pre-study, `docs/notes/pre-study-ok3572-c.md` at `b4bb42c21` |

What was done on the board, all of it read-only:

- `cat` of files under `/sys/class/misc/mali0/device/`,
  `/sys/kernel/debug/mali0/`, `/sys/kernel/debug/clk/`,
  `/sys/kernel/debug/pm_genpd/`, `/sys/class/devfreq/2d000000.gpu/`,
  `/sys/class/regulator/regulator.20/`, `/sys/kernel/debug/dri/0/`,
  `/sys/class/drm/`, `/proc`; `dmesg`; `ps`. debugfs was already mounted.
- One GL load: Forlinx's `glmark2-es2-wayland` (shipped in `/usr/bin`) as a
  normal client of the running weston, `-b build:duration=35` under
  `timeout 40`, its output in a scratch file under `/tmp` that was removed
  afterwards. Its score is not recorded here.
- One carriage return typed on the console, no login.

Not done: no reboot, no module loaded or unloaded, no sysfs or debugfs knob
written, no `/dev/mem`, no ioctl of our own on `/dev/mali0`, no write to the
eMMC or the U-Boot environment, weston and the other services left running.

Two debugfs files were opened that are not plain views, and one was left
alone on purpose:

- `B: /sys/kernel/debug/mali0/csf_fault` blocks on read: it waits for the
  next CSF fault. kbase logs "debug csf fault file open" and "... close"
  (`B: dmesg`). The read was stopped and the reader killed after about
  2.5 minutes; with it closed kbase is back to having no fault reader.
  A later session should not read it.
- `B: /sys/kernel/debug/dw-hdmi0/ctrl` and `status` (the HDMI controller's
  vendor views) were **not** read: the HDMI output is disconnected and its
  video port is in standby, and the T6 measured a synchronous external abort
  on this controller family when registers that need the video clock are
  touched without it (`repo: T6-display` section 2 (c)). Recovery of a
  board that does not return is a power cycle through `ok3572-c-kvm-power`
  by the session holding it (see B1 below).
- The files that write or trigger something (`reset`,
  `scheduling_timer_kick`, `fw_core_dump`, `tlstream`, `regs_write`,
  `color_bar`, `regs_history_enabled`) were not opened.

## U7: the `GPU_ID` register

Not shown by this kbase. What it shows, all agreeing with the pre-study:

| Source | What it says |
| --- | --- |
| `B: /sys/class/misc/mali0/device/gpuinfo` | `Mali-G310 1 cores r1p0 0x0A0C0B04` (the packed product number, one byte per field: arch 10, 12, 11, product 4; `PS:` section 4.1) |
| `B: dmesg` (probe) | "GPU identified as 0x4 arch 10.12.11 r1p0 status 0"; "Register LUT 000a0a00 initialized for GPU arch 0x000a0c0b" |
| `B: dmesg` (firmware) | "use 'driver built-in firmware' directly", "Loading Mali firmware 0x1050000", "Mali firmware git_sha: 365922c1f829b985a2a45f88117e9e0467f42cd1" |

Why the register itself is not shown: no file under
`/sys/class/misc/mali0/device/` or `/sys/kernel/debug/mali0/` prints a raw
register (the listing of both directories, `B:`). The one register view,
`B: /sys/kernel/debug/mali0/regs_history`, answers "The register access
history is disabled" (`regs_history_enabled` reads `N`); turning it on is a
debugfs write and was not done. kbase hands the raw values to its clients
through its properties ioctl, which only a client of `/dev/mali0` reads.

So the prediction stands as it was: `0xACB4100x` (arch 10, minor 12,
revision 11, product 4, version r1p0), the status nibble not known. kbase's
"status 0" is not the register's nibble (on the iMX95 kbase printed status 0
while the register read 1, `PS:` section 4.1). U7 still waits for B3.

## U8: `CORE_FEATURES` and the other feature registers

| Register | Value | Path, or why not shown |
| --- | --- | --- |
| `CORE_FEATURES` (Mesa's variant) | **not shown** | no sysfs or debugfs file prints it; the Mesa variant stays unmeasured, and the "G310V2 = variant 1" guess (`PS:` section 4.4) is neither confirmed nor refuted. The user-space library names the GPU only "Mali-G310" (`GL_RENDERER`, glmark2's output, `B:`) |
| `L2_FEATURES` | not shown | as above; `B: dmesg` "Large page allocation set to false after hardware feature check" says kbase read a feature that refused large pages, not which |
| `TILER_FEATURES` | not shown | as above |
| `MMU_FEATURES` | not shown | as above |
| `COHERENCY_FEATURES` | not shown | as above; the node still has no `dma-coherent` (`B: /soc/gpu@2d000000`), so panthor's choice would be `COHERENCY_NONE` whatever the register says (`PS:` section 1.2) |
| `SHADER_PRESENT` | `0x1` (inference) | `B: /sys/class/misc/mali0/device/core_mask`: "Current debug core mask : 0x1", "Current desired core mask : 0x1", "Current in use core mask : 0x1", "Available core mask : 0x1"; kbase builds the available mask from the present shader cores, so the register is `0x1` unless kbase masks cores off, which nothing here says |
| `AS_PRESENT` | `0xff` (inference) | `B: /sys/kernel/debug/mali0/address_spaces/` holds `as0` to `as7`, one per address space kbase uses |

Other kbase state read at the same time (`B: /sys/class/misc/mali0/device/`
and `B: /sys/kernel/debug/mali0/`): `power_policy` `[coarse_demand]
always_on`; `pm_poweroff` `400000 2 0`; `idle_hysteresis_time` `10000`;
`mcu_shader_pwroff_timeout` `800`; `csg_scheduling_period` `100`;
`dvfs_period` `100`; `firmware_config/Log verbosity` cur 0 (min 0, max 3);
`firmware_config/WA_CFG0` cur 0; `quirks_gpu`, `quirks_mmu`, `quirks_sc`,
`quirks_tiler` all 0; `eviction_timeout_ms` 4000; `protected_debug_mode` 0;
`scheduler_state` `SUSPENDED` while idle. One kbase context exists while
idle, `ctx/697_0`, which is weston's (pid 697, `B: ps`); a second,
`ctx/2421_1`, appeared under the GL load.

U8 still waits for B3 (our image reads the registers) or for a client of
`/dev/mali0` that asks kbase for its properties (see the report of this
item, not proposed here).

## The GPU's clocks and power domain, idle and under load

Read from `B: /sys/kernel/debug/clk/<name>/clk_rate`, `clk_enable_count`,
`clk_prepare_count`, `clk_parent` (the same values as
`B: /sys/kernel/debug/clk/clk_summary`); `B: /sys/class/devfreq/2d000000.gpu/`;
`B: /sys/kernel/debug/pm_genpd/gpu/` and `pm_genpd_summary`;
`B: /sys/class/misc/mali0/device/power/runtime_status` and `utilisation`;
`B: /sys/class/regulator/regulator.20/microvolts`. The load reads were
taken 5, 15 and 25 s into the glmark2 run (all three the same but the
load figure), the "after" read 2 s after it ended.

| Value | Idle | Under the GL load | After the load |
| --- | --- | --- | --- |
| `scmi_clk_gpu` rate (enable / prepare) | 200 MHz (0 / 1) | **1050 MHz** (1 / 1) | 200 MHz (0 / 1) |
| `clk_gpu_src` rate, parent (enable / prepare) | 166.67 MHz, `cpll` (0 / 3) | 166.67 MHz, `cpll` (3 / 3) | 166.67 MHz (0 / 3) |
| `clk_gpu`, `clk_gpu_coregroup`, `clk_gpu_stacks` (each from `clk_gpu_src`) | 166.67 MHz (0 / 2 each) | 166.67 MHz (1 / 2 each) | 166.67 MHz (0 / 2 each) |
| `pclk_gpu_root` (from `clk_cpll_div10`) | 100 MHz (0 / 0) | 100 MHz (0 / 0) | 100 MHz (0 / 0) |
| devfreq `cur_freq` / `target_freq` | 300 MHz / 300 MHz | 1050 MHz / 1050 MHz | 300 MHz |
| devfreq `load` | `0@300000000Hz` | `83@`, `78@`, `71@1050000000Hz` | `0@300000000Hz` |
| genpd `gpu` `current_state` | `off-0` | `on` (`pm_genpd_summary` performance column 1050000000) | `off-0` |
| runtime PM of `2d000000.gpu` | `suspended` | `active` | `suspended` |
| `vdd_gpu_s0` (regulator.20) | 712500 µV | **787500 µV** | 712500 µV |
| kbase `utilisation` | 0 | 85-87 | 0 |
| kbase `scheduler_state` | `SUSPENDED` | `INACTIVE` | `SUSPENDED` |
| core mask in use | `0x1` | `0x1` | `0x1` |

What this says:

- **The SCMI clock is the GPU's clock; the CRU's GPU clocks stay put.**
  `scmi_clk_gpu` (flag `CLK_GET_RATE_NOCACHE`, no parent in Linux's tree)
  went from 200 MHz to 1050 MHz and back while `clk_gpu_src` and its three
  children stayed at 166.67 MHz (`cpll` 1000 MHz divided by 6). The CRU
  gates were enabled under load (enable counts 1-3) but not re-rated. This
  is the RK3588's form: the SCMI clock runs the GPU from its PVTPLL behind
  the CRU's back (`PS:` section 1.2; `repo: driver/rust/src/soc/rk3588.rs`
  `:125-140`). That the RK3572 does the same is now stronger than an
  inference from the OPP table, but the PVTPLL itself is not visible in
  `clk_summary` (no `pvtpll` clock, `B: clk_summary`).
- `clk_gpu_src` can take `gpll cpll aupll spll bpll_dummy`
  (`B: /sys/kernel/debug/clk/clk_gpu_src/clk_possible_parents`); the
  pre-study saw it at 250 MHz in an earlier boot and it reads 166.67 MHz in
  this one, so the CRU rate is not fixed either.
- **devfreq jumps straight to the top OPP.** `trans_stat` after the run:
  one transition 300 MHz → 1050 MHz and one back, 35188 ms at 1050 MHz;
  none of the seven OPPs between was used. Governor `simple_ondemand`
  (others offered: `rknpu3_ondemand userspace powersave performance`),
  `polling_interval` 100, `min_freq` 300 MHz, `max_freq` 1050 MHz,
  `available_frequencies` 1050, 1000, 900, 800, 700, 600, 500, 400 and
  300 MHz (`B: /sys/class/devfreq/2d000000.gpu/`).
- **The voltage is the leakage-binned OPP.** 787500 µV at 1050 MHz is
  `opp-microvolt-L5` of `opp-1050000000` (`0xc042c`;
  `B: /soc/gpu-opp-table`), and kbase logged "pvtm-volt-sel=5" at probe
  (`B: dmesg`); the unbinned `opp-microvolt` is 850000 µV. A Zephyr image
  that runs the GPU above 900 MHz must take the voltage from this board's
  bin, not the table's first column.
- **The power domain follows the GPU's use.** Domain `gpu` (PMU domain 1)
  is `off-0` whenever kbase is idle and `on` while a client renders;
  `B: /sys/kernel/debug/pm_genpd/gpu/idle_states` "S0 ... Usage 4" before the
  load (four power-offs since boot). The domain has no sub-domains and one
  device, `2d000000.gpu` (`B: .../pm_genpd/gpu/sub_domains`, `devices`).
  kbase logged "kbase_ipa_ctrl_rate_change_worker: GPU frequency cannot
  change while GPU is off" as the load ended (`B: dmesg`, also seen on
  `C:`).

## U10: the RK3572's VOP and HDMI against the T6's VOP2 and HDMI QP

### What the board has

From `B:` the live device tree, `B: /sys/kernel/debug/dri/0/summary` and
`regs`, `B: /sys/kernel/debug/clk/`, `B: /sys/kernel/debug/pm_genpd/` and
`B: /sys/class/drm/`:

| Block | Facts |
| --- | --- |
| VOP (`/soc/vop@27500000`) | `compatible = "rockchip,rk3572-vop"`, bound by `rockchip-vop2` (`B: dmesg`). `reg`: `regs` 0x27500000 + 0x3c00, `gamma_lut` 0x27505000 + 0x1000, `acm_regs` 0x27506400 + 0x800, `sharp_regs` 0x27506c00 + 0x300. Interrupts SPI 329 `vop-sys`, 328 `vop-vp0`, 327 `vop-vp1`. Clocks `aclk_vop`, `hclk_vop`, `dclk_vp0`, `dclk_vp1`, `dclk_src_vp0`, `dclk_src_vp1`; resets `dclk_vp0`, `dclk_vp1`; `power-domains` = PMU domain 13; `rockchip,ioc-grf` = `syscon@26072000` (`rockchip,rk3572-ioc-grf`); `iommus` = `/soc/iommu@27507e00` |
| Video ports | two. VP0 → HDMI (`ports/port@0/endpoint@2` to the HDMI's `port@0/endpoint@0`, both `okay`); VP1 → DSI (`port@1/endpoint@1` to the DSI's `port@0/endpoint@1`). The T6 also has HDMI0 on VP0 (`repo: T6-display` section 1) |
| VOP version | `VERSION_INFO` (offset 0x004) reads **`0x50209372`** (`B: /sys/kernel/debug/dri/0/regs`, the `SYS` block). The T6's VOP2 reads VOP2_VERSION(0x40, 0x17, 0x6786) = `0x40176786` (`repo: T6-display` section 1) |
| VOP register blocks | as the vendor driver's dump names them (`B: .../dri/0/regs`): `SYS` 0x000, `SYS0` 0x100, `SYS1` 0x200, `INFACE_CTRL` 0x300, `WB_CTRL` 0x400, `OVL_VP0` 0x600, `OVL_VP1` 0x700, `VP0` 0xc00, `VP1` 0xd00, `Cluster0` 0x1000, `Cluster1` 0x1200, `Esmart0` 0x1800, `Esmart1` 0x1a00, `MSMART0` 0x1c00, `MSMART1` 0x1e00, `HDR` 0x2000, `CURSOR0` 0x3800, `CURSOR1` 0x3900, `ACM` 0x6400, `SHARP` 0x6c00 |
| What runs | VP1 active on DSI-1 at "1024x600p56", `dclk[45000 kHz] real_dclk[44000 kHz] aclk[702000 kHz]`, window `Esmart1-win0` `XR24`, pitch 4096, buffer at 0xfe1ac000 (`B: .../dri/0/summary`); VP0 `DISABLED`. `VP0` +0x00 reads `0x8020000f` (bit 31 set), `VP1` +0x00 reads `0x00210000` (bit 31 clear) (`B: .../dri/0/regs`). `video_port0/calculated_dclk_rate` 0, `video_port1/calculated_dclk_rate` 44035200, both `calculated_aclk_rate` 702147600 (`B: /sys/kernel/debug/dri/0/video_port*/`) |
| Esmart1's words (2026-12-12; on 2026-12-13 Esmart0 shows the same words at VP0, see "With a sink on HDMI") | +0x10 `0x00400001`, +0x14 `0xfe1ac000`, +0x1c `0x00000400` (`B: .../dri/0/regs`): region enable bit 0 set, format field 0, the address is the buffer of the summary, the stride is 1024 words = pitch 4096 |
| VOP IOMMU | `/soc/iommu@27507e00`, `rockchip,iommu-v2`, two register sets 0x27507e00 and 0x27507f00 (+0x100 each), clocks `aclk_vop`, `hclk_vop` |
| HDMI controller (`/soc/hdmi@27680000`) | `compatible = "rockchip,rk3572-dw-hdmi"`, bound by `dwhdmi-rockchip`, with `dw-hdmi-qp-hdcp` probing beside it (`B: dmesg`). `reg`: 0x27680000 + 0x10000 and 0x27690000 + 0x10000. Interrupts SPI 220 `avp`, 221 `cec`, 222 `earc`, 223 `main`, 224 `hpd`. Clocks `pclk`, `hpd`, `earc`, `hdmitx_ref`, `aud`, `dclk_vp0`, `dclk_vp1`, `hclk_vo1`, `link_clk` (the PHY); resets `ref`, `hdp`; `power-domains` = PMU domain 11; `rockchip,grf` = `syscon@26010000` (`rockchip,rk3572-sys-grf`), `rockchip,vo0_grf` = `syscon@26022000` (`rockchip,rk3572-vo-grf`); `phys` = the HDPTX PHY |
| HDMI PHY (`/soc/hdmiphy@2c310000`) | `compatible = "rockchip,rk3572-hdptx-phy-hdmi", "rockchip,rk3588-hdptx-phy-hdmi"`; `reg` 0x2c310000 + 0x2000; clocks `ref`, `apb`; resets `apb`, `init`, `cmn`, `lane`; `rockchip,grf` = `syscon@26060000` (`rockchip,rk3572-hdptxphy-grf`); no power domain; clock output `clk_hdmiphy_pixel0`. `B: dmesg` "hdptx phy init success" |
| Connectors | on 2026-12-12 (no sink): `card0-DSI-1` connected, enabled, mode 1024x600; `card0-HDMI-A-1` disconnected, disabled, no modes; `card0-Writeback-1` (`B: /sys/class/drm/card0-*/status`, `enabled`, `modes`). With the NanoKVM as sink on 2026-12-13, `card0-HDMI-A-1` is connected, enabled, 21 mode lines led by 1920x1080 (`H: .../status`, `enabled`, `modes`; see "With a sink on HDMI") |
| Power domains | the VOP in genpd `vop_pre` (PMU domain 13); the HDMI controller and the DSI host in genpd `vo` (domain 11); both are children of genpd `vop` (domain 12), whose third child is `nvm0` (domain 2). All four `on` (`B: /sys/kernel/debug/pm_genpd/pm_genpd_summary`; the tree from `B:` the power controller's children `power-domain@12` { `@13`, `@11`, `@2` }) |
| Display clocks (rate, parent) | `aclk_vop_root` 702 MHz from `spll`; `aclk_vop` 702 MHz; `hclk_vop_root`/`hclk_vop` 198 MHz from `clk_gpll_div6`; `pclk_vop_root` 100 MHz from `clk_cpll_div10`; `dclk_vp0` 594 MHz from `dclk_vp0_src` (`gpll`), enable 0; `dclk_vp1` 44 MHz from `dclk_vp1_src` (`gpll`), enable 1. Both `dclk_vp0` and `dclk_vp1` can take `clk_hdmiphy_pixel0` as parent; `clk_hdmiphy_pixel0` 0 Hz, its parent `clk_vosubsys_ref`. HDMI: `pclk_hdmitx0` 148.5 MHz (from `pclk_vo_root`), `clk_hdmitx0_ref` 396 MHz (from `aclk_vo_root`), `clk_hdmitx0_earc` 100 MHz (`cpll`), `clk_hdmitxhpd` 24 MHz (`xin24m`), and two bridge clocks the T6 has no counterpart for: `pclk_apb2asb_hdmitx` / `sclk_apb2asb_hdmitx` and `pclk_apb2asb_mipi_hdmi_subvo` / `sclk_apb2asb_mipi_hdmi_subvo` (594 MHz); PHY `pclk_hdptxphy` 100 MHz, prepared, not enabled (`B: /sys/kernel/debug/clk/<name>/`) |

The SoC's other nodes give the family: besides `rk3572` compatibles, the
fallbacks name the RK3576 (mailbox, dwc3, dw-mshc, canfd, pdm, ufs,
dwcmshc) and, for the HDMI PHY and the saradc only, the RK3588 (`B:` the
live device tree, the `compatible` strings).

### Step by step against the T6

The T6's cold chain (`repo: T6-display` section 2 (c) and section 1):

| T6 step | On the RK3572 | Board path of the fact |
| --- | --- | --- |
| Power PD_VOP (24) and PD_VO1 (26), two top-level domains, through the PMU at its RK3588 offsets, then the QoS restore | **other values**: the VOP is in domain 13 and the HDMI in domain 11, both children of domain 12 (which also holds `nvm0`); the parent must be up first. The PMU register offsets and bits of these domains are not shown by Linux (the pre-study's U3 for the GPU's domain, the same here) | `B: pm_genpd_summary`; `B: /soc/.../power-controller` (`rockchip,rk3572-power-controller`) |
| The VOP's bus clocks on, ACLK_VOP at 500 MHz | **other values**: `aclk_vop_root` at 702 MHz from `spll` (the node's `rockchip,aclk-normal-mode-rates` is 500 MHz, `reset-mode` 594 MHz, `advanced-mode` 702 MHz; the vendor driver logged "Unsupported VOP aclk dvfs"). The CRU offsets are not shown | `B: /sys/kernel/debug/clk/aclk_vop_root/`; `B: /soc/vop@27500000`; `B: dmesg` |
| HDMI clocks: PCLK_HDMITX0, EARC, REF, HDP, HCLK_VO1 | **applies in kind, other values**: the same roles by name (`pclk`, `earc`, `hdmitx_ref`, `hpd`, `hclk_vo1`), plus the two `apb2asb` bridge clock pairs that the T6 has not; `TIMER_BASE_CONFIG0` on the T6 is the reference clock in Hz (428571429); here `clk_hdmitx0_ref` is 396 MHz, so the word would differ if the controller is the same (inference) | `B: /soc/hdmi@27680000`; `B: /sys/kernel/debug/clk/` |
| GRF bits (sys_grf SOC_CON7, SOC_CON2, SOC_STATUS1 for HPD; vo1_grf CON3, CON9; vop_grf CON2) | **other values, unknown**: the HDMI node names `rk3572-sys-grf` and `rk3572-vo-grf`, the VOP the `rk3572-ioc-grf`, the DSI the `rk3572-vop-grf`, the PHY the `rk3572-hdptxphy-grf`; which bits is not shown (and still not shown with a sink: the board's debugfs has no regmap for any of these syscons, `H: /sys/kernel/debug/regmap/`). The HPD has its own interrupt (SPI 224) and clock (`clk_hdmitxhpd`), as on the T6 | `B: /soc/hdmi@27680000`, `/soc/vop@27500000`, `/soc/dsi@276d0000`, `/soc/hdmiphy@2c310000` and the `syscon@` nodes they name |
| HDPTX PHY bring-up (resets, init tables, ROPLL, lock polls) | **applies as is by the tree's own word**: the PHY node lists `rockchip,rk3588-hdptx-phy-hdmi` as its fallback, has the T6's register window size (0x2000), no power domain, and the same four resets by name; Linux's driver brought it up ("hdptx phy init success"). Its GRF is another block (`rk3572-hdptxphy-grf`), whose offsets inside are not shown. The T6 took the init values from a dump of a running PHY; here the HDMI was disconnected and the PHY idle (`clk_hdmiphy_pixel0` 0 Hz) on 2026-12-12; with the sink on 2026-12-13 the PHY runs at 148.5 MHz and its 436 registers were read (`H: .../regmap/2c310000.hdmiphy-hdptx-combphy/registers`, see "With a sink on HDMI") | `B: /soc/hdmiphy@2c310000`; `B: dmesg`; `B: /sys/kernel/debug/clk/clk_hdmiphy_pixel0/` |
| DCLK_VOP0 moved onto the PHY's pixel clock | **applies in kind**: `dclk_vp0` (and `dclk_vp1`) can take `clk_hdmiphy_pixel0`; on 2026-12-12 `dclk_vp0` ran from `gpll` because VP0 was off; with the sink on 2026-12-13 Linux has moved it: `dclk_vp0` parent `clk_hdmiphy_pixel0`, 148.5 MHz (`H: /sys/kernel/debug/clk/dclk_vp0/`). The mux's CRU word is still not shown | `B: /sys/kernel/debug/clk/dclk_vp0/clk_possible_parents` |
| Bind the controller (interrupt masks, timer, I2C master) | **applies in kind, read with a sink**: the controller's family is the QP one by its driver's companion `dw-hdmi-qp-hdcp` and the same five interrupt names; its window is two 64 KiB ranges where the T6 has one 128 KiB range (the same span). `TIMER_BASE_CONFIG0` (0x80) reads 396000000, `clk_hdmitx0_ref`'s rate, as inferred above; the register map below 0x100 and at 0x800 to 0xa00 is the vendor view's (`H: /sys/kernel/debug/dw-hdmi0/ctrl`, see "With a sink on HDMI") | `B: /soc/hdmi@27680000`; `B: dmesg` |
| Program VP0 and start it (`DSP_IF_EN` 0x028 HDMI mux, `DSP_IF_CTRL` 0x02c, `OVL_*` 0x600-0x6e0, VP timing at 0xc00 + …, `REG_CFG_DONE` 0x000, `DSP_CTRL` STANDBY bit 31) | **other values**: the VOP is a newer generation (version major 0x50 against the T6's 0x40) with another system map: per-VP `SYS0`/`SYS1` blocks, the output interface in its own `INFACE_CTRL` block at 0x300, and one overlay block per VP (`OVL_VP0` 0x600, `OVL_VP1` 0x700). What matches: VP0 and VP1 at 0xc00 and 0xd00, and `DSP_CTRL` bit 31 reading as STANDBY (set on the stopped VP0, clear on the running VP1). The T6's `DSP_IF_EN` and overlay words do not apply as is | `B: /sys/kernel/debug/dri/0/regs` |
| Show a linear XRGB8888 buffer in Esmart0 (`REGION0_CTRL` +0x10 enable bit 0 / format 5:1, `YRGB_MST` +0x14, `VIR` +0x1c in words) | **applies as is** for the window words read: Esmart windows at 0x1800 and 0x1a00, and Linux's running Esmart1 has enable bit 0 set and format 0 at +0x10, the buffer address at +0x14 and the stride in words at +0x1c, the T6's layout. The RK3572 has two Esmart and two Cluster windows (the T6 four each), and `MSMART` windows the T6 has not | `B: /sys/kernel/debug/dri/0/regs`, `summary` |
| The VOP's IOMMU left in bypass | **applies as is in place**: `vop_mmu` at VOP base + 0x7e00 and + 0x7f00, the T6's offsets; compatible `rockchip,iommu-v2` (the T6's compatible is not in `T6-display`). The bypass words are Linux's `rockchip-iommu` ones on the T6; that they are the same here is an inference from the compatible | `B: /soc/iommu@27507e00` |
| Enable the controller after VP0 starts, checking `CMU_STATUS` | **answered for the running link**: `CMU_STATUS` (0xb0) reads `0x00000255`, bit 1 `IPI_CLK_OFF` and bit 3 `VIDQPCLK_OFF` both 0, the T6's "video clock runs" reading. The enable order of the vendor driver is not shown by a read | `H: /sys/kernel/debug/dw-hdmi0/ctrl` |

So U10's answer: the PHY is the T6's IP and its sequence carries over; the
window words carry over; the VOP's system, interface and overlay words, the
power-domain tree, the GRF bits and the clock tree do not, and need the
RK3572's own map (Rockchip's `develop-6.12` VOP2 and HDMI sources for the
RK3572, which the pre-study names but did not read). The HDMI output is captured since 2026-12-13
(the NanoKVM `ok3572-c-kvm`, next section): it shows weston's desktop.

### With a sink on HDMI

`H:` is a second session on the same board, 2026-12-13, under the same
running Linux (uptime 43 min at the reads, no reboot), with the NanoKVM
(resource `ok3572-c-kvm`) as the HDMI sink, read-only as in "How it was
read" (ssh as root; debugfs and sysfs `cat` only; no file written on the
board, no module, no knob). The sink was attached from boot, so the kernel
set its mode itself; no hotplug was made, so no second mode was seen. Where
this section and an earlier row differ, this section is the later reading.

What the screenshots showed (1920x1080 JPEGs, not committed): two taken
about two minutes apart, both the same picture, weston's desktop background
(a grey floral tile pattern with no panel, window or cursor) filling the
frame between two black bars of 38 px at the left and right edge. The
bars match the VOP's window: `dst: pos[38, 0] rect[1844 x 1080]` for the
1024x600 DSI-sized buffer scaled to the HDMI mode, i.e. weston renders for
the 1024x600 DSI panel and the VOP scales it (`H: .../dri/0/summary`).

| Fact | Value | Source |
| --- | --- | --- |
| HDMI connector | `status` connected, `enabled` enabled; 21 mode lines: 1920x1080 (four refresh variants), 1920x1080i, 1280x1024 x2, 1280x720 x4, 1024x768 x2, 800x600 x2, 640x480 x4, 720x400 | `H: /sys/class/drm/card0-HDMI-A-1/` |
| Running mode | VP0 `ACTIVE` on `HDMI-A-1` / `TMDS-229`, 1920x1080p60, `dclk[148500 kHz] real_dclk[148500 kHz] aclk[702000 kHz]`, bus format RGB888_1X24, BT.709, full range; H 1920 2008 2052 2200, V 1080 1084 1089 1125; window `Esmart0-win0` `XR24`, src 1024x600, dst 1844x1080 at x=38, pitch 4096; VP1 unchanged on DSI-1 (1024x600p56) | `H: /sys/kernel/debug/dri/0/summary` |
| `calculated_dclk_rate` | video_port0 148539600 | `H: /sys/kernel/debug/dri/0/video_port0/` |
| Controller state | PHY enabled, mode HDMI, pixel clock and TMDS clock 148500000 Hz, RGB 8 bit, BT.709, ALLM 0 | `H: /sys/kernel/debug/dw-hdmi0/status` |
| Controller registers | the vendor view is a dump at 0x000..0xb60: `0x00` `48515458 30313030 6c753030 11e0d501` (ASCII id words, not decoded further), `TIMER_BASE_CONFIG0` 0x80 `179a7b00` = 396000000, `CMU_STATUS` 0xb0 `00000255`; at 0x880 the video timing `002c0058 01180094 08980780` and `00050004 002d0024 04650438` (htotal 0x898 = 2200, hactive 0x780 = 1920, vtotal 0x465 = 1125, vactive 0x438 = 1080) | `H: /sys/kernel/debug/dw-hdmi0/ctrl` |
| VOP, VP0 | `VP0` +0x00 `0026000f` (bit 31 clear: out of standby; on 2026-12-12 it read `8020000f`), +0x08 `00420100`; timing words +0x40 `00000010`, +0x48 `0898002c`, +0x4c `00c00840`, +0x50 `04650005`, +0x54 `00290461`; `INFACE_CTRL` 0x300 `80100007`, 0x304 `80100033`, 0x308 `80000000`; `OVL_VP0` 0x600 `10000006`; `Esmart0` +0x10 `00400001`, +0x14 `fe1b4000`, +0x1c `00000400`, the T6's window words again | `H: /sys/kernel/debug/dri/0/regs` |
| Clock mux | `dclk_vp0` 148.5 MHz, parent `clk_hdmiphy_pixel0` (possible parents `dclk_vp0_src`, `clk_hdmiphy_pixel0`), enable count 2; `dclk_vp0_src` 594 MHz from `gpll`, enable count 0; `clk_hdmiphy_pixel0` 148.5 MHz, enable count 2 (users `link_clk` of the HDMI controller and the `dclk_vp0` of the HDMI and the VOP); `dclk_vp1` still from `dclk_vp1_src`, 44 MHz | `H: /sys/kernel/debug/clk/` |
| HDMI clocks | `pclk_hdmitx0` 148.5 MHz, `clk_hdmitx0_ref` 396 MHz, `clk_hdmitx0_earc` 100 MHz, `clk_hdmitxhpd` 24 MHz, `pclk_hdptxphy` 100 MHz (now enabled, enable count 1; was prepared only without a sink), `pclk_apb2asb_hdmitx` 100 MHz, `sclk_apb2asb_hdmitx` 594 MHz, all enable count 1. No clock named `hclk_vo1` exists in the clock debugfs | `H: /sys/kernel/debug/clk/` |
| Power domains | unchanged: `vo` (HDMI, DSI), `vop_pre` (VOP), `vop`, `nvm0` on; HDMI and DSI devices `active` | `H: /sys/kernel/debug/pm_genpd/pm_genpd_summary` |
| `dmesg` | the same lines as without a sink: "hdptx phy init success" at 2.57 s, "registered ddc I2C bus driver" and "bound 27680000.hdmi" at 2.61 s, `dw_hdcp_qp_hdcp_probe success`, then the `rockchip-hdmi` sound card input. No hotplug or EDID line | `H: dmesg` |
| HDPTX PHY registers | readable through the regmap `2c310000.hdmiphy-hdptx-combphy`, ranges 0x000-0x29c, 0x400-0x4a4, 0x800-0x8a4, 0xc00-0xcb4, 0x1000-0x10b4, 0x1400-0x14b4, 0x1800-0x18b4, 436 words; e.g. 0x000 `04`, 0x008 `30`, 0x028 `83`, 0x030 `20`, 0x034 `b8`, 0x038 and 0x03c `0f`, 0x048 `26`, 0x070 `01`, 0x074 `64`, 0x078 `14`, 0x088 `11`, 0x094 `53`, 0x0c4 `30`, 0x0c8 `0b`, 0x150 `7d`, 0x154 `7b`, 0x164 `11`, 0x168 `30`, 0x16c `33`. Whether they equal the T6's init tables is not compared here | `H: /sys/kernel/debug/regmap/2c310000.hdmiphy-hdptx-combphy/registers` |

Open points answered by this session: the connector's modes; the
controller's registers and `CMU_STATUS` with a running link; a dump of the
running PHY; the `dclk_vp0` mux onto `clk_hdmiphy_pixel0`; the HDMI clock
tree with the link up; the VP0 running words; a screenshot of the HDMI
output.

Still open: the GRF bits (`sys_grf`, `vo_grf`, `ioc-grf`, `hdptxphy-grf`;
no regmap or debugfs view of them exists, and `/dev/mem` is out of the
method); the CRU and PMU offsets and bits behind the clocks and domains;
the HPD level register; a comparison of the PHY words against the T6's init
tables; the controller's enable order and what a hotplug does (the sink was
there from boot). One read hung and was cancelled: `cat` of
`/sys/kernel/debug/regmap/27680000.hdmi/registers` (with `ls` and `grep`
in one command; the `ssh` returned nothing in 120 s). The board stayed up
and answered afterwards. A later session should use the `dw-hdmi0/ctrl`
view for the controller instead.

## The console at 1500000 baud

`C:` the line is set by the farm to 1500000 8N1 (RFC 2217, status
"connected", no line errors). One carriage return was answered at once by
`\r\nroot@ok3572-buildroot:/# `, clean text. During the GL load the console
showed, unprompted and clean, weston's "[12:28:33.329] seeing the first app"
and the kernel's "[ 1672.957559] mali 2d000000.gpu:
kbase_ipa_ctrl_rate_change_worker: GPU frequency cannot change while GPU is
off".

Over ssh:

- `B: /proc/cmdline`: `console=ttyFIQ0` with an `earlycon=uart8250,mmio32,…`
  on UART0; `B: /proc/consoles`: `ttyFIQ0 -W- (EC a)` (enabled, the
  console), and `ramoops-1`. `/dev/ttyFIQ0` is char 253:0; there is no
  `/dev/ttyS0` (`B: ls -l /dev`).
- `B: /proc/sys/kernel/printk`: `7 4 1 7`, so every kernel message below
  debug reaches the console.
- **No getty runs on the console.** `B: /etc/inittab` respawns `-/bin/sh` on
  the console (`::respawn:-/bin/sh`); the `getty -L ttyS0 115200` line is
  commented out. The processes with the console as standard input are
  `init`, `weston` (pid 697) and that `-/bin/sh` (`B: /proc/<pid>/fd/0`).
  So the console is a root shell without a login prompt, as the resource's
  description says; nobody logged in, and nothing was typed but the one
  carriage return.
- **The image has a getty and a login program.** `B: command -v`: busybox
  at `/usr/bin/busybox` (applets `getty`, `login`, `sulogin`), `getty` at
  `/usr/sbin/getty` and `login` at `/usr/bin/login`. So a login prompt
  can be shown on the console by starting `getty -L 1500000 ttyFIQ0 vt100`
  once by hand (no unit, no file edited).
- **A login prompt was seen at 1500000 baud, from a temporary getty.** With
  the root shell on the console (one carriage return answered by
  the root shell prompt `# `), over ssh `setsid /usr/sbin/getty -L 1500000
  ttyFIQ0 vt100 &` was run (`B: /usr/sbin/getty`). Within two seconds the
  console showed, clean at 1500000 8N1 (`C:`), `Welcome to Forlinx OK3572
  Board` and then `ok3572-buildroot login: `. Nothing was typed at the
  prompt. The getty (one process, parent init, tty ttyFIQ0) was temporary:
  it was killed over ssh by `pkill -f`, which also ended that ssh session
  (exit 255, harmless); `ps -ef` then showed no getty, and one carriage
  return on the console was answered by the root shell prompt `# `, the
  original `-/bin/sh` back. No reboot, no file written on the board, no
  unit enabled, no module loaded.

## B1: U-Boot's prompt

Run on 2026-12-14 with `BOARD_UART=file:<path> tools/board.sh ok3572-c reads
<logdir>` (the read-only mode: `tools/ok3572_uboot_console.py reads-lines`,
`reset` last, nothing stored; the farm's serial server held the console, so
the session typed the stop keys and the lines through it). Verdict line:

```
board.sh ok3572-c reads rc=0 verdict=reads_ok boot=uboot-mmc row boot_verdict=reads_ok result=none resets=absent record=absent back_after=287s uptime=167s
```

`reads_ok`: all seven reads were typed, `reset` was typed last and Linux came
back (ssh from a new boot, kernel 6.12.58 as before). The board did not need
the power unit `ok3572-c-kvm-power`. Two caveats of this run: the console
file the runner scanned was written by the session from what the console
printed (the runner's own follow cannot read a leased console), with the
long boot and DDR training text and part of `help` left out, so the
`uboot-read-*.txt` of the run directory are an abridged copy; what is below
is read from the console itself. And an earlier attempt of the same
afternoon did not stop the autoboot (the session's stop keys were rejected
by the tool, so Linux booted; nothing was typed at U-Boot), and was ended
without a verdict.

What the prompt answered (source: the command named; the console text of
2026-12-14):

| What | Value | Source |
| --- | --- | --- |
| U-Boot | `U-Boot v5 (Jun 03 2026 - 17:21:06 +0800)`, built with Arm GNU Toolchain 13.3.Rel1 gcc 13.3.1 and GNU ld 2.42.0.20240614; SPL has the same build stamp, BL31 v2.12 (fwver v1.06) and OP-TEE 4.8.0 run before it | `version`; the boot banner |
| Console devices | `vidconsole (O)` with stdout and stderr, `serial (IO)` with stdin; so U-Boot's output also goes to the display, and the environment says `stdout=vidconsole`, `stderr=vidconsole`, `stdin=serial`. The serial port is `PreSerial: 0, raw, 0x2c130000` (the pre-loader's UART, UART0), 1500000 baud | `coninfo`; `printenv`; the boot banner; `bdinfo` (`baudrate = 1500000 bps`) |
| Model, memory | `Forlinx OK3572-C board`, `DRAM: 4 GiB`; bank 0 `0x40200000` size `0x08200000`, bank 1 `0x49400000` size `0xb6c00000` (the first 2 MiB at `0x40000000` and the TF-A and OP-TEE areas are not U-Boot's) | the boot banner; `bdinfo` |
| Layout | relocation to `0xfdc73000` (offset `0xbda73000`), `fdt_blob 0x48300000`, framebuffer `0xfdf00000`, reserved `0x40110000` (`0xe0000`) and `0xfac657b0` up to the top of RAM, early malloc `c20 / 100000` | `bdinfo` |
| Network | `eth0` `ethernet@29d20000` (current), `eth1` `ethernet@2a040000`; MACs redacted; no IP address | `bdinfo`; the banner's `Net:` line |
| Autoboot | `Hit key to stop autoboot('SPACE'):  0` after `Loading Environment from ENV_BLK... OK`; Forlinx's menu follows (`0:Exit to console`, `1:Reboot`, `2:Display type`, `3:csi type`); `0` gives the prompt `=> ` | the console |
| eMMC | `mmc list`: `mmc@2a010000: 0 (eMMC)`, `mmc@2a090000: 1`, `mmc@2a000000: 2`; the banner: `MMC0: HS400ES (200MHz)`, `PartType: EFI` | `mmc list`; the banner |
| Commands | `help` lists among others `ext4load`, `ext4ls`, `go`, `md5sum`, `mmc`, `mmcinfo`, `rockusb`, `rbrom`, `download`, `saveenv`, `setenv`, `reset`, `boot`, `bootflow`, `fdt`, `md`, `mw`; no `bootz` | `help` |

The environment's boot-relevant variables (`printenv`, 1334 of 32764 bytes;
the unset ones and everything not listed are left out; `serial#`, `cpuid#`
and the MACs are redacted):

```
arch=arm
board=ok3572   board_name=ok3572   soc=rk3572   vendor=forlinx
baudrate=1500000
bootdelay=0
bootcmd=boot_android ${devtype} ${devnum};boot_fit;bootflow scan -bl;
boot_targets=mmc1 mmc0 nvme scsi usb pxe dhcp spi
bootargs=storagemedia=emmc androidboot.storagemedia=emmc androidboot.mode=normal
devtype=mmc   devnum=0
fdtfile=rockchip/OK3572-C-Linux.dtb
fdt_addr_r=0x48300000   fdtcontroladdr=0x48300000   fdt_high=0xffffffffffffffff
kernel_addr_r=0x40400000   kernel_addr_c=0x45480000   kernel_comp_addr_r=0x45480000
kernel_comp_size=0x2000000   loadaddr=0x40c00800   ramdisk_addr_r=0x4a200000
scriptaddr=0x40500000   pxefile_addr_r=0x40600000   fdtoverlay_addr_r=0x42000000
bootm_low=0x49400000   bootm_mapsize=0xb6c00000   initrd_high=0xffffffffffffffff
stdin=serial   stdout=vidconsole   stderr=vidconsole
partitions=uuid_disk=${uuid_gpt_disk};name=loader1,start=32K,size=4000K,...;
  name=loader2,start=8MB,size=4MB,...;name=trust,size=4M,...;
  name=boot,size=112M,bootable,...;name=rootfs,size=-,uuid=<redacted>;
ethaddr=<redacted>   eth1addr=<redacted>   serial#=<redacted>   cpuid#=<redacted>
```

What this says for the route: `bootdelay=0` (the autoboot check is the
`Hit key to stop autoboot` line, which is why the keys must be there from the
banner on), the default `bootcmd` is Rockchip's `boot_android`, `boot_fit`,
`bootflow scan`, the address variables put the image area (`0x40c00800`,
`0x45480000` and up) inside bank 0's 130 MiB, and `loadaddr` is not a
free staging address for a Zephyr image without a check against
`kernel_addr_r`/`fdt_addr_r`. `docs/notes/ok3572-c-uboot-route.md` has the
address the one-shot uses. Nothing was set or saved.

The eMMC's partitions: `mmc part` did not answer. After `mmc list` it printed
`Partition Map for mmc device 0 -- Partition Type: EFI`, then
`Timeout for status update` and `mmc0 busy timeout` up to 3200 ms, `MMC error:
The cmd index is 17, ret is -70`, `Can't read MBR header`, `Invalid GPT` and
the same for the backup GPT, and returned to the prompt after about 60 s.
So U-Boot's `mmc part` after `mmc list` could not read the eMMC (mmc0, in
HS400ES); `reset` then brought it back (the SPL read the FIT from it again
and Linux booted), so it is a state of that U-Boot session, not damage. It
does not say what the partition map is: the map is `partitions` above
(loader1 at 32K, loader2 at 8 MB, trust, boot 112M, rootfs; the factory
Linux has more partitions, `/userdata` among them, which the one-shot reads
as `mmc 0:8`). A later run should type `mmc dev 0` first or read the map
with `part list mmc 0`; that needs an addition to the helper's list of
reads, which is a change of the runner and not part of B1's run.

The HDMI picture while U-Boot was at the prompt (NanoKVM screenshot,
1920x1080, taken after `mmc part`, before `reset`): no text and no logo. A
uniform grey-brown wallpaper with a fine repeating flower pattern over
about 1844 of the 1920 columns, and black bars about 38 px wide at the left and
right edges. That is not
U-Boot's own picture: it looks like the factory Linux's weston wallpaper
kept on the output; U-Boot's `vidconsole` was not visible on HDMI, although
U-Boot had enabled HDMI (`VOP VP0 enable Esmart0`, 1920x1080p60, `dw_hdmi_setup
HDMI mode`). So the prompt cannot be read from the HDMI picture on this
board, and the console is the only way to read it.

Remote power: the board's own 12 V supply has a switch only on the carrier
(S1), but the farm has the power unit `ok3572-c-kvm-power` (port 2 of the hub
switched by usb-power-01) with its tools `power_off`, `power_on` and
`power_cycle`. Recovery of a board that does not return to Linux is a power
cycle through that unit, by the session that holds it; the owner's limits
(only `/userdata` written, no `saveenv`, every path ends in `go` or `reset`)
are unchanged. Open point: the unit's registration says it feeds the
NanoKVM's USB, "not the OK3572-C board". Whether cutting that port also
cuts the board was not tried here (the board came back from `reset` by
itself), so it is not shown that the unit brings a hung board back; a
session that needs it should find out with the KVM, not the board, in a
quiet moment, and write the answer here. Answered on 2026-12-15 by the
standalone-reads session (`docs/notes/ok3572-c-standalone-boot.md`): a 5 s
`power_cycle` of the unit's port with the board in Linux left Linux running
(same `boot_id`, no SPL or U-Boot line on the console, only the NanoKVM's HDMI
sink dropping and returning), so the unit does not power-cycle the board.
