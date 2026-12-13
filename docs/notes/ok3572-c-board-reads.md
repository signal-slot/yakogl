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
  touched without it (`repo: T6-display` section 2 (c)). The board has no
  remote power control.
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
| Esmart1's words | +0x10 `0x00400001`, +0x14 `0xfe1ac000`, +0x1c `0x00000400` (`B: .../dri/0/regs`): region enable bit 0 set, format field 0, the address is the buffer of the summary, the stride is 1024 words = pitch 4096 |
| VOP IOMMU | `/soc/iommu@27507e00`, `rockchip,iommu-v2`, two register sets 0x27507e00 and 0x27507f00 (+0x100 each), clocks `aclk_vop`, `hclk_vop` |
| HDMI controller (`/soc/hdmi@27680000`) | `compatible = "rockchip,rk3572-dw-hdmi"`, bound by `dwhdmi-rockchip`, with `dw-hdmi-qp-hdcp` probing beside it (`B: dmesg`). `reg`: 0x27680000 + 0x10000 and 0x27690000 + 0x10000. Interrupts SPI 220 `avp`, 221 `cec`, 222 `earc`, 223 `main`, 224 `hpd`. Clocks `pclk`, `hpd`, `earc`, `hdmitx_ref`, `aud`, `dclk_vp0`, `dclk_vp1`, `hclk_vo1`, `link_clk` (the PHY); resets `ref`, `hdp`; `power-domains` = PMU domain 11; `rockchip,grf` = `syscon@26010000` (`rockchip,rk3572-sys-grf`), `rockchip,vo0_grf` = `syscon@26022000` (`rockchip,rk3572-vo-grf`); `phys` = the HDPTX PHY |
| HDMI PHY (`/soc/hdmiphy@2c310000`) | `compatible = "rockchip,rk3572-hdptx-phy-hdmi", "rockchip,rk3588-hdptx-phy-hdmi"`; `reg` 0x2c310000 + 0x2000; clocks `ref`, `apb`; resets `apb`, `init`, `cmn`, `lane`; `rockchip,grf` = `syscon@26060000` (`rockchip,rk3572-hdptxphy-grf`); no power domain; clock output `clk_hdmiphy_pixel0`. `B: dmesg` "hdptx phy init success" |
| Connectors | `card0-DSI-1` connected, enabled, mode 1024x600; `card0-HDMI-A-1` disconnected, disabled, no modes; `card0-Writeback-1` (`B: /sys/class/drm/card0-*/status`, `enabled`, `modes`) |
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
| GRF bits (sys_grf SOC_CON7, SOC_CON2, SOC_STATUS1 for HPD; vo1_grf CON3, CON9; vop_grf CON2) | **other values, unknown**: the HDMI node names `rk3572-sys-grf` and `rk3572-vo-grf`, the VOP the `rk3572-ioc-grf`, the DSI the `rk3572-vop-grf`, the PHY the `rk3572-hdptxphy-grf`; which bits is not shown. The HPD has its own interrupt (SPI 224) and clock (`clk_hdmitxhpd`), as on the T6 | `B: /soc/hdmi@27680000`, `/soc/vop@27500000`, `/soc/dsi@276d0000`, `/soc/hdmiphy@2c310000` and the `syscon@` nodes they name |
| HDPTX PHY bring-up (resets, init tables, ROPLL, lock polls) | **applies as is by the tree's own word**: the PHY node lists `rockchip,rk3588-hdptx-phy-hdmi` as its fallback, has the T6's register window size (0x2000), no power domain, and the same four resets by name; Linux's driver brought it up ("hdptx phy init success"). Its GRF is another block (`rk3572-hdptxphy-grf`), whose offsets inside are not shown. The T6 took the init values from a dump of a running PHY; here the HDMI is disconnected and the PHY idle (`clk_hdmiphy_pixel0` 0 Hz), so no dump of a running PHY was possible | `B: /soc/hdmiphy@2c310000`; `B: dmesg`; `B: /sys/kernel/debug/clk/clk_hdmiphy_pixel0/` |
| DCLK_VOP0 moved onto the PHY's pixel clock | **applies in kind**: `dclk_vp0` (and `dclk_vp1`) can take `clk_hdmiphy_pixel0`; today `dclk_vp0` runs from `gpll` because VP0 is off. The mux's CRU word is not shown | `B: /sys/kernel/debug/clk/dclk_vp0/clk_possible_parents` |
| Bind the controller (interrupt masks, timer, I2C master) | **unknown**: the controller's family is the QP one by its driver's companion `dw-hdmi-qp-hdcp` and the same five interrupt names; its window is two 64 KiB ranges where the T6 has one 128 KiB range (the same span). Its registers were not read (see "How it was read") | `B: /soc/hdmi@27680000`; `B: dmesg` |
| Program VP0 and start it (`DSP_IF_EN` 0x028 HDMI mux, `DSP_IF_CTRL` 0x02c, `OVL_*` 0x600-0x6e0, VP timing at 0xc00 + …, `REG_CFG_DONE` 0x000, `DSP_CTRL` STANDBY bit 31) | **other values**: the VOP is a newer generation (version major 0x50 against the T6's 0x40) with another system map: per-VP `SYS0`/`SYS1` blocks, the output interface in its own `INFACE_CTRL` block at 0x300, and one overlay block per VP (`OVL_VP0` 0x600, `OVL_VP1` 0x700). What matches: VP0 and VP1 at 0xc00 and 0xd00, and `DSP_CTRL` bit 31 reading as STANDBY (set on the stopped VP0, clear on the running VP1). The T6's `DSP_IF_EN` and overlay words do not apply as is | `B: /sys/kernel/debug/dri/0/regs` |
| Show a linear XRGB8888 buffer in Esmart0 (`REGION0_CTRL` +0x10 enable bit 0 / format 5:1, `YRGB_MST` +0x14, `VIR` +0x1c in words) | **applies as is** for the window words read: Esmart windows at 0x1800 and 0x1a00, and Linux's running Esmart1 has enable bit 0 set and format 0 at +0x10, the buffer address at +0x14 and the stride in words at +0x1c, the T6's layout. The RK3572 has two Esmart and two Cluster windows (the T6 four each), and `MSMART` windows the T6 has not | `B: /sys/kernel/debug/dri/0/regs`, `summary` |
| The VOP's IOMMU left in bypass | **applies as is in place**: `vop_mmu` at VOP base + 0x7e00 and + 0x7f00, the T6's offsets; compatible `rockchip,iommu-v2` (the T6's compatible is not in `T6-display`). The bypass words are Linux's `rockchip-iommu` ones on the T6; that they are the same here is an inference from the compatible | `B: /soc/iommu@27507e00` |
| Enable the controller after VP0 starts, checking `CMU_STATUS` | **unknown**: needs the controller's registers with a sink on HDMI. No HDMI sink is attached and nothing on the farm captures this board's HDMI | `B: /sys/class/drm/card0-HDMI-A-1/status` (`disconnected`) |

So U10's answer: the PHY is the T6's IP and its sequence carries over; the
window words carry over; the VOP's system, interface and overlay words, the
power-domain tree, the GRF bits and the clock tree do not, and need the
RK3572's own map (Rockchip's `develop-6.12` VOP2 and HDMI sources for the
RK3572, which the pre-study names but did not read). A capture on the HDMI
output is still needed to see a picture.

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

Not run. B1 (U1, U2, U5 of the pre-study: stopping the autoboot, `version`,
`coninfo`, `help`, `bdinfo`, `printenv`, `mmc list`, `mmc part`, then `boot`)
needs a reboot of the board, and the board has no remote power control:
only the switch S1 on the carrier brings it back if the reboot does not.
It waits for the owner's say to reboot, and runs as one attended step once
it is given, holding both leases, saving nothing to the U-Boot environment.
What this session adds for it: the console already holds 1500000 baud with
clean text, and Linux's console is `ttyFIQ0` on UART0 (above), so the
SPL and U-Boot banners are expected on the same line.
