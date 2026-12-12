<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# RK3572 GPU power: PMU domain 1, the CRU gates and the SCMI clock

The Rockchip RK3572's Mali-G310 power path (Forlinx OK3572-C, issue
#27010) as `soc::rk3572` (`driver/rust/src/soc/rk3572.rs`) drives it: the
register map of PD_GPU, its QoS block, the GPU's CRU gates and the SCMI
clock over SMC, the order of the power-on and power-off, how they differ
from the RK3588's (`soc::rk3588`), and the unknowns the first board run
reads.

## Sources

Upstream Linux, U-Boot and TF-A have no RK3572. The facts are from
Rockchip's own trees (GPL; facts with file and line, nothing transcribed):

- `RK`: `github.com/rockchip-linux/kernel` branch `develop-6.12`, commit
  `470f9dccbdc42e7b8a824d0a5c5640a10e9457d2`. `pm-domains.c` is
  `drivers/pmdomain/rockchip/pm-domains.c`, `clk-rk3572.c`
  `drivers/clk/rockchip/clk-rk3572.c`, `rk3572.dtsi`
  `arch/arm64/boot/dts/rockchip/rk3572.dtsi`.
- `RU`: `github.com/rockchip-linux/u-boot` branch `v5`, commit
  `18e35f2e75dd2c97c704c8a52ee9bffeef239165`.
- `Z`: Zephyr at the workspace pin (the SCMI shared-memory layout and SMC
  transport).

The SCMI clock server is Rockchip's BL31, shipped as a binary (rkbin); no
source of it is public.

## The register map

| What | Where | Source |
| --- | --- | --- |
| PD_GPU | `RK3572_PD_GPU` = 1 | RK `include/dt-bindings/power/rockchip,rk3572-power-controller.h:13` |
| PMU | `0x26550000`, `rockchip,grf` = SYS_GRF `0x26010000` | RK `rk3572.dtsi:2225-2228`, `:1888-1891` |
| PMU offsets | `REQ` 0x110, `ACK` 0x120, `IDLE` 0x130, fw status 0x140 (in SYS_GRF), `CLK_UNGATE` 0x150, `PWR` 0x210, `VD` 0x220, `STATUS` 0x230, `CHAIN_STATUS` 0x250, `MEM_STATUS` 0x260, `MEM_PWR` 0x300, `REPAIR_STATUS` 0x570 | RK `pm-domains.c:2706-2722` |
| PD_GPU row | power word +4 bit 2 (1 = off); memory status and chain +4 bit 2 (1 = off); repair bit 15 (1 = on); idle request, acknowledge, idle state and PMU clock ungate +4 bit 3; `v_en` 0; firmware shift bit 29 | RK `pm-domains.c:2456` through `DOMAIN_RK3572` `:498-499` and `DOMAIN_M_O_R_G_V_F` `:406-429` |
| Polarity | memory and chain status 1 = off (no `is_chain_on` for this PMU) | RK `pm-domains.c:1084-1106` |
| QoS | one block `qos_gpu` `0x27805000` (words 0x08..0x18), one shaping word `0x27805088` | RK `rk3572.dtsi:3419-3427`, `:2244-2248`; `pm-domains.c:110-117` |
| Domain clocks | none listed in the domain node | RK `rk3572.dtsi:2244-2248` |
| CRU | `0x26090000`; `CLKSEL_CON(x)` 0x300 + 4x, `CLKGATE_CON(x)` 0x800 + 4x; hiword gates, set = gated | RK `rk3572.dtsi:2119-2121`; `drivers/clk/rockchip/clk.h:590-591`; `clk-rk3572.c:355` |
| GPU gates | `CLKGATE_CON(84)`: bit 1 `clk_gpu_src` (461), bit 3 `clk_gpu` (462 = 0x1ce), bit 5 `clk_gpu_coregroup` (463 = 0x1cf), bit 6 `clk_gpu_stacks` (464 = 0x1d0), bit 7 `pclk_gpu_root` (465) | RK `clk-rk3572.c:1549-1563`; `include/dt-bindings/clock/rockchip,rk3572-cru.h:476-480` |
| GPU source | `CLKSEL_CON(202)` mux 7:5 over GPLL, CPLL, AUPLL, SPLL, BPLL (dummy), divider 4:0; coregroup divider 13:9; stacks divider `CLKSEL_CON(203)` 4:0; no PVTPLL input | RK `clk-rk3572.c:373`, `:1550-1560` |
| CRU default | `CLK_GPU` assigned 200 MHz | RK `rk3572.dtsi:2126-2140` |
| SCMI | `arm,scmi-smc`, function id `0x82000010`, clock protocol 0x14 only, shared memory `0x4010f000` + 0x100 | RK `rk3572.dtsi:1178-1190`, `:5587-5590` |
| SCMI clock | `<&scmi_clk CLK_GPU>`: id 462 (0x1ce), the CRU binding's number reused, as the CPU clocks reuse `ARMCLK_L0` | RK `rk3572.dtsi:5455`, `:432`; `rockchip,rk3572-cru.h:19, :477` |
| OPP | 300..900 MHz at 712500 µV (800 and 900 MHz with leakage variants up to 775000 µV), 1000 MHz 825000 µV, 1050 MHz 850000 µV; `rockchip,pvtm-pvtpll` on `gpu_pvtpll` `0x26110000`, `rockchip,grf` = GPU_GRF `0x2601e000` | RK `rk3572.dtsi:5470-5566`, `:2158-2161`, `:1913-1916` |
| U-Boot | no GPU clock and no power-domain code for the RK3572; it sets the CPU clocks through SCMI | RU `drivers/clk/rockchip/clk_rk3572.c:2498-2524` |
| Shared memory | channel status 0x04 (bit 0 free), flags 0x10, length 0x14, header 0x18, payload 0x1c | Z `include/zephyr/drivers/firmware/scmi/shmem.h:33, :51-64` |

## The sequence

Power-on (`gpu_up`), Linux's `rockchip_pd_power` (RK `pm-domains.c:
1213-1295`) for this row, then the device's clocks as Linux's genpd does
after the domain (RK `drivers/pmdomain/core.c:1221`, `:1236`):

1. PMU `CLK_UNGATE`+4 bit 3 set.
2. Read whether the domain's memory is on (`MEM_STATUS`+4 bit 2 clear).
3. `PWR`+4 bit 2 cleared.
4. Only when the memory read on: wait for the chain, 60 µs, memory power
   pulse (`MEM_PWR`+4 bit 2 set, wait off, clear, wait on).
5. Wait for `REPAIR_STATUS` bit 15.
6. `REQ`+4 bit 3 cleared; wait for `ACK`+4 and `IDLE`+4 bit 3 to clear.
7. Wait for SYS_GRF 0x140 bit 29 (firmware shift ready).
8. Write back the QoS words and the shaping word saved at the last
   power-off (nothing on a first power-on: the node has no init values).
9. PMU `CLK_UNGATE`+4 bit 3 cleared.
10. CRU `CLKGATE_CON(84)` bits 1, 3, 5, 6, 7 opened.
11. SCMI clock 462: CLOCK_RATE_SET 300 MHz, CLOCK_CONFIG_SET enable,
    CLOCK_RATE_GET.

Each wait is Linux's 10 ms bound. A domain already powered and out of idle
is not written. Power-off (`gpu_down`): CLOCK_CONFIG_SET disable; ungate
set; QoS and shaping saved; idle requested and acknowledged; `PWR`+4 bit 2
set; repair bit 15 clear; ungate cleared. The CRU gates stay open.

## Against the RK3588

| | RK3588 (`soc::rk3588`) | RK3572 |
| --- | --- | --- |
| PD_GPU | id 12, word 0, power bit 0, repair bit 1, idle bit 0 | id 1, word +4, power bit 2, repair bit 15, idle bit 3 |
| Domain clocks | the CRU gates `CLK_GPU`, coregroup, stacks and their source, opened by genpd before the switch | none in the node; the PMU's own clock-ungate bit around the switch, and the CRU gates opened after the domain, with the device's clocks |
| Memory reset | none for PD_GPU | when the memory reads on before the power-on; 60 µs settle; chain status 1 = off |
| Firmware shift | none | SYS_GRF 0x140 bit 29 after leaving idle |
| QoS | four blocks, five words each | one block, five words, plus one shaping word |
| Clock | the CRU: `CLKSEL_CON(158)` mux, divider and a PVTPLL select bit, set by our code | the BL31 over SCMI (clock 462); the CRU mux has no PVTPLL input and is not written |
| Supply | RK806 on SPI, `vdd_gpu_s0` enabled by our code when off | RK806 on I2C, `vdd_gpu_s0` always on (pre-study 1.2); not touched |

## The board half

`board::ok3572_c_gpu` (`driver/rust/src/board/ok3572_c_gpu.rs`) runs the
sequence as the Mali bring-up's power step (`Rk3572Power`, the
`nanopc_t6_fw::Power` the NanoPC-T6 and the Verdin iMX95 have theirs of):
`power_up` calls `pd_gpu_on`, `gpu_gates_open` and `gpu_clock_on` in
`gpu_up`'s order and keeps the record step by step, so a refusal still says
what was found before it; a hook is called before each step. The C side is
`driver/zephyr/lib/board/ok3572_c/`: `ok3572_c_gpu.c` maps the blocks (the
CRU, the PMU, SYS_GRF, the QoS page, the SCMI channel's page, the GPU's
2 MiB), is the SMC conduit and prints the lines; `ok3572_c_mali.c` is the
Mali OSAL's board half (`yd_rk3572_osal_up`). The GPU's interrupts (SPI 334
"GPU", 332 "MMU", 333 "JOB", RK `rk3572.dtsi:5450-5453`) are named in
`yakogl_drivers.h` and not connected: the OSAL polls.

## The words under the factory Linux

Read on the board on 2026-12-12, and again on 2026-12-13, over ssh under
Forlinx's Linux 6.12.58
(`devmem`, debugfs `clk_summary` and `pm_genpd`; no image of ours ran).
"Off" is the GPU runtime-suspended (kbase's `coarse_demand`), "on" is the
same boot with kbase's `power_policy` held at `always_on`, devfreq at its
300 MHz floor.

| Word | Off | On | Says |
| --- | --- | --- | --- |
| PMU `PWR`+4 (`0x214`) | `0x00000006` | `0x00000002` | bit 2 is PD_GPU's switch, 1 = off |
| PMU `MEM_STATUS`+4 (`0x264`) | `0x00000006` | `0x00000002` | bit 2, 1 = off |
| PMU `CHAIN_STATUS`+4 (`0x254`) | `0x00000006` | `0x00000002` | bit 2, 1 = off |
| PMU `STATUS`+4 (`0x234`) | `0x00070006` | `0x00070002` | |
| PMU `REQ`+4 (`0x114`) | `0x0000000c` | `0x00000004` | bit 3 is the idle request |
| PMU `ACK`+4 (`0x124`) | `0x0002000c` | `0x00020004` | bit 3 |
| PMU `IDLE`+4 (`0x134`) | `0x0000000c` | `0x00000004` | bit 3 |
| PMU `REPAIR_STATUS` (`0x570`) | `0x00003c2f` | `0x0000bc2f` | bit 15, 1 = on |
| PMU `CLK_UNGATE`+4 (`0x154`) | `0x00000000` | `0x00000000` | set only around the switch |
| SYS_GRF `0x140` | `0x77e001d3` (`0x77e001db` on 2026-12-13) | `0x77e001d3` (`0x77e001db` on 2026-12-13) | bit 29 reads 1 with the domain off too: the wait of step 7 cannot fail on it, and proves nothing by passing |
| CRU `CLKGATE_CON(84)` | `0x000000ea` | `0x00000080` | bits 1, 3, 5, 6 are opened; bit 7 (`pclk_gpu_root`) stays gated while the GPU's registers answer |
| CRU `CLKSEL_CON(202)` | `0x00000005` | `0x00000003` | the divider moves: `clk_gpu_src` 166666667 Hz off, 250000000 Hz on |
| CRU `CLKSEL_CON(203)` | `0x00000080` | `0x00000080` | |
| `scmi_clk_gpu` (clock 462) | 200000000 Hz | 300000000 Hz | Linux's rate for the BL31's clock |

So the register map and the polarities above are the board's, and the
GPU's registers do not need `pclk_gpu_root`'s gate open: with bit 7 gated,
`GPU_ID` and the other identity words were read through `/dev/mem`
(`docs/notes/mali-g310-vs-g610.md`, "The OK3572-C's G310"). `gpu_gates_open`
opens bit 7 as well, which Linux does not; nothing says that it hurts.
Linux's 300000000 Hz is its clock framework's value for the SCMI clock, not
our CLOCK_RATE_GET: `MEASURED_RATE_HZ` stays unset until the probe prints
it.

## Unknowns the board reads

No image of ours with the GPU has run on the board. The first GPU run is the probe
`tools/probes/ok3572_c/ok3572_gpu` (pre-study B3 and B4); its README lists
the lines and what each unexpected one means. It reads:

- The rate CLOCK_RATE_GET returns for 300 MHz. It goes into
  `MEASURED_RATE_HZ`; until then any rate above 0 and not above 1050 MHz
  is accepted and recorded. Every image with the GPU prints it as
  `ok3572_c: gpu: MEASURE soc::rk3572::MEASURED_RATE_HZ = Some(<hz>)`; the
  probe also prints the rate the BL31 holds before anything is set.
- What the BL31 does for clock 462: whether it moves the GPU onto its
  PVTPLL (`gpu_pvtpll` and GPU_GRF words), whether its enable is the CRU
  gate `CLKGATE_CON(84)` bit 3, and what it writes in `CLKSEL_CON(202)` and
  `(203)` (`GpuUp::cru_before`, `cru_after`).
- PD_GPU's words at the U-Boot hand-over (`GpuUp::pd_before`): whether the
  memory reset path runs there.
- Whether the BL31 frees the channel within the SMC, as the code requires.
