<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# NanoPC-T6: the GPU hand-over from U-Boot (decisions, 2026-11-11)

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `3a92d3b0`, `ece349ad`, `fc874938`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Status: design note. The clock, power and QoS decisions (sections 1, 2 and 7)
are merged code with host tests. The U-Boot and eMMC facts (section 4) were
measured read-only under Armbian and, on 2026-11-12, at the U-Boot prompt with
the tool of section 3. The load route (section 5) is a tool
(driver/tools/uboot-t6/stage.sh and prompt-go.sh, issue #4627) and has not
run on the board: the 2026-11-25 sessions stopped before the prompt, the
console's line rate (section 5, "Board sessions"). Its load addresses, from source, are confirmed on the board
twice: in the environment compiled into the booted binary (read under
Armbian) and by `printenv` at the prompt. The entry audit (section 6) follows.

Why: every Z1 to Z4 image so far runs after Armbian by kexec, on the GPU clock
and power state Linux left. Stage 5's product form is U-Boot booting Zephyr
from the eMMC (docs/standalone-boot.md, "NanoPC-T6"; driver/docs/nanopc-t6-mali.md,
"Open"). That needs the image to bring up the GPU from what U-Boot leaves, or to
refuse with a cause. Rockchip's clock, power-domain and RK806 drivers are GPL:
this note and the code cite facts with file:line and transcribe nothing.

## 1. The GPU clock without Linux

Code (paths under driver/rust/src): `gpu_clock` (read only) and
`gpu_clock_set` (driver/rust/src/soc/rk3588.rs:404), called by `gpu_up`
(driver/rust/src/board/nanopc_t6_gpu.rs:240) after the RK806 reads and before the supply check.

The CRU is at 0xfd7c0000. `CLKSEL_CON(158)` (0xfd7c0578) holds `clk_gpu_src`:
divider in bits 4:0 (field + 1), mux in bits 7:5, the PVTPLL select in bit 14.
`CLKSEL_CON(159)` (0xfd7c057c) bits 4:0 are the stacks divider. `gpu_src`
decodes the mux (GPLL 0, CPLL 1, AUPLL 2, NPLL 3, SPLL 4, bit 14 the PVTPLL,
anything else `GpuSrc::Unknown`).

The OPP table is `GPU_OPP`: 300 to 1000 MHz in eight steps, each with the least
vdd_gpu_s0 (675 mV up to 600 MHz, then 700, 750, 800, 850 mV). Its source is
rk3588-opp.dtsi:118-153, named in the doc comment. `gpu_opp_rate` and
`gpu_opp_min_uv` read it.

The rule of `gpu_clock_set`:

- **Keep** (no write): `CLK_GPU_SRC` is a PLL the module can read, in normal
  mode, whose rate over the divider is exactly a `GPU_OPP` rate, and the
  stacks divider is 1 (field 0). Armbian's state is this one:
  `CLKSEL_CON(158)` = 0x1f24 is CPLL / 5 = 300 MHz, PVTPLL bit clear. Test:
  `the_clock_armbian_leaves_is_kept_without_a_write`.
- **Move** for the PVTPLL, an unknown mux, a divider that gives no table rate
  (also SPLL, or a PLL out of normal mode): to the one setting `SET_SRC` /
  `SET_DIV` = CPLL / 5 = `SET_HZ` 300 MHz, the lowest OPP. This is not a
  search: there is exactly one target, used only while the CPLL's `PLL_CON`
  words read `SET_CPLL_HZ` (1500 MHz) in normal mode. GPLL's 1188 MHz divides
  to no table rate; AUPLL and NPLL are not used (NPLL is the GPU's own PLL and
  Linux powers it down with the GPU, measured 2026-11-11). The lowest rate
  costs the least supply (675 mV), so any supply that covers the table at all
  covers it.
- **Refuse** with nothing written when the CPLL reads another rate
  (`ClockRefusal::NoTableRate`).

How it is written: `SET_SEL158` = 0x40ff0024 (hiword mask `SET_MASK`: the mux,
divider and PVTPLL bit in one write, so the GPU never sees an intermediate
setting), then, only when the stacks divider is not 1, `SET_SEL159` =
0x001f0000 (after 158, so the stacks clock never runs faster than the final
300 MHz). Bits outside the mask keep their value. Both words are read back and
the CRU is rated again; a field that did not take is `ClockRefusal::ReadBack`,
a rate other than 300 MHz is `ClockRefusal::Rate`.

Tests (driver/rust/src/soc/rk3588.rs): `the_pvtpll_is_left_for_cpll_over_5_in_one_write`,
`a_divider_off_the_table_is_rewritten_to_5`,
`a_mux_value_past_the_parents_is_rewritten`,
`the_stacks_divider_is_set_to_1_after_the_source`,
`a_cpll_at_another_rate_refuses_without_a_write`,
`a_read_back_that_does_not_match_refuses`. At the board level
(nanopc_t6_gpu.rs):
`a_clock_off_the_table_is_moved_to_cpll_over_5_before_the_supply_check`,
`the_850_mhz_handover_is_moved_to_cpll_over_5_and_npll_stays_down`,
`a_cpll_at_another_rate_refuses_the_clock_set_without_a_cru_write`,
`a_clock_write_that_does_not_take_stops_before_the_pmu_is_written`.

Never written, by `gpu_clock_set` or on its behalf:

- the PVTPLL (its GPU GRF words): it is only deselected, through bit 14 of
  `CLKSEL_CON(158)`. The CRU does not say its rate, which is why it is never
  trusted.
- any CPLL or GPLL `PLL_CON` word, and `MODE_CON0`. The CPLL is used at the
  rate it has.

Test: `the_set_path_never_writes_a_pll_con_mode_con_or_grf_word`. The one PLL
write in the run is `pll_on` (the power-down bit of the clock's own PLL through
its write-enable twin, then the wait for lock), which `gpu_up` calls after the
supply check; tests `a_powered_down_pll_is_powered_through_its_write_mask_and_waited_for`
and `a_gpu_clock_on_a_powered_down_pll_is_powered_before_pd_gpu`.

Not decided here: whether SCMI clock 5 (U-Boot's view) agrees with the CRU.
The U-Boot build on the board has no `clk` command, so only the CRU words were
read (section 4 (c)). The QoS words are section 7.

Measured from U-Boot (session 3): see "Session 3" at the end of section 4 (d). `gpu_clock_set` keep, move or refuse did not run from U-Boot; `CLKSEL_CON(158)` and the CPLL were not read again, because the lease console stalled (s3a) or was dead from the start (s3b).

Measured from U-Boot (session 4): `gpu_clock_set` keep, move or refuse still did not run: t6_cold brings up the display only and does not call `gpu_up`; t6_gpu, which does, was not started (the lease stream was lost after t6_cold). `CLKSEL_CON(158)` and the CPLL were not read. See "Session 4" at the end of section 4 (d).

Measured from U-Boot (session 6, on the NanoPC-T6): `gpu_clock_set` took **move**. t6_gpu read `CLKSEL_CON(158)` 0x00001f80 and `CLKSEL_CON(159)` 0x00000000 at hand-over (`clk_gpu_src` 0 Hz), `CLKGATE_CON(66)` 0x00000004, `MODE_CON0` 0x00000545. It wrote `CLKSEL_CON(158)` 0x40ff0024 and (159) 0x00000000 and read back 0x00001f24 and 0x00000000: `clk_gpu_src` 300000000 Hz from a CPLL of 1500000000 Hz (the rate the code requires, so no `ClockSetRefused` or `ClockReadBack` stop). The image printed `kept 0`: keep did not apply, refuse did not. GPU PLL step: `PLL_CON6` 0x00000000 at hand-over, reported was-on 1, waited 0 us, 0x00009c00 after. Record: `tools/cts/log/2026-12-14-t6-uboot-s6-d23072f9/20261214-095706-t6-uboot-go-t6_gpu/` (`image.log`, `handover-summary.txt`). It is the image's own read of the word the 2026-11-12 prompt read gave (0x00001f80, the SPLL).

## 2. The GPU power-on from U-Boot's state

Code (under driver/rust/src): `gpu_up` (driver/rust/src/board/nanopc_t6_gpu.rs:240) and
`supply_on` in the same file; `pd_gpu_on` (driver/rust/src/soc/rk3588.rs:662);
`dcdc1_enable_frame` (driver/rust/src/ip/rk806.rs:83). The PMU is at 0xfd8d8000 (`PWR_GATE` 0x14c,
`BUS_IDLE_REQ` 0x10c, `BUS_IDLE_ACK` 0x118, `BUS_IDLE_ST` 0x120,
`REPAIR_STATUS` 0x290; PD_GPU is bit 0 of the gate and idle words, bit 1 of
`REPAIR_STATUS` reads powered).

The decisions:

1. **Never write a voltage.** `BUCK1_ON_VSEL` is read and compared with
   `gpu_opp_min_uv` of the rate `gpu_clock_set` chose.
2. **The supply comes on before the domain**: vdd_gpu_s0 (DCDC1) is PD_GPU's
   own supply (rk3588-nanopc-t6.dtsi:628-630).
3. **One RK806 write in the whole run**: `dcdc1_enable_frame`, four bytes: the
   write command, the `POWER_EN0` (0x00) address low byte first, then
   `DCDC1_WE | DCDC1_ON` (0x11), DCDC1's bit with its write-enable twin.
   Tests `the_enable_frame_is_byte_exact` and
   `the_enable_frame_is_the_only_write_and_touches_only_dcdc1` (rk806.rs).
4. **The ramp is polled, not assumed.** After the frame `POWER_EN0` is read
   every `SUPPLY_POLL_US` (100 µs) until DCDC1 reads on, up to
   `rk806::DCDC1_RAMP_POLL_BUDGET_US` (10 ms, a conservative budget, not a
   fact: no ramp rate with a file:line is in the tree). `BUCK1_ON_VSEL` is
   read again and checked again. Only then is PD_GPU powered.
5. **The hand-over report comes first.** `on_handover` sees what was read
   before the first write to the RK806, the PMU or the GPU (`supply_enabled`
   is still false there). Test
   `the_handover_report_comes_before_any_pmu_gpu_or_rk806_write`.
6. **The domain** is powered by `pd_gpu_on` through the PMU's write masks,
   which does not depend on the other domains' bits nor on whether the GPU's
   idle request was set while the domain is off.
7. **The QoS policy is applied right after the power-on succeeds.** `gpu_up`
   calls `rk3588::qos_apply` with `GPU_QOS_POLICY` = `QosPolicy::LinuxZero`
   (nanopc_t6_gpu.rs:172 and :322) once `pd_gpu_on` has returned `Ok`, then reads
   the five words of each block into `GpuUp.qos` (:323-327). A run that stops
   at or before `PowerDomain` applies none. Section 7.

The starting states:

| PD_GPU | vdd_gpu_s0 | What `gpu_up` does | Test |
|---|---|---|---|
| off | on (Linux's kexec state, measured 2026-10-19) | no RK806 write; clock set, PLL power-on, `pd_gpu_on` | `from_the_handed_over_state_it_reads_the_supply_powers_and_finds_the_g610` |
| off | off, `BUCK1_ON_VSEL` covers the rate | one enable frame, ramp wait, re-check, then `pd_gpu_on` | `b_supply_off_covering_300_mhz_is_enabled_by_one_frame_then_the_domain_comes_on` |
| on, idle request released | on | left as it is, no PMU write | `c_a_domain_left_on_is_not_written_in_the_pmu` |
| on | off | refused, no write | `a_domain_that_reads_powered_with_the_supply_off_is_refused_without_a_write` |

The stop causes (`Stop`, nanopc_t6_gpu.rs:99-137; the value crosses to C as
`YD_T6_GPU_STOP_*`, values 0 to 13 are all in
driver/rust/include/yakogl_drivers.h:324-352). `refusal` and `detail` are the
`GpuUp` fields of those names. The table lists the causes of the clock and
supply steps. The others: 0 `None` (every step ran), 1 `SpiGate` (an SPI2 clock
gate stays closed; refusal its bit), 2 `Rk806Read` (an RK806 read failed;
refusal the `SpiRefusal`), 5 `PowerDomain` (`pd_gpu_on` refused; refusal the
`PdRefusal`, detail the PMU word; before the QoS write), 6 `UnsupportedGpu` (detail
the `GPU_ID` read), 7 `Reset` (the soft reset did not complete) and 8 `L2` (the
L2 did not come up); 6 to 8 come after the QoS write.

| Stop | Value | Refusal | Detail | Test |
|---|---|---|---|---|
| `SupplyOff` | 3 | 1 (`SUPPLY_OFF_DOMAIN_POWERED`): PD_GPU reads powered while DCDC1 reads off | `POWER_EN0` | `a_domain_that_reads_powered_with_the_supply_off_is_refused_without_a_write` |
| `ClockNotCovered` | 4 | 0: supply on and below the OPP minimum of the clock; 1 (`CLOCK_PLL_NO_LOCK`): the PLL did not lock | the rate in Hz; `PLL_CON6` | `a_clock_the_supply_does_not_cover_stops_before_the_pmu_is_written`, `a_gpu_pll_that_does_not_lock_stops_before_the_pmu_is_written` |
| `ClockSetRefused` | 9 | 0 | the CPLL's rate, 0 for none | `a_cpll_at_another_rate_refuses_the_clock_set_without_a_cru_write` |
| `ClockReadBack` | 10 | the CLKSEL_CON index (158 or 159); 0 for a wrong rate | the word read; the rate | `a_clock_write_that_does_not_take_stops_before_the_pmu_is_written` |
| `SupplyBelowOpp` | 11 | 0: found before the enable, nothing written; 1 (`SUPPLY_BELOW_AFTER_ENABLE`): read again after it | `BUCK1_ON_VSEL` << 32 \| rate in Hz | `b_prime_supply_off_below_the_opp_stops_without_a_write`, `a_voltage_that_reads_lower_after_the_enable_stops_before_the_pmu` |
| `SupplyRampTimeout` | 12 | 0 | the last `POWER_EN0` | `b_double_prime_supply_that_never_ramps_stops_without_a_pmu_write` |
| `Rk806Write` | 13 | the `SpiRefusal` | its value | `an_enable_frame_the_bus_does_not_take_stops_before_the_pmu` |

Stops 9 to 13 never write the PMU. After 12 and 13 whether the enable
reached the PMIC is unknown; the supply fields of `GpuUp` (`supply_enabled`,
`supply_after`, `supply_waited_us`) show what was read.

Measured at the U-Boot prompt (section 4 (c)): U-Boot leaves PD_GPU off, with
its idle request clear and its idle ack and state set. That is one of the two
"off" rows; which one is not measured, because the prompt has no command that
reads the RK806 (the image's hand-over report reads `POWER_EN0` over SPI2 on
its first run from U-Boot). Also not measured: how fast DCDC1 actually ramps.
The `pd_gpu_on` test
`a_powered_domain_with_its_idle_request_set_is_released_from_idle` covers a
state U-Boot did not show.

Measured from U-Boot (session 3): see "Session 3" at the end of section 4 (d). The PMU words of `PD_GPU` read as on 2026-11-12 in s3a (`PWR_GATE` 0x0000fff9: PD_GPU off). The supply read (`POWER_EN0`) and `gpu_up` did not run from U-Boot.

Measured from U-Boot (session 4): the supply read, PD_GPU before `gpu_up` and `gpu_up` did not run (t6_gpu was not started). What t6_cold did read is PD_VOP, not PD_GPU: `PWR 0x00000011 STATUS 0x0011fff9 IDLE_REQ 0 IDLE_ACK 0x00021fff IDLE_ST 0x00021fff REPAIR 0xfff70001` (`t6 display: before`), and PD_VOP and PD_VO1 both reported powered and usable. Record: `tools/cts/log/2026-12-13-t6-uboot-s4-fd155f8f/20261213-100300-t6-uboot-go-t6_cold/` (`image.log`).

Measured from U-Boot (session 6, on the NanoPC-T6; `gpu_up` ran from U-Boot's state for the first time, record `tools/cts/log/2026-12-14-t6-uboot-s6-d23072f9/20261214-095706-t6-uboot-go-t6_gpu/`):

- Supply: the RK806 read over SPI2 at hand-over gave `POWER_EN0` 0x0f, `POWER_SLP_EN0` 0xe0, `BUCK1_CONFIG` 0x64, `BUCK1_ON_VSEL` 0x28: vdd_gpu_s0 **already on, at 750000 uV**. No enable was sent (`vdd_gpu_s0 enable: not sent`, waited 0 us), so stops 3, 11, 12 and 13 did not apply and the DCDC1 ramp time is still unmeasured. (After Linux's kexec the supply reads 675 mV; U-Boot's is higher.)
- PD_GPU at hand-over: `PWR_GATE` 0x0000fff9, `STATUS` 0x0011fff9, `BUS_IDLE_REQ` 0, `ACK` 0x00021fff, `ST` 0x00021fff, `REPAIR_STATUS` 0xfff70001: off, as the 2026-11-12 prompt read. After `pd_gpu_on` (gates opened 0x0, was on 0, waited 5/0/0 us): `PWR_GATE` 0x0000fff8, `STATUS` 0x0011fff8, `ACK` and `ST` 0x00021ffe, `REPAIR_STATUS` 0xfff70003: on.
- SPI2 gates `CLKGATE_CON(14)` read 0x00000000 (nothing to open). SPI2 as found: `CTRLR0` 0x00002401, `BAUDR` 0xc8, `SR` 0x0000004c, `VERSION` 0x00110002.
- Then `GPU_ID` 0xa8670005, `SHADER_PRESENT` 0x0000000000050005, the soft reset completed, the L2 came up, `t6_gpu: PASS`; the image returned by PSCI `SYSTEM_RESET`.

## 3. The U-Boot prompt read procedure

The procedure is a tool: driver/tools/uboot-t6/prompt-reads.sh (README.md
beside it). It reboots the board into U-Boot, stops autoboot on the debug UART,
enters the reads below in this order, and leaves with `reset`; U-Boot then
boots Armbian by itself. Every step is a read: no write, no `mw`, no
`bootm`/`booti`/`go`, nothing flashed. The UART path and the board's address
come from the environment, never from this note. It ran on 2026-11-12 (record
`20261112-184729-t6-uboot-reads`); the answers are in section 4 (c) and in
issue #26.

1. **Version and environment.** `version`, `help`, `printenv`, `bdinfo`,
   `dm tree`. `dm tree` comes before any PMIC command (section 6).
2. **The PMU, PD_GPU.** `md.l` one word each, from 0xfd8d8000: `PWR_GATE`
   (+0x14c), `BUS_IDLE_REQ` (+0x10c), `BUS_IDLE_ACK` (+0x118), `BUS_IDLE_ST`
   (+0x120), `REPAIR_STATUS` (+0x290). Off after Linux's kexec reads 0xffff in
   the gate word and 0xfad50001 in the status word. Decides: which row of the
   section 2 table U-Boot hands over.
3. **The CRU.** `md.l` of 0xfd7c0578 (`CLKSEL_CON(158)`; Linux leaves 0x1f24),
   0xfd7c057c (`CLKSEL_CON(159)`), 0xfd7c0908 (`CLKGATE_CON(66)`),
   `MODE_CON0` (0xfd7c0280), the CPLL `PLL_CON` words (index 104 to 110, from
   0xfd7c01a0) and the GPLL ones (112 to 118, from 0xfd7c01c0). Then
   `clk dump` (the rates U-Boot believes, SCMI clock 5 included).
   Decision rules, the full rule of section 1 (read the PLL words past the
   first line of each `md.l` answer): **keep** (no CRU write) needs a mux that
   names a readable PLL in normal mode whose rate over the divider is exactly
   a `GPU_OPP` rate and a stacks divider of 1 (`CLKSEL_CON(159)` field 0);
   0x1f24 with the CPLL at 1500 MHz is that case. **Move** (writes CPLL / 5)
   is bit 14 set, the SPLL, an unknown mux, a divider that gives no table
   rate, or a PLL out of normal mode; the stacks divider is rewritten only
   when it is not 1. **Refuse** (`ClockRefusal::NoTableRate`, nothing
   written) is a CPLL at another rate than 1500 MHz, and the image needs
   another target.
   Also `md.l` of `CLKGATE_CON(15)` (0xfd7c083c: WDT0's gates, bits 0 and
   1), `GLB_RST_ST` (0xfd7c0c04) and `GLB_RST_CON` (0xfd7c0c10); and, only
   when both WDT0 gates read open, WDT0's `WDT_CR` and `WDT_TORR`
   (0xfeaf0000, 2 words) and `COMP_PARAM_1`, `COMP_VERSION`, `COMP_TYPE`
   (0xfeaf00f4, 3 words); never `WDT_EOI` (+0x14), whose read clears the
   interrupt. Added after the 2026-11-12 run, not yet read on the board
   (still unread on 2026-11-28: section 4 (d)).
   Record `GLB_RST_ST` and `GLB_RST_CON` verbatim and compare them with
   Armbian's 0x00000002 and 0x0000ffdf (driver/docs/nanopc-t6-mali.md);
   claim no meaning for a bit. Tells: whether WDT0 is clocked and stopped as
   the image finds it. Whether a WDT0 timeout resets the SoC from U-Boot's
   state is not decided by these reads alone (the rule in section 6).
4. **The watchdog and the eMMC.** `wdt list`, `mmc list`, `mmc dev 0` (selects,
   writes nothing), `mmc info`, `mmc part`, `ext4ls mmc 0:1 /`,
   `ext4ls mmc 0:1 /boot`. Never `mmc write`, `ext4write` or `saveenv`.
5. **The QoS words.** Only if step 2 shows PD_GPU on (reading an unpowered
   domain's block can fault the bus; this ordering is a safety assumption, not
   a measured fact): `md.l` of the five words (+0x08 to +0x18) of each of the
   four blocks at 0xfdf35000, 0xfdf35200, 0xfdf35400 and 0xfdf35600. Linux
   reads `PRIORITY` 0x80000000 and 0 in the other four words; what the image
   applies after the power-on is section 7.
6. **The RK806.** Only if `dm tree` shows the PMIC already probed: `pmic list`,
   `pmic dev <its name>`, `pmic dump`. Wanted: `POWER_EN0` (Linux and the image
   read 0x0f), `POWER_SLP_EN0` (register 0x06, Linux reads 0xe0),
   `BUCK1_CONFIG` (register 0x10, 0xa4), `BUCK1_ON_VSEL` (register 0x1a, 0x1c =
   675 mV; driver/rust/src/ip/rk806.rs:46-48, :179). Never a `regulator` command: `regulator
   value` and `regulator enable` write. Decides: whether DCDC1 is on, and for
   an off supply whether `BUCK1_ON_VSEL` covers 675 mV (`SupplyBelowOpp`).
7. **Leave.** `reset`. Never `bootm`, `booti` or `go`.

A command the build lacks answers "Unknown command", which is itself the
answer: on this build `clk dump`, `wdt list` and the three `pmic` commands
(section 4 (c)).

## 4. Measured U-Boot and eMMC facts

Source: the read-only ssh session "t6-reads", plan #346 (no `records/` directory
is named for it). Run under Armbian with nothing written, no kexec, no reboot.
No host name, address or partition UUID is recorded here.

(a) U-Boot, from the eMMC:

| Fact | Command that produced it |
|---|---|
| U-Boot is 2026.07_armbian, on the eMMC | `strings` over the U-Boot image read from the eMMC (a read to a pipe); `cat /proc/cmdline` for how Linux was started |
| The environment is never saved, so the compiled-in one is used | `fw_printenv` (absent, or without an environment location, so nothing to print); `strings` over the U-Boot image for the built-in default environment |
| `bootcmd` is `bootflow scan -lb` | `strings` over the U-Boot image |
| `boot_targets` starts `mmc1 mmc0 ...` (the prompt's `printenv` reads `mmc1 nvme mmc0 ...`: (c) and section 5) | `strings` over the U-Boot image |
| No `extlinux.conf` exists, only `boot.scr` | `lsblk -f`, then listing the mounted `/boot` |

At the prompt the eMMC is `mmc 0` ((c) below).

(b) The eMMC, from `lsblk -f`, `blkid` and `df`:

- The only ext4 partition is `mmcblk0p1`, with 10G free. `/boot` is a directory
  on it, not a partition of its own.
- The other partitions' types are in the same `lsblk -f` output of t6-reads;
  none is ext4. This note does not repeat their names, and no UUID.

Board state under Armbian, same session: the GPU sits at 300 MHz
(`CLKSEL_CON(158)` 0x1f24), vdd_gpu_s0 is enabled at 675 mV, PD_GPU is off.
This is the first row of the section 2 table.

(c) At the U-Boot prompt, 2026-11-12, by the tool of section 3 (record
`20261112-184729-t6-uboot-reads`). No MAC address, serial number or partition
UUID is recorded here.

| Fact | Command that produced it |
|---|---|
| U-Boot 2026.07_armbian; `bootcmd` is `bootflow scan -lb`, `bootdelay` 1, `boot_targets` is `mmc1 nvme mmc0 scsi usb pxe dhcp spi` | `version`, `printenv` |
| `kernel_addr_r` 0x02000000, `fdt_addr_r` 0x12000000, `scriptaddr` 0x00c00000, `loadaddr` 0xc00800 | `printenv` |
| DRAM banks at 0x200000 (0xefe00000 bytes), 0x100000000 (0x100000000 bytes) and 0x2f0000000 (0x10000000 bytes) | `bdinfo` |
| U-Boot itself is at the top of the first bank: `relocaddr` 0xefec1000, `fdt_blob` 0xedbd07e0, `sp start` 0xedbd07d0; below 4 GiB it reserves only 0xecbcd000-0xecbcffff and 0xecbd07d0-0xefffffff. The window 0x10000000-0x1fffffff is free | `bdinfo` |
| The eMMC is `mmc 0` (`mmc@fe2e0000`); `mmc@fe2c0000` is `mmc 1`. HS200, 8-bit, one GPT partition, the ext4 root (`mmc 0:1`) | `mmc list`, `mmc info`, `mmc part`, `ext4ls` |
| `/boot` holds Armbian's `Image`, `dtb`, `uInitrd`, `boot.cmd` and `boot.scr`, and no `yakogl` directory | `ext4ls mmc 0:1 /boot` |
| PD_GPU is off, its idle request clear: `PWR_GATE` 0x0000fff9, `BUS_IDLE_REQ` 0, `BUS_IDLE_ACK` and `BUS_IDLE_ST` 0x00021fff, `REPAIR_STATUS` 0xfff70001 | `md.l` |
| The GPU clock is on the SPLL: `CLKSEL_CON(158)` 0x00001f80 (mux 4, divider field 0, bit 14 clear). `CLKSEL_CON(159)` 0, `CLKGATE_CON(66)` 0x00000004 | `md.l` |
| The CPLL is at 1500 MHz in normal mode (`MODE_CON0` 0x00000545; `PLL_CON` words 0xfa, 0x42, 0, 0, 0, 0, 0x9c00); the GPLL at 1188 MHz (0xc6, 0x42, 0, 0, 0, 0, 0x9400) | `md.l` |
| U-Boot probes the RK806 (`pmic@0` under `spi@feb20000`) and all its regulators on every boot, before any command is entered | `dm tree` |
| The CRU driver is probed; the PMU and the QoS blocks have no probed driver; there is no watchdog device | `dm tree` |
| The build has no `setexpr`, `dcache`, `icache`, `clk`, `wdt`, `pmic` or `ext4write` command; it has `ext4size`, `ext4load`, `md`, `crc32`, `go` and `reset` | `help`; "Unknown command" for `clk dump`, `wdt list`, `pmic list` |

What these decide: the clock is section 1's **Move** case (SPLL, with the CPLL
at `SET_CPLL_HZ` in normal mode), so `gpu_clock_set` writes CPLL / 5. PD_GPU is
off, so the QoS words were not read. DCDC1's state was not read (no `pmic`
command).

(d) The measured hand-over from an image start (plan #408). Written
2026-11-28 by item handover-docs2 for uboot-s1c/s2c, and updated
2026-12-01 by item handover-docs3 for uboot-s1d/s2d, from the committed
logs only.

- uboot-s1c and uboot-s2c left no log slice (no
  `tools/cts/log/*-t6-uboot-s1c-*/` or `*-t6-uboot-s2c-*/`). Their reports
  say they stopped before any board change, for three causes: the adapter's
  one client slot held by the lease's own console server, no `T6_HAND`, and
  no fetch access to `origin` for preflight check (c).
- uboot-s1d (2026-11-30, images at main 7f8ef00ec, the lease route of
  driver/tools/uboot-t6/lease-route.md; log
  `tools/cts/log/2026-11-30-t6-uboot-s1d-7f8ef00e/`) reached the prompt
  on its second try and read `version`, `help`, `printenv` and `bdinfo`.
  The fifth command of the plan, `dm tree` (844 devices), stopped the
  adapter's stream (issue #11874). The reads run ended with code 5, the
  board left at the U-Boot prompt for a person (`T6_HAND` none). No image
  was started, so no `t6-uboot-go` record was made. `prompt-reads.py`
  types `dm tree` before the CRU, PMU, WDT0 and UART2 words, so none of
  them was read.
- uboot-s2d (gl_test, triangle, dEQP-GLES2 rows) did not start. It waits
  for t6_cold, t6_gpu, t6_fw and t6_submit to pass from U-Boot, and for the
  adapter stall to be fixed or worked around. It left no log slice.

| What | Value | Source |
|---|---|---|
| U-Boot version, environment, load window | **Measured, unchanged from (c)**: U-Boot 2026.07_armbian (built Oct 11 2026), `bootcmd=bootflow scan -lb`, `bootdelay=1`, `boot_targets=mmc1 nvme mmc0 scsi usb pxe dhcp spi`, environment "from nowhere". `bdinfo`: the same three DRAM banks, `relocaddr` 0xefec1000, `sp start` 0xedbd07d0. Below 4 GiB it reserves only 0xecbcd000-0xecbcffff and 0xecbd07d0-0xefffffff, so 0x10000000-0x1fffffff is free | s1d `20261130-184922-t6-uboot-reads/answers.txt` (`version`, `help`, `printenv`, `bdinfo`) |
| Prompt reads, the section 3 list with the section 6 gate words | stopped at `dm tree`, the fifth command; exit 5 | same record, `record.txt` |
| `CLKGATE_CON(15)` (0xfd7c083c), `PCLK_WDT0` bit 0 and `TCLK_WDT0` bit 1, decoded by the section 6 table | not read (planned after `dm tree`) | same |
| `GLB_RST_CON` (0xfd7c0c10), raw; Armbian 0x0000ffdf | not read | same |
| `GLB_RST_ST` (0xfd7c0c04), raw; Armbian 0x00000002 | not read | same |
| WDT0 `WDT_CR`, `WDT_TORR`, `COMP_PARAM_1`, `COMP_VERSION`, `COMP_TYPE` | not read (read only when both gates read open) | same |
| UART2 `LCR`/`USR` and its CRU clock select | not read. The lease opened the line at 1500000 and U-Boot answered at that rate | same; s1d `record.txt` |
| PD_GPU, `CLKSEL_CON(158)`, the CPLL at the prompt | not read again; the 2026-11-12 values of (c) are the only ones | same |
| `gpu_clock_set`: keep, move or refuse | not run (no image started). Predicted **move** from (c): SPLL, CPLL 1500 MHz normal | no t6_gpu or t6_cold go record from plan #408. The 2026-11-24 go records below carry `t6_gpu` PASS, but no log slice of them is in the tree |
| The supply read (RK806 `POWER_EN0`, DCDC1) and `PD_GPU` before `gpu_up` | not run. `PD_GPU` was off at the 2026-11-12 prompt (c) | same |
| WDT0 arm (`T6:A3`, predicted `period_ms` 22369 for TOP 13) and the feeder's first feed | not run | same |
| `CNTFRQ_EL0` at entry (`T6:A`) | not run | same |
| Return route (PSCI `SYSTEM_RESET` or WDT0), and `GLB_RST_CON` after a WDT0 return | not run, so section 6's WDT0 reset proof is still open | same |

Session 4 (below) adds the cells that one image start from U-Boot fills:
the WDT0 arm line, the feeder's first feed, `CNTFRQ_EL0` at entry and the
return route. The other cells above stay as they are.

The block is made by `tools/cts/t6-uboot-handover-summary.py` from a
session's `prompt-reads.sh --go` record (or `prompt-reads.py record` on the
lease route) and its `t6_cold` and `t6_gpu` go records. The first session
that gets past the reads replaces the "not read" and "not run" cells with
its output, and names its log slice under "Records (t6-uboot-go)" below.
Before it, the reads have to get past `dm tree`: either the adapter keeps
up with a burst, or the plan reads the `md.l` words before `dm tree` and
`clk dump` (a `prompt-reads.py` change; section 5).

Records (t6-uboot-go). The directories a measured value would rest on, all
the ones the tree names:

- `tools/cts/log/2026-12-13-t6-uboot-s4-fd155f8f/20261213-100300-t6-uboot-go-t6_cold` (t6_cold, uboot-s4 2026-12-13, main fd155f8f): in the tree, `T6_CONSOLE=lease`, verdict PASS, PSCI `SYSTEM_RESET`.

- `tools/cts/log/2026-12-14-t6-uboot-s6-d23072f9/20261214-095706-t6-uboot-go-t6_gpu` (t6_gpu, uboot-s6 2026-12-14, main d23072f9): in the tree, `T6_CONSOLE=lease`, verdict PASS, PSCI `SYSTEM_RESET`; slice `tools/cts/log/2026-12-14-t6-uboot-s6-d23072f9` (`t6-uboot`).

- `records/nanopc-t6/20261124-103406-t6-uboot-go` (t6_hello),
  `-103839-` (t6_gpu), `-104043-` (t6_mmu), `-104930-` (t6_fw),
  `-105135-` (t6_submit), `-212159-` (t6_cold), `-211350-` (triangle):
  `prompt-go.sh --go` runs of 2026-11-24, each `T6_ROUTE=uboot` verdict
  PASS (`75e9d471f:tools/cts/RESULTS.md`, "Mali: NanoPC-T6 on Zephyr (by U-Boot's
  `go`)"; driver/docs/nanopc-t6-display.md, step D9). The records are
  gitignored and no log slice of them is under `tools/cts/log/`, so this
  note takes none of their hand-over lines; they were before the section 6
  gate words and the UART2 reads joined the read list.
- `tools/cts/log/2026-11-t6-uboot-s1-cbb55860/` and
  `tools/cts/log/2026-11-25-t6-uboot-65af54b5/` (item uboot-s1, 2026-11-25):
  images staged and dry runs exit 0, then `prompt-reads.sh --go` exit 40
  (adapter `busy`), `stage.sh undo` exit 0; no reboot, no go record.
- uboot-s1b (2026-11-26): `console-check.sh` exit 6, no log slice.
- uboot-s1c, uboot-s2c: no log slice (above).
- `tools/cts/log/2026-11-30-t6-uboot-s1d-7f8ef00e/` (item uboot-s1d,
  2026-11-30, the lease route): `20261130-184632-t6-uboot-reads` (try 1,
  autoboot missed, exit 4, Linux back; written by hand) and
  `20261130-184922-t6-uboot-reads` (try 2, stopped at the prompt,
  `version` to `bdinfo` answered, no byte after `dm tree`, exit 5). These
  are reads records. No `t6-uboot-go` record was made: t6_cold, t6_gpu,
  t6_fw and t6_submit were staged under /boot/yakogl and not started.
- uboot-s2d: not started, no log slice.
- `tools/cts/log/2026-12-01-t6-uboot-s1e-95f312f6/` (item uboot-s1e,
  2026-12-01): `20261201-113400-t6-uboot-reads`, `version` and `help` only,
  stall after 11404 stream bytes, exit 5. No go record.
- `tools/cts/log/2026-12-04-t6-uboot-s2e-c9cd9fdd/` (item uboot-s2e,
  2026-12-04, measured on the NanoPC-T6, images at main c9cd9fdd2):
  `20261204-163732-t6-uboot-go` (gl_test try 1: autoboot missed, code 4,
  Linux booted; record.txt only) and `20261204-164107-t6-uboot-go`
  (gl_test try 2: prompt reached, `go` started the image, nothing of its
  output captured; judge code 10, `VERDICT gl_test FAIL (4 of 4)` with all
  four lines "missing", i.e. unread, not a failure the image printed).
  These are the first `t6-uboot-go` directories of plan #408 under a log
  slice, and they carry no hand-over line: the session was gl_test, not
  t6_cold, and the stream stopped right after `go`.

Hand-over state as of s2e (2026-12-04), per item, so a reader does not hunt:
every hand-over measurement of sections 1, 2, 6 and 7 is still **open**.
The WDT0 gate words (`CLKGATE_CON(15)` 0xfd7c083c, `GLB_RST_CON` 0xfd7c0c10,
`GLB_RST_ST` 0xfd7c0c04, WDT0 `WDT_CR`/`WDT_TORR`/`COMP_*`) were not read as
hex words in any session: s1d and s1e stopped before the first `md.l`, and
s2e ran gl_test, which reads none. `gpu_clock_set` keep/move/refuse,
the supply read (`POWER_EN0`), PD_GPU before `gpu_up`, `CNTFRQ_EL0` at
entry and the WDT0 arm line did not run from U-Boot (no t6_cold,
t6_gpu, t6_fw or t6_submit was started in any session of plan #408; the
predictions of the table above stand). `GLB_RST_*` after a WDT0 return is
open too: the s2e image's return route (PSCI `SYSTEM_RESET` or WDT0) is
not visible.

Session uboot-s2e (2026-12-04, measured on the NanoPC-T6; log slice above).
Step 0: Armbian answered over ssh, `/boot/yakogl` was already absent
(s1e's staging had been cleared by a person; no s1e fingerprint on the task
machine, so nothing to undo). gl_test was staged (5296856 bytes, crc32
3a92d3b0) and the route run twice:

- Try 1 (code 4): the lease's stream stopped at offset 5859, right after
  U-Boot proper's `Model:` line, before the autoboot line. Two
  `serial_expect` calls ended with the lease tool's own error "The operation
  timed out." (see below) and the three ctrl-u went out into the stopped
  stream; U-Boot autoboot ran and Linux booted (new boot_id). A line
  written over ssh afterwards arrived: the stream passes bytes again.
- Try 2: the autoboot route of lease-route.md step 3 worked again: `uclasses`
  matched at 11610, the key went out 31 bytes after the autoboot line
  and `=> ` followed at 11942. The five answers were as expected:
  `ext4size` (filesize 0x50d2d8), `ext4load` ("5296856 bytes read in 56 ms
  (90.2 MiB/s)"), `md.l 0x10000038` = 0x644d5241 (`ARMd`), `crc32` 3a92d3b0
  equals the host's. `go 0x10000000` printed `## Starting application at
  0x10000000 ...` at stream offset 12293-12335; no byte arrived after 12336.
  The board was back in Linux about 16:43:12 UTC, at most 17 s after `go`
  (boot_id new), far inside WDT0's 300 s lifetime: the image ended within
  seconds by a reset it caused itself. Whether that was PSCI SYSTEM_RESET
  or WDT0 is not visible. After the run the stream stayed stopped: a line
  written over ssh did not arrive and `serial_status` still said connected;
  the lease tools have no reattach.

So measured from U-Boot, for the first time: the route's load, magic and
CRC checks pass for gl_test and `go` starts the image, which returns to
Linux by itself. Not measured: any T6:A, gl_test or reset line, gl_test's
result, triangle and the dEQP-GLES2 rows (not run: the session stops at
the first failure, and no row image was built). `stage.sh undo` exit 0,
`/boot` matches the fingerprint
(`records/nanopc-t6/20261204-1637-s2e-c9cd9fdd/t6-boot.fingerprint`, on the
task machine that ran s2e).

Causes found by s2e: (1) the lease's adapter stream stops on bursts and does
not come back (stopped after U-Boot's banner in try 1 and right after
`go` in try 2; issues #11874, #11686): a gl_test console from U-Boot
cannot be captured on the lease route, which needs a lease reattach or an
expect-and-write call, as lease-route.md already says. (2) The lease tool's
`serial_expect` fails with "The operation timed out." well before its
120 s cap (also at 60 s); step 3's block should wait 25 s or less, repeated.
Issues A (reads-order stall), C (marker grep) and the autoboot route are
fixed by commits f85f45512 and the items reads-output-budget,
marker-uboot and autoboot-route (the autoboot route worked in s1e and s2e
try 2, the marker fix is host-tested); the `md.l`-first reads order and
total byte budget have still not run on the board, since s2e ran gl_test
only. Issue A stays open until a reads run passes `dm tree`'s position on
the board.

Session 3 (uboot-s3a 2026-12-08 and uboot-s3b 2026-12-12, measured on the
NanoPC-T6 through the lease console route; log slices
`tools/cts/log/2026-12-08-t6-uboot-s3a-d4d14d32/` and
`tools/cts/log/2026-12-12-t6-uboot-s3b-69fdd88c/`). Neither session made a
`t6-uboot-go` record: no image was started from U-Boot, so there is no go
record path to cite for session 3 (the records that exist are listed under
"Records (t6-uboot-go)" above). What each measured:

- s3a (images at main d4d14d32, reads record
  `20261208-053457-t6-uboot-reads/`): stream check passed (token seen),
  autoboot stopped on the first round, and `version` and the five PMU
  `md.l` words answered with the 2026-11-12 values: `PWR_GATE` 0x0000fff9,
  `BUS_IDLE_REQ` 0, `BUS_IDLE_ACK` 0x00021fff, `BUS_IDLE_ST` 0x00021fff,
  `REPAIR_STATUS` 0xfff70001. So PD_GPU is off at U-Boot's hand-over
  again (bit 0 of the gate word set), as in section 4 (c). The next word,
  `md.l 0xfd7c0578 1` (`CLKSEL_CON(158)`), stalled while its echo was being
  checked, before its CR: no byte came back for about 80 s with the lease
  reporting the line connected (issue #11874). The lease has no reattach,
  so the run ended with code 5 and one power cycle freed the board; Linux
  came back. After the cycle the stream carried the new boot up to
  `Starting kernel ...` and stopped again.
- s3b (images at main 69fdd88c, record
  `20261212-100500-t6-uboot-streamcheck/`): the stream check before the
  first reboot failed. The lease connection had carried no byte in either
  direction since it began (the board's UART2 transmit counter rose across
  the token, its receive counter stayed 0 over ssh), while the lease showed
  the adapter connected. The session stopped before any reboot: no U-Boot
  command was typed, nothing started, no power cycle.

Not measured from U-Boot, with the cause for each. `CLKGATE_CON(15)`
(0xfd7c083c, `PCLK_WDT0` bit 0 and `TCLK_WDT0` bit 1), `GLB_RST_CON`
(0xfd7c0c10), `GLB_RST_ST` (0xfd7c0c04), the WDT0 block words and the UART2
words: not read; s3a stopped at the sixth `md.l` before them and s3b never
reached the prompt. `CLKSEL_CON(158)` and the CPLL: not read again.
`gpu_clock_set` keep, move or refuse, the supply read (`POWER_EN0`),
PD_GPU before `gpu_up`, the WDT0 arm line and its first feed, `CNTFRQ_EL0` at
entry: not run, because t6_cold, t6_gpu, t6_fw and t6_submit were staged
(s3a) or built (s3b) but never started. How an image returns to Armbian
(PSCI `SYSTEM_RESET` or WDT0, or prompt-go exit 13 UNREAD): not seen, since
no image ran in session 3; the last view of a return is s2e's, above, and it
did not say which route. gl_test, triangle and the dEQP-GLES2 rows did not
run (s3b). The cause of every gap is the lease console, not a finding about
the board or the hand-over code: s3a's stall came after about 900 stream
bytes, below the 3000-byte answer budget of f85f45512, so the budget does
not prevent it. s3b showed the same lease dead from its first byte, with no
prior reboot and no large output, so earlier sessions' reading that a burst
stops the stream is not the whole cause (issue #11874). The `md.l`-first
reads order and the answer budget have now run on the board as far as the
sixth `md.l`; the stall came after that.

Two route facts from s3a. lease-route.md step 4a defines a stall after a CR;
this stall came during the echo check of a typed command, before its CR, and
is treated as the same stall (board at the prompt, code 5, freed by one
power cycle). A line written to Armbian's console is a diagnostic, not a run.
The next session needs a lease whose connection works in both directions:
the stream check (a token written over ssh, seen on the lease, and the
`/proc/tty/driver/serial` counters) proves it in under a minute, before any
reboot.

Session 4 (uboot-s4 2026-12-13, images at main fd155f8f, measured on the
NanoPC-T6 through the lease console route; log slice
`tools/cts/log/2026-12-13-t6-uboot-s4-fd155f8f/`). It is the first session
with a `t6-uboot-go` record whose image ran to its verdict from U-Boot:
`tools/cts/log/2026-12-13-t6-uboot-s4-fd155f8f/20261213-100300-t6-uboot-go-t6_cold/` (`record.txt`, `image.log`, `verdict.txt`). Run 1, t6_cold: the
stream check passed, autoboot was stopped on the first round, the five load
commands (`ext4size`, `printenv filesize`, `ext4load`, `md.l`, `crc32`)
answered as expected, `go 0x10000000` started the image. Values read from
that record (all `image.log`):

- `CNTFRQ_EL0` at entry (`T6:A`): 24000000. `SCTLR_EL2` before `go`'s own
  turn-off (`T6:G`): 0x30c51835, after: 0x30c50830 (MMU and caches off, as the
  entry intends). `HCR_EL2` 0x22 and `VBAR_EL2` 0xefec3800 as U-Boot left them.
- WDT0 arm (`T6:A3`): rc 0, `CR` 0x00000009, `period_ms` 22369, as predicted
  for TOP 13. `t6: WDT0 armed`: `CR` 0x00000008 -> 0x00000009 (was
  stopped), `TORR` 0 -> 0x0000000d, `COMP_PARAM_1` 0x10000ac0,
  `COMP_VERSION` 0x3131302a. The block answered, so WDT0's registers were
  readable when the image armed it. The line does not say whether the image
  had to open `CLKGATE_CON(15)`'s gates itself, so the gate state U-Boot hands
  over is still not read.
- The feeder's first feed: 1113 ms; it fed throughout (`image.log`).
- Return route: PSCI `SYSTEM_RESET` at 31743 ms (`t6: t6_cold done: PSCI
  SYSTEM_RESET`), Armbian back with a new boot_id. The image did not return
  by WDT0, so section 6's WDT0 reset proof is still open.
- The GIC: `ICC_AP1R0_EL1` 0, `ICC_BPR1_EL1` 3 as found; `GICD_TYPER`
  0x007b040f, `GICR_TYPER` 0x21, `GICR_ISACTIVER0` 0, no INTID active
  (the ICACTIVER writes are in `image.log`).
- Display from U-Boot's state: PD_VOP/PD_VO1 powered and usable, the chain
  returned rc 0 in 325 ms, no underflow, no bus error, `t6_cold: PASS`
  (the table is in `image.log`).

Run 2, t6_gpu: staged, dry run ok, but the step 2.0 token did not come back.
The lease's stream had stopped inside Linux's boot output after run 1 (last
byte at offset 20711; `ttyS2` tx advanced across the token, rx did not on the
board's side), the same loss as s1e, s2e and s3 (issue #11874, lease side).
The session stopped before the reboot: no U-Boot command, no power cycle,
`stage.sh undo` exit 0, `/boot` stock. Record
`tools/cts/log/2026-12-13-t6-uboot-s4-fd155f8f/20261213-100531-t6-uboot-streamcheck/`.

Not measured from U-Boot after s4: `CLKGATE_CON(15)`, `GLB_RST_CON`,
`GLB_RST_ST` and the UART2 words at the prompt (no prompt reads run in s4);
`gpu_clock_set` keep, move or refuse; the supply read; PD_GPU before
`gpu_up`; the QoS words (section 7); t6_gpu, t6_fw, t6_submit, gl_test and
triangle from U-Boot. The next session needs a new console connection (one
run per connection after a loss); t6_gpu is its first run.

Session 6 (uboot-s6 2026-12-14, images at main d23072f9, measured on the NanoPC-T6 through the lease console route; log slice `tools/cts/log/2026-12-14-t6-uboot-s6-d23072f9/`, name `t6-uboot`). The slice's go record is `tools/cts/log/2026-12-14-t6-uboot-s6-d23072f9/20261214-095706-t6-uboot-go-t6_gpu/` (`t6-uboot-go`, `t6_gpu`: `record.txt`, `image.log`, `verdict.txt`, `handover-summary.txt`), and three stream checks `20261214-100011-t6-uboot-streamcheck`, `20261214-100315-t6-uboot-streamcheck`, `20261214-101920-t6-uboot-streamcheck`. Run 1, t6_gpu, first console connection: the stream check passed, autoboot stopped on the first round, the five load commands answered as expected, `go 0x10000000` started the image. It is the first `gpu_up` from U-Boot's state. What it measured is in sections 1, 2, 6 and 7 above: `gpu_clock_set` **move** (`CLKSEL_CON(158)` 0x00001f80 -> 0x00001f24, 300 MHz from CPLL 1500 MHz), vdd_gpu_s0 already on at 750 mV (enable not sent), PD_GPU off at hand-over and on after 5 us, `GPU_ID` 0xa8670005, soft reset and L2 ok, `LinuxZero` QoS applied, WDT0 armed (`CR` 0x8 -> 0x9, period 22369 ms), return by PSCI `SYSTEM_RESET` at 652 ms with Armbian back (new boot_id). Verdict `VERDICT t6_gpu PASS`; `prompt-go.py judge` stopped with exit 10 only because the saved transcript holds no Linux login (the stream died first), and the route counted it as passed with the new boot_id.

Not measured from U-Boot after s6: `CLKGATE_CON(15)`, `GLB_RST_CON`, `GLB_RST_ST` and the UART2 words at the prompt (no prompt reads in s6); the DCDC1 ramp; the WDT0 reset proof (a return by WDT0); the QoS words before the write; t6_fw, t6_submit, gl_test, triangle and any dEQP row from U-Boot (not started).

Why the session stopped (issue #11874, lease side, same as s4): after run 1 the stream's last byte was at offset 20692, inside Linux's boot output (s4: 20711). Three new console connections, taken about 1, 4 and 20 minutes later, carried no byte from their start (the step 2.0 token, written over ssh to the board's console UART, was sent in full by `ttyS2`, tx advanced, and never arrived); two of the three negotiated RFC 2217 at 1500000 and one stayed raw. Idle time alone did not revive the adapter. The board stayed in Armbian with `/boot` stock after each `stage.sh undo`; no reboot, no U-Boot command, no power cycle after run 1. Both s4 and s6 lost the stream near the same byte position, which fits a buffer in the adapter side rather than a time, but one more run at another position is needed to say so.

Session 7 (uboot-s7 2026-12-14, images at main 65de418a, measured on the NanoPC-T6 through the lease console route; log slice `tools/cts/log/2026-12-14-t6-uboot-s7-65de418a/`, name `t6-uboot`). The slice holds five console connections: three stream checks (`20261214-205031-t6-uboot-streamcheck`, `20261214-210327-t6-uboot-streamcheck`, `20261214-210735-t6-uboot-streamcheck`) and two go records, `20261214-210428-t6-uboot-go-t6_fw` (`record.txt`, `image.log`, `verdict.txt`, `answers.txt`, `uart.log`) and `20261214-210819-t6-uboot-go-t6_submit` (`record.txt`, `answers.txt`, `uart.log`; no `image.log` or verdict, the image never started).

- **t6_fw ran from U-Boot's `go` and passed** (go record `t6-uboot-go-t6_fw`). The stream check passed, autoboot stopped on the first round, the five load commands answered as expected, `go 0x10000000` started the image, and `VERDICT t6_fw PASS` came from `t6-verdict.sh` (route `uboot`). The image returned by PSCI `SYSTEM_RESET` at 453 ms (0 feeds, no first-feed line) and Armbian came back with a new boot_id. `prompt-go.py judge` stopped with exit 10 only because the saved transcript holds no Linux login (the stream died first); the route counts it as passed with the new boot_id. With s6's t6_gpu, **t6_gpu and t6_fw have now both passed from U-Boot**.
- **What t6_fw's `image.log` printed from U-Boot's state.** `T6:A` `CNTFRQ_EL0` 24000000; `T6:G` go entry: `SCTLR_EL2` 0x30c51835 -> 0x30c50830 (MMU and caches off), 0x10000000-0x20000000 cleaned and invalidated. WDT0: `CR` 0x00000008 -> 0x00000009 (was stopped), `TORR` 0x0 -> 0xd, `CCVR` 0x1ffffff3, `COMP_PARAM_1` 0x10000ac0, `COMP_VERSION` 0x3131302a, period 22369 ms (TOP 13), `T6:A3` rc 0: the same arm line as s4 and s6. GIC: `ICC_AP1R0_EL1` 0, `ICC_BPR1_EL1` 0x3 as found; no INTID active, 16 words written to ICACTIVER. Z3 firmware boot on the GPU powered from U-Boot's state: rc 0 step 0 in 4 ms, `GPU_ID` 0xa8670005, `SHADER_PRESENT` 0x50005, `MMU_FEATURES` 0x2830, firmware image version 0x01050000 (7 sections loaded, 1 protected skipped), `MCU_STATUS` 0 -> 1 in 43 us, GLB version 1.5.0, init request 0x40e acked 0x10e in 29 us, PING acked in 5 us. t6_fw prints no clock, supply or PD_GPU line of its own; those are t6_gpu's (session 6, sections 1 and 2). So the Z3 firmware boot is measured from U-Boot's hand-over (move, supply on, PD_GPU powered by `gpu_up`), the first time Z3 ran on a GPU not left powered by Linux.
- **t6_submit did not start** (go record `t6-uboot-go-t6_submit`, `prompt-go.py judge` exit 5, STOP: the transcript leaves the route). After the stream check and the reboot, autoboot stopped, the first command (`ext4size`) was answered, and the stream stopped at the U-Boot prompt after 6152 bytes on the connection, with no echo of the second command and no large answer before it. The lease opened a new connection by itself; one ctrl-c drew `<INTERRUPT>` and a fresh prompt, so U-Boot still answered, but the dropped line made `check` say `reset` (exit 4). `reset` was typed, its echo came back and its CR was written; no byte followed and the board did not answer over ssh in the five minutes after. It is outside Linux and needs a person: not rebooted again, not reset from outside, not retried, no `go` entered. Whether the CR reached the board is not known (still at the prompt with `reset` typed, or reset without reaching Armbian).
- **State left.** `/boot/yakogl/t6_submit.bin` is staged and `stage.sh undo` was not run (it needs Armbian); it had exited 0 after every earlier staging. The stock `/boot` fingerprint file stayed in the session's gitignored record directory on the task machine; its sha256 (`ccfd6ab1...`, the full value in the t6_submit `record.txt`) is the reference. Once Armbian is back, `stage.sh undo` without the file removes `/boot/yakogl` and exits 4 (stock files not compared); the stock files can be compared by hashing stage.sh's own listing output against that sha256.
- **Not measured from U-Boot after s7**: `CLKGATE_CON(15)`, `GLB_RST_CON`, `GLB_RST_ST` and the UART2 words at the prompt (no prompt reads); the DCDC1 ramp; the WDT0 reset proof (t6_fw returned by PSCI before the feeder's first feed); the QoS words before the write; t6_submit, gl_test, triangle and every dEQP row from U-Boot (not started or not built; the machine had no `DEQP_WORK`). The sign-off needs gl_test from U-Boot and stays open.

Session 8 (uboot-s8 2026-12-15, images at main 4d948036, measured on the NanoPC-T6 with `nanopc-t6`, `nanopc-t6-console` and `nanopc-t6-power` leased together; log slice `tools/cts/log/2026-12-15-t6-uboot-s8-4d948036/`, name `t6-uboot`, result none). **It measured no hand-over value and ran no image.** t6_submit, gl_test and triangle built (exit 0) and `preflight.sh` (`T6_CONSOLE=lease`, `T6_HAND=none`, `T6_POWER=lease:nanopc-t6-power`) was ok, but step 2.0's stream check stopped the session on two connections, both before the reboot:

- Connection 1 (`20261215-034100-t6-uboot-streamcheck`): the lease could not open a connection to the serial adapter at all (`serial_status` "connecting to the adapter timed out", `serial_read` 5 s and 30 s the same). No token could be written.
- Connection 2 (`20261215-034212-t6-uboot-streamcheck`), about two minutes later: RFC 2217 negotiated at 1500000 8N1, `connected`, but the stream was empty from offset 0; the 39-byte token left `ttyS2` (tx 256245 -> 256284) and did not arrive in 10 s.
- No third connection was tried (the loss is in the adapter, not the lease). `stage.sh undo` exit 0 after each staging, `/boot` stock, no reboot, no power cycle, nothing typed on the line; the board stayed in Armbian and needed no person. This is the safe outcome of the stream-check gate (and of R1/F4: the power lease was held but not needed).
- There are no go records from s8: t6_submit, gl_test, triangle and every dEQP row from U-Boot are not run (the machine also had no `DEQP_WORK`). The hand-over values still unmeasured from U-Boot are those listed after s7, plus everything t6_submit onward prints.
- Stream loss (#11874): s8 adds a stage earlier than before: after `console-burst-probe`'s 248 KB burst the adapter first refused TCP connections, then accepted one that carried no byte (like s7's connection 4). No reboot happened in between, so the loss does not need a reboot or a Linux boot output. This agrees with the burst cause confirmed by `console-burst-probe` (see "Most likely cause" below, which is now the confirmed burst cause; the idle cause is still open). Slice: `tools/cts/log/2026-12-15-t6-uboot-s8-4d948036/`. The older s7 sentences "Cause attribution is still not proven" and "one more run at another position is needed" are the record of that point in time; read them with this block. The next session must not run until the farm has fixed the adapter (F1 to F3); running it before repeats s8.

State after session 8 (read-only `console-alive-check`, no reboot, no board write): on a fresh `nanopc-t6-console` lease, and again after about 16 minutes idle, the console carried no byte; the lease still reported it connected, and the board stayed in Armbian with `/boot` stock. Two causes are kept apart. The **burst cause is confirmed** (`console-burst-probe`: alive before a burst, dead after about 248 KB at 1500000 baud). The **idle cause is unproven**: no fresh-connection idle test ran on a live adapter, because the adapter has not been alive since the burst. Nothing was measured on hardware after s8, so every hand-over value still unmeasured after s7 stays unmeasured (`CLKGATE_CON(15)`, `GLB_RST_CON`, the WDT0 gate reads, and everything t6_submit onward prints). Before session 9 the farm must fix the adapter: F1 (a wired USB-UART as `nanopc-t6-console`), or F2 (the bridge's firmware), plus F3 (the console server sees a dead link instead of reporting "connected"); F4 (`nanopc-t6-power` leased) is already in the route. The host tools for the lease route have merged (preflight, prompt-go and prompt-reads with a power lease, `t6-uboot-rows.sh`, `t6-uboot-log.sh --slice`, the summary's `--handover-from`, `console-check.sh`); session 9 waits only for the adapter. Slice: `tools/cts/log/2026-12-15-t6-uboot-s8-4d948036/`.

Console stream loss (issue #11874), what s7 adds:

- (a) A stall at the U-Boot prompt after only 6152 bytes on the connection, and a 5-byte answer before it: no burst, so "a long answer stops the adapter" (s1d, s1e) is not the only way.
- (b) A live connection died after 12 minutes idle (stream-check connection 2: carried the token, then nothing, with no reboot between).
- (c) A dead connection is dead in both directions (connection 1: the token written over ssh never arrived, and a ctrl-u written through the lease did not reach the board's UART rx counter) while the adapter still negotiates RFC 2217 and `serial_status` says connected.
- (d) After every run the stream dies inside Linux's boot output, at a different offset each time: 18125 here (s6 20692, s4 20711).
- (e) The connection taken right after a silent one carried bytes, both times (connection 3 after 2, connection 5 after 4), while connections 1, 2 (later) and 4 did not; idle time is not the cure, and a fresh connection is not reliably good either.
- (f) During the t6_submit stall the lease reconnected by itself and the stream came back for 21 bytes (`<INTERRUPT>` and a prompt) and then stopped again.
- (g) Without a leased power-cycle resource (`T6_HAND=none`), any stall between the reboot and `go` strands the board at U-Boot's prompt or outside Linux; this is the s7 failure, and it happened on the second image of the session. That risk is a property of the route, not of the board: nothing in the farm can recover the board without a person.

Cause attribution was not proven by these records alone (the `console-burst-probe` result below settles the burst cause): both directions dying while RFC 2217 still negotiates points at the adapter or the lease's connection, not at U-Boot or the board (the board's UART tx counter advanced and U-Boot answered a ctrl-c), but which of the two is the open question.

Console stream loss (issue #11874), the cause the later analysis names and the redesign:

- **Cause, confirmed for bursts: the serial adapter behind `nanopc-t6-console`**, an ESP32-C3 serial-over-tailnet bridge on Wi-Fi, not U-Boot, the board's UART or the lease's connection handling. It stops passing bytes in both directions and the lease server does not notice. `console-burst-probe` (a no-reboot probe on the console stream) has run: the stream was alive before a burst and dead after about 248 KB at 1500000 baud with no flow control; the lease server still reported the console as connected; a repeat token about 16 minutes later was still lost. With no reboot in between, the burst cause is confirmed. The idle cause is **still unproven**: one fresh-connection idle test remains open. Session 8 (slice `tools/cts/log/2026-12-15-t6-uboot-s8-4d948036/`) then stopped at step 2.0 on two connections with the adapter dead.
- **Evidence.** (1) The 2026-11-12 run through a different path (`records/nanopc-t6/20261112-184729-t6-uboot-reads`, the prompt reads) carried every prompt command and Linux's boot up to the login. (2) In every dead stream check the board's `ttyS2` sent the whole token (s3b `20261212-100500`, s4 `20261213-100531`, s6 `100011`, `100315`, `101920`, s7 `205031`, `210735`; slices `tools/cts/log/2026-12-12-t6-uboot-s3b-69fdd88c`, `2026-12-13-t6-uboot-s4-fd155f8f`, `2026-12-14-t6-uboot-s6-d23072f9`, `2026-12-14-t6-uboot-s7-65de418a`). (3) U-Boot answered ctrl-c after a stall (s7 `20261214-210819`, the t6_submit record). (4) During a stall the adapter answered a direct TCP probe with "busy: another client is connected" (s1d `20261130-184922`, slice `tools/cts/log/2026-11-30-t6-uboot-s1d-7f8ef00e`). (5) Bytes written from the lease did not reach the board either (`ttyS2` rx unchanged). (6) Stalls follow bursts at 1500000 baud with no flow control, or idle periods. (7) "A new lease per image" did not help (s6, s7), so the lease is not the cause and that route is disproven as a fix.
- **Consequence for the route.** Until the adapter is replaced or fixed, any session that reboots into U-Boot can lose the console between the reboot and `go`, and without a power lease nothing recovers the board without a person (s7 ran with `T6_HAND=none` while `nanopc-t6-power` was free). Not retrying more, not a lease per image and not smaller reads is a fix: they only move the stall.
- **Redesign** (farm and person work, drafted as issues; not workarounds):
  - **F1**: a wired 3.3 V USB-UART on a farm node, served as `nanopc-t6-console` in place of the Wi-Fi bridge. This is the root fix.
  - **F2**: the adapter's firmware fixed (flow control or buffering, a dead-link reset), only if F1 is impossible.
  - **F3**: the console server detects a dead serial link (no bytes in either direction while the board is known to send) and reconnects, so a stall is seen by the lease instead of reported as "connected".
  - **F4**: every U-Boot-route session leases `nanopc-t6-power`, so a stall is recovered by a power cycle without a person.
  - **R1** (repository, item `r1-power-lease`): the route's preflight refuses a reboot-to-U-Boot session with no power lease and no person at the switch. It is a recovery path, not a fix for the loss.
- `nanopc-t6-2` has no console wired, so the U-Boot route stays on `nanopc-t6`.

## 5. The proposed ext4load route

U-Boot's default boot is `bootflow scan -lb`, which walks `boot_targets`, finds
a bootable partition and runs its `boot.scr` (Armbian's). The image reaches the
CPU the way the Verdin route does (docs/standalone-boot.md):

1. `ext4load mmc 0:1 <addr> /boot/yakogl/<image>.bin`. Partition 1 is the only
   ext4 partition and `/boot` is on it.
2. Then `go <addr>` or `booti <addr> - <fdt>`.

Which applies: the Z images are flat binaries linked at one fixed physical
address, with `CONFIG_AARCH64_IMAGE_HEADER` (kexec_zephyr.c:537-541 refuses an image
without the arm64 Image header; nanopc_t6.dts:52-58: `zephyr,sram` is 256 MiB at
0x10000000; nanopc-t6.sh:125-128 the same window). So:

- `go 0x10000000` is the route: it jumps to the first byte, the header's branch,
  with no device tree and no relocation. The load address must be the link
  address, 0x10000000.
- `booti` also accepts an image with the header, but it wants a device tree and
  may relocate to the header's text offset; the image has no tree and is linked
  to a fixed address, so `booti` adds risk for no gain. Use it only if `go`
  is refused.

What has to happen besides the two commands (section 6):

- the image must not run on stale cache contents: the Verdin route flushes and
  disables the data cache before `go` (standalone-boot.md:78);
- a watchdog the image can feed must be armed: U-Boot runs none and the Linux
  watchdog that covers kexec runs does not exist (standalone-boot.md:85).

No one-shot variable is needed: U-Boot's environment is never saved, so after
the image's reset `bootcmd` is `bootflow scan -lb` again and boots Armbian.

On this U-Boot build neither can be a U-Boot command: it has no `dcache`,
`icache` or `wdt` command (section 4 (c)). So the image does both itself, and
the commands are entered by the runner on the UART, each answer checked on the
host: `ext4size`, `ext4load` to 0x10000000, `md.l` of the `ARM\x64` magic at
byte 56, `crc32` of the loaded bytes against the host's, `go 0x10000000`
(driver/tools/uboot-t6/README.md, "The route"; issue #4627): `stage.sh` puts
the image under /boot/yakogl, `prompt-go.sh` and `prompt-go.py` type and
check the commands, `go`, record the image's output and judge it with
`t6-verdict.sh` (`T6_ROUTE=uboot`). It ran on the board on 2026-11-24
(seven images, verdict PASS each; section 4 (d)), the tool typing the
commands; U-Boot starting an image by itself has not run. (The
script draft t6-zephyr.cmd, which needed `setexpr`, `icache` and `dcache`,
was removed.)

Board sessions (plan #408, item uboot-s1, issue #4627). Up to uboot-s1c,
none of plan #408's sessions reached the prompt (the earlier `prompt-go.sh`
runs of 2026-11-24 did: section 4 (d), "Records (t6-uboot-go)").
uboot-s1d was the first to reach it (below). The three attempts
of 2026-11-25 (at cbb55860 and 65af54b5, where
t6_cold, t6_gpu, t6_fw and t6_submit were staged with `stage.sh` and every
dry run of `prompt-reads.sh` and `prompt-go.sh` exited 0, then `stage.sh
undo`; and again on main 35c98f25) stopped at the same cause, before
anything was written to U-Boot or the board was rebooted: the serial
adapter has one client slot, and the farm's console server for the serial
lease holds it, opened at the adapter's stored 115200 baud. The T6's console
runs at 1500000, so a line written to UART2 from Armbian reaches that server
as 3 bytes of garbage, and a direct open for `t6-uart-rfc2217.py` (what
`prompt-reads.sh --go` and `prompt-go.sh --go` use) is answered `busy:
another client is connected` (exit 40). An RFC 2217 SET-BAUDRATE sent
through the console server's write is escaped as data, as it should be, and
leaves the line at 115200. The KVM's HDMI does not help: this U-Boot writes
`stdout=serial,vidconsole` but reads only the serial line (no `usbkbd` in
its compiled-in environment, read from the eMMC image under Armbian). So
nothing of sections 1, 2, 6 and 7 has been measured from U-Boot's state.
The next session needs one of: the console lease opened at 1500000, the
adapter's stored baud set to 1500000 (its own shell, `baud 1500000`), or the
slot left free for `t6-uart-rfc2217.py`; and a `T6_HAND`. A session runs
`driver/tools/uboot-t6/console-check.sh` first: it writes one line to
`/dev/ttyS2` from Armbian and reads it back on `T6_UART`, before anything is
rebooted. Exit 0 is the console read at 1500000; 6 is the slot busy, 8 the
adapter not confirming 1500000, 10 bytes that are not the line (another
rate).

Session uboot-s1d (2026-11-30, images at main 7f8ef00ec, the lease route
of driver/tools/uboot-t6/lease-route.md; log
`tools/cts/log/2026-11-30-t6-uboot-s1d-7f8ef00e/`) was the first of plan
#408's sessions to reach the prompt. The lease now opens the line at
1500000. Three things were found:

- The space that stops autoboot has to go out in the same tool-call block
  as the `serial_expect` that sees the autoboot line. One model turn is
  longer than `bootdelay` 1 s. Try 1 waited for U-Boot proper's banner and
  still missed. Try 2 used one block and stopped at `=> `. lease-route.md
  step 3 now says so.
- `prompt-go.sh` refused every probe image built after a6957f560 (exit 3):
  its marker grep also matched the feeder's `yakogl-wdt: nanopc_t6 first
  feed at %lld ms`. It now takes only the arm marker (selftest.sh).
- `version`, `help`, `printenv` and `bdinfo` answered as in section 4.
  U-Boot 2026.07_armbian, `bootcmd=bootflow scan -lb`, `bootdelay=1`,
  "Loading Environment from nowhere", nothing reserved in
  0x10000000-0x1fffffff. Then `dm tree` (844 devices): after its CR the
  lease delivered no byte for about 15 minutes, and a ctrl-c drew no
  answer. The adapter still held the lease's slot. In try 1 the same
  stream had shown nothing of the kernel's boot output and came back
  afterwards. A large burst stops the adapter's stream (issue #11874).
  The run is code 5: the board is at the U-Boot prompt and needs a
  person.

So sections 1, 2, 6 and 7 are still not measured from U-Boot's state.
Until the adapter keeps up with a burst, a reads run has to do without
`dm tree` and `clk dump`, or a person has to stand by the power switch.
`prompt-reads.py` types `dm tree` fifth, before every `md.l`, and decides
`pmic dump` from its answer. A reads run that is to get the gate words
past the stall needs the `md.l` words first and `dm tree` and `clk dump`
last, or left out. That is a code change to `prompt-reads.py` and its
replay self-test, not done here. After a stall the adapter stays silent
across the next reboot too, so it has to be reconnected before the next
boot is watched. When s1d's turn ended the board was at the U-Boot prompt,
t6_cold, t6_gpu, t6_fw and t6_submit were still staged under /boot/yakogl
(`stage.sh undo` once Armbian is back), and the lease still reported the
line connected. uboot-s2d did not start (section 4 (d)).

Update, session uboot-s1e (2026-12-01, images at main 95f312f6, the lease
route; log `tools/cts/log/2026-12-01-t6-uboot-s1e-95f312f6/`; measured on the
NanoPC-T6): lease-route step 3 stopped U-Boot's autoboot on the first try and
`version` and `help` answered (help's answer ended at stream offset 11404).
The console then stalled after 11404 stream bytes, on the write of
`printenv` (written without CR): no echo and no byte for 5 min 30 s, the
lease still reporting the line connected at 1500000, and the lease's tools
have no reattach, so the run ended with prompt-reads exit 5 (stall). Cause:
the adapter's stream stopped passing bytes after a long answer, as in s1d
(there during `dm tree`, issue #11874); the plan had put `printenv`, a
large answer, before the `md.l` words, and the stop is attributed to the
cumulative answer size, which the record does not prove. The fix is item
reads-output-budget, landed as f85f45512 (`md.l` words first, `printenv`
in the bounded large-output set, a total answer-byte budget for `next`);
it has not been run on the board. Measured by s1e: only `version` and
`help`. Nothing of sections 1, 2, 6 and 7 was measured (0 of 18 hand-over
`md.l` words, no image started: t6_cold, t6_gpu, t6_fw and t6_submit did
not run), so clock keep/move/refuse, the supply read, PD_GPU and the WDT0
gates stay unmeasured. The board was left at U-Boot's prompt with
`/boot/yakogl` staged and needed a person's power cycle; staging is undone
with `stage.sh undo` once Armbian is back. uboot-s2e did not repeat the reads; session 3 (below section 4 (d)) tried them again.

Board state after s1e (read over ssh only, nothing written to the board or its
console; from commit 901d277b7, whose message and `record.txt` in the s1e log
hold it): checked on 2026-12-01 20:15 UTC and again on 2026-12-02 10:40 UTC.
The board answered both times and was back in Armbian (kernel 6.18.55,
up 18 min, then 5 h 22 min). `/boot/yakogl` still held the four s1e images
(t6_cold, t6_gpu, t6_fw, t6_submit, sha256 equal to the log's `SHA256SUMS`), so
the staging was not undone and the session was not run again. The second check
found no `t6-boot.fingerprint` of s1e on the task host that made it; the record
does not say whether `T6_RECORD_DIR` was set there, and the first check says the
fingerprint stayed on the s1e run's own task host. So `stage.sh undo` had no
fingerprint to work from on that host, and the staging had to be cleared by a
person (undo where the fingerprint is, or removing `/boot/yakogl` by hand).
Also seen: `/boot/armbianEnv.txt` rewritten 2026-12-02 02:00 UTC, not by
`stage.sh`, still with `verbosity=7`. No later check is recorded; this is the
last known state; uboot-s2e's first step found `/boot/yakogl` already absent, and s3a and s3b each found it absent too.

Update, session uboot-s1b (2026-11-26): `console-check.sh` ran on the board
for the first time and behaved as documented: exit 6 (slot busy), the board
read correctly as a NanoPC-T6 with `/dev/ttyS2` at 1500000. Nothing was
rebooted; no `t6-uboot-s1b` log slice exists, and no session of plan #408
made a `t6-uboot-go` record (a `prompt-reads.sh --go` or `prompt-go.sh --go`
record directory); the 2026-11-24 ones are listed in section 4 (d). A
second blocker is the farm's "never reboot" rule for the
T6 resource, which conflicts with these runners, whose job is to reboot the
board into U-Boot; the owner has to settle it, and a `T6_HAND` must be set.
Session uboot-s2 (gl_test, triangle, dEQP rows) did not run: it needs s1b
first, its images rebuilt at one origin/main commit and each copied to
`<probe>.bin` before staging (`stage.sh` stages a file under its own name).
The serial lease's registration now gives the stored baud 1500000 and a raw
TCP stream with a shell prompt, and RFC 2217 at 1500000 for the session only;
`console-check.sh` has to confirm that before a reboot. Measured at the
prompt since 2026-11-12: only uboot-s1d's `version`, `help`, `printenv`
and `bdinfo` of 2026-11-30, which match section 4 (c) (uboot-s1c and
uboot-s2c stopped before any board change, section 4 (d)). Section 4 (c)
holds the only CRU and PMU words read from U-Boot. A session's measured block comes from
`tools/cts/t6-uboot-handover-summary.py` run on its `t6-uboot-go` record.

Load addresses, from source (U-Boot v2026.07, file:line), and confirmed on the
board twice:

- by the read-only uboot-addrs measurement (plan #346; no `records/` directory
  is named for it, as for t6-reads in section 4): the default environment
  compiled into the booted binary, read with `strings` from the package's
  `u-boot-rockchip.bin` (linux-u-boot-friendlyelec-rk3588-current 26.8.10,
  U-Boot 2026.07_armbian), whose md5 `82927ed6…` equals the eMMC copy read at
  sectors 64 to 22799, so the strings in the package are what the board boots;
- by `printenv` at the prompt on 2026-11-12 (section 4 (c)).

All eight values below and `loadaddr` match in both reads, and `bootcmd` is
`bootflow scan -lb` (`CONFIG_BOOTCOMMAND`) in both. No environment was saved
over these compiled-in values: the config has `CONFIG_ENV_IS_NOWHERE=y` and
`CONFIG_ENV_IS_IN_SPI_FLASH=y` together, and the board's U-Boot printed
"Loading Environment from nowhere... OK" at both boots of the 2026-11-12 run
(the record's uart.log). `boot_targets` differs between the two reads: the
uboot-addrs read gave `mmc1 mmc0 nvme scsi usb pxe dhcp spi` (the source's
default, include/configs/rockchip-common.h:17), the prompt's `printenv` gives
`mmc1 nvme mmc0 scsi usb pxe dhcp spi`. The prompt's value is the one U-Boot
used; why the two differ is not checked. The route does not use
`boot_targets`. The board's defconfig selects the config name `rk3588_common`
(arch/arm/mach-rockchip/rk3588/Kconfig:443-444), and its
`ENV_MEM_LAYOUT_SETTINGS` (include/configs/rk3588_common.h:20-31) sets:

- `scriptaddr` 0x00c00000 (:22) and `pxefile_addr_r` 0x00e00000 (:25);
- `kernel_addr_r` 0x02000000 (:26) and `kernel_comp_addr_r` 0x0a000000 (:27), with
  `kernel_comp_size` 0x8000000 (:31), so the decompression area ends at 0x12000000;
- `fdt_addr_r` 0x12000000 (:28), `fdtoverlay_addr_r` 0x12100000 (:29) and
  `ramdisk_addr_r` 0x12180000 (:30);
- the header sets no `loadaddr`, but the compiled-in environment carries
  `loadaddr=0xc00800`, equal to `CONFIG_SYS_LOAD_ADDR`
  (configs/nanopc-t6-rk3588_defconfig:13). U-Boot's RAM starts at 0
  (rk3588_common.h:14).

The Z image's link address is 0x10000000, the 256 MiB window
0x10000000-0x1fffffff: nanopc_t6.dts:55-58 (`memory@10000000`, the node
`zephyr,sram` names at :52), the same window in nanopc-t6.sh:127-128
(`WINDOW_BASE`), and `WINDOW_BASE` and `WINDOW_SIZE` in
driver/tools/uboot-t6/prompt-go.sh and `LOAD` in prompt-go.py. `CONFIG_SRAM_BASE_ADDRESS` is derived from that node, not
set in nanopc_t6_defconfig; `KERNEL_VM_BASE` is the same 0x10000000 and
`KERNEL_VM_SIZE` 0x20000000 (nanopc_t6_defconfig:16-25).

Overlap verdict, the window against those addresses:

- `scriptaddr`, `pxefile_addr_r` and `kernel_addr_r` (0x00c00000 to 0x02000000)
  are below 0x10000000: no overlap.
- `fdt_addr_r`, `fdtoverlay_addr_r` and `ramdisk_addr_r` (0x12000000 and up) lie
  inside the window, and `kernel_comp_addr_r` plus its size ends at 0x12000000,
  the window's inside edge. The route loads the image to 0x10000000 and uses
  none of these; but a `booti` route with a tree at `fdt_addr_r` or a ramdisk
  would load them over the image's own pages. One more reason for `go`, and a
  rule for any later change: no tree or ramdisk at these defaults.
- prompt-go.py has U-Boot load to `LOAD`, 0x10000000, and runs `go` there:
  the load address equals the link address, as required.

U-Boot's own memory is outside the window: `bdinfo` at the prompt (section 4
(c)) puts U-Boot's code, stack, heap and device tree at 0xecbcd000 and above
and reserves nothing in 0x10000000-0x1fffffff. The trusted firmware's memory
is not in `bdinfo`; under Linux `nanopc-t6.sh` reads the same window free from
`/proc/iomem`.

Source citations, U-Boot v2026.07 (commit `ece349ad`) and Armbian's U-Boot
build (commit `fc874938`), confirmed by the uboot-src-lines item:
`include/config_distro_bootcmd.h` (`scan_dev_for_boot`), `cmd/boot.c`
(`do_go`), `arch/arm/lib/image.c` (the `booti` header checks) and Armbian's
`boot.cmd`. The line numbers are in that item's report; its handoff did not
carry them, so they are not written here.

This note cites U-Boot v2026.07 (`ece349ad`). The v2026.10 comparison is not
recorded in this note: check it before relying on a newer U-Boot.

Session 3 (s3a, s3b) ran this route's stream check and reads as far as the sixth `md.l` and never reached `stage.sh`'s load, `ext4load` or `go`; see "Session 3" at the end of section 4 (d). The load route is therefore measured only by s2e (gl_test).

## 6. What the Z images assume Linux left, against U-Boot

Source: the entry-audit item, done on mainline U-Boot source, not the board
(the board's U-Boot is mainline-like; the vendor tree was checked only where it
differs). It is source reading, not measurement. The rows this note carries
(4, 5, 9 to 13, 17 and 18 of that audit) are in its report; its table was not in
this note's handoff, so the findings that bear on the route are listed here by
what they are, not by row number:

- Cache and MMU at `go`: the image assumes MMU and caches off, and U-Boot has
  them on. This build has no `dcache` or `icache` command (section 4 (c)), so
  the fix is in the image's entry: at Zephyr's earliest hook it turns the MMU
  and both caches off, cleans and invalidates zephyr,sram by address, and
  invalidates the instruction cache and the EL2 TLB
  (driver/rust/src/board/nanopc_t6_go.rs, the U-Boot facts with file:line
  there; host-tested, not run on the board). The kexec entry finds them off
  and is not changed.
- The watchdog: this build has no `wdt` command and no watchdog device, so the
  image arms WDT0 itself, as after kexec; the arming opens WDT0's gates
  itself and refuses a block that does not answer. Whether WDT0 is clocked
  and whether its timeout resets the SoC under U-Boot is not measured: the
  reads of section 3, step 3 (CLKGATE_CON(15), GLB_RST_CON, WDT0) decide it.
Decoding the WDT0 reads (host-side, written before the board reads; the
names are the constants of `driver/rust/src/soc/rk3588.rs`, `driver/rust/src/ip/dw_wdt.rs`
and `driver/tools/uboot-t6/prompt-reads.py`). `prompt-reads.py` reads each
register with `md.l <addr> <count>` and takes the first word printed:

| Register (constant) | Address | Field | Value and what it means for the image |
| --- | --- | --- | --- |
| `CLKGATE_CON15` (prompt-reads.py), `clkgate_con(15)` (rk3588.rs: CRU_BASE 0xfd7c0000 + 0x800 + 4·15 = 0xfd7c083c) | 0xfd7c083c | bit 0, `PCLK_WDT0` (`Gate { con: 15, bit: 0 }`) | Gates are set-to-disable: 0 is open, 1 is gated. Open: WDT0's registers answer. Gated: `gate_open` writes `bit << 16` (hiword mask) to open it. |
| same | same | bit 1, `TCLK_WDT0` (`Gate { con: 15, bit: 1 }`) | Open (0): the counter runs from xin24m (`TCLK_WDT0_HZ` 24 MHz). Gated (1): the counter does not count; `gate_open` opens it. |
| same | same | bits 1:0 together (`wdt0_clocked`: `word & 3 == 0`) | 0: both gates open, WDT0's words are read (`WDT_CR`, `WDT_TORR`, then `COMP_PARAM_1`, `COMP_VERSION`, `COMP_TYPE`). 1, 2 or 3: a gate is closed, WDT0 is not read, and the image opens the gates itself (`yd_dw_wdt_arm`). Only an open pair (or the image's own opening) lets WDT0 count and reset. Other bits are other blocks' gates and do not matter here. |
| `GLB_RST_CON` (prompt-reads.py) | 0xfd7c0c10 | whole word | Read raw; neither `prompt-reads.py` nor `rk3588.rs` names a bit of it. The CRU's global reset configuration decides what a WDT0 timeout resets; its bit meanings are in no source on this host (`dw_wdt.rs` header; driver/docs/nanopc-t6-mali.md, "Open"). |
| `GLB_RST_ST` (prompt-reads.py) | 0xfd7c0c04 | whole word | Read raw; no bit is named by the code. It is the register that records what reset the SoC (driver/docs/nanopc-t6-mali.md: "`GLB_RST_ST` after a WDT0 reset says what reset the SoC"). |

The code does not define which `GLB_RST_CON` bits mean "a WDT reset" or
"first reset", nor which `GLB_RST_ST` bits record one: `rk3588.rs` has no
constant for either register, and `prompt-reads.py` only prints them. The two
sources do not disagree; both are silent. So no bit is decoded here. The value
read after a WDT0 return is read against the value read at the prompt, and any
bit meaning comes from the TRM or from that comparison, written down with its
source when it is.

Rule: the sources show only that `GLB_RST_CON` reads 0x0000ffdf under Armbian,
where a WDT0 timeout does reset the SoC; no source says the register decides
it. "WDT0 timeout resets the SoC from U-Boot's state" counts as proven only
when the prompt reads `GLB_RST_CON` 0x0000ffdf and an image then returns by
its own WDT0. Every other `GLB_RST_CON` value is "undecided: the proof image
decides". The word is also read after a WDT0 return, that is, that is,
after an image that ended by its own WDT0 and not by PSCI `SYSTEM_RESET`
(the board glue's `t6: <probe> done: PSCI SYSTEM_RESET at N ms` line is the PSCI case). Armbian coming back is not that proof:
a PSCI reset brings it back too, and a return by WDT0 with `GLB_RST_CON` not
read stays unproven. `CLKGATE_CON(15)` reading open at the prompt is a
different fact (WDT0 is clocked) and does not prove the reset either.

- RK806 on SPI2: probing it from U-Boot writes `SYS_CFG3`. This build probes it
  by itself on every boot (`dm tree`, section 4 (c)), so the write is part of
  the state U-Boot hands over, not something a command at the prompt adds.
- UART2: read from offset 4, because offset 0 pops a received byte.
- `CNTFRQ_EL0` is printed by the early banner's T6:A line, in decimal Hz, as
  found at entry (so U-Boot's value shows up against Linux's); `SCTLR_EL2` is
  printed there too. The value is not yet measured on the board (no
  committed log carries a `T6:A` line from U-Boot's state; section 4 (d)).

None of the changes the audit found was made by this plan.

Measured from U-Boot (session 3): see "Session 3" at the end of section 4 (d). The WDT0 gate reads (`CLKGATE_CON(15)`, `GLB_RST_CON`, `GLB_RST_ST`, the WDT0 words) are still unread from U-Boot: s3a's stream stalled at the sixth `md.l`, before them, and s3b never reached the prompt. The WDT0 reset proof stays open, and no image's return route (PSCI `SYSTEM_RESET` or WDT0) was seen in session 3.

Measured from U-Boot (session 4): the gate words were still not read at the prompt. t6_cold's own arm line (record `tools/cts/log/2026-12-13-t6-uboot-s4-fd155f8f/20261213-100300-t6-uboot-go-t6_cold/`) shows WDT0 answering: `CR` 0x00000008 -> 0x00000009 (was stopped), `TORR` 0x0 -> 0xd, `COMP_PARAM_1` 0x10000ac0, `COMP_VERSION` 0x3131302a, period 22369 ms (TOP 13), first feed 1113 ms, fed throughout. The image returned by PSCI `SYSTEM_RESET` at 31743 ms, not by WDT0, so "WDT0 timeout resets the SoC from U-Boot's state" remains unproven and `GLB_RST_CON` after a WDT0 return is still unread.

Measured from U-Boot (session 6, on the NanoPC-T6): the gate words were again not read at the prompt: `CLKGATE_CON(15)`, `GLB_RST_CON`, `GLB_RST_ST`, the WDT0 gate bits and the UART2 words are still unread from U-Boot (session 6 ran no prompt reads; it went from the stream check to t6_gpu, and the lease stream was lost after it). t6_gpu's arm line (record `tools/cts/log/2026-12-14-t6-uboot-s6-d23072f9/20261214-095706-t6-uboot-go-t6_gpu/`) repeats session 4's: `CR` 0x00000008 -> 0x00000009 (was stopped), `TORR` 0x0 -> 0xd, `CCVR` 0x1ffffff4, `COMP_PARAM_1` 0x10000ac0, `COMP_VERSION` 0x3131302a, period 22369 ms (TOP 13); `T6:A3` rc 0. The image reads `CLKGATE_CON(14)` (SPI2) and `(66)`, not `(15)`, so WDT0 answered at arm but whether U-Boot left `CLKGATE_CON(15)`'s gates open is still unmeasured. The image returned by PSCI `SYSTEM_RESET` at 652 ms, before the feeder's first feed (no first-feed line), so neither the feeder nor the WDT0 reset proof was exercised. Both stay open.

## 7. QoS

Measured from U-Boot (session 4): the QoS words were not read and `qos_apply` did not run; it follows `pd_gpu_on` inside `gpu_up`, and no image that calls `gpu_up` was started (t6_gpu was not).

Code (under driver/rust/src):

- driver/rust/src/soc/rk3588.rs holds the choice: `QosPolicy` with `Reset` (`MODE` 3,
  `BANDWIDTH` 0x12d, `SATURATION` 0x40, the values the image leaves) and
  `LinuxZero` (all three 0, what Linux reads with the GPU active, 2026-10-26),
  `QOS_POLICY_WORDS` (0x0c, 0x10, 0x14; :536), and `qos_apply` (:564), which
  writes those three words in each of the four blocks at `QOS_GPU` (:530):
  twelve writes, `PRIORITY` and `EXTCONTROL` never. Tests:
  `qos_reset_policy_writes_only_mode_bandwidth_saturation`,
  `qos_linux_zero_policy_writes_only_mode_bandwidth_saturation`.
- `gpu_up` applies it. Right after `pd_gpu_on` returns `Ok` and `pd_after` is
  read, it calls `rk3588::qos_apply(m, b.qos, GPU_QOS_POLICY)` with
  `GPU_QOS_POLICY` = `QosPolicy::LinuxZero` (driver/rust/src/board/nanopc_t6_gpu.rs:172, :322),
  then reads the five words of each block into `GpuUp.qos` (:323-327), so the
  record shows the words after the write. The choice is `LinuxZero` because
  every Z1 to Z4 board run so far worked under Linux's zeroed words (doc
  comment, :168-171). Test
  `from_the_handed_over_state_it_reads_the_supply_powers_and_finds_the_g610`
  (:715) checks the twelve writes of 0 and that no other QoS word is written.
- Not done: the record field naming the policy applied is the later item
  `qos-select` (build-time selectable). Until it lands the policy is the
  constant and `GpuUp` does not say which one ran.
- Which policy a real frame needs is open (nanopc-t6-mali.md "Open", "The QoS
  words' effect"): the first Z4 frame runs once with each (`Reset` by changing
  the constant).

Measured from U-Boot (session 3): see "Session 3" at the end of section 4 (d). The QoS words were not read or written from U-Boot; no image ran in session 3.

Measured from U-Boot (session 6, on the NanoPC-T6): `gpu_up` applied `QosPolicy::LinuxZero` (`t6_gpu: qos policy 2 (1 reset, 2 linux-zero)`; `qos_gpu_m0` `MODE`, `BANDWIDTH` and `SATURATION` read 0x00000000 after the write). The five words printed per block after the write were the same in all four blocks, `qos_gpu_m0` to `qos_gpu_m3`: 0x80000000 0x00000000 0x00000000 0x00000000 0x00000000. The QoS words before the write were not read (no prompt reads, and the image prints only the words after). Record `tools/cts/log/2026-12-14-t6-uboot-s6-d23072f9/20261214-095706-t6-uboot-go-t6_gpu/`. What a policy does to a real frame is still open.
