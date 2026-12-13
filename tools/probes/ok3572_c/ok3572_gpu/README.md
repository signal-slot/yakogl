<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# ok3572_gpu

The Forlinx OK3572-C's first GPU image (`docs/notes/pre-study-ok3572-c.md`,
board items B3 and B4 in one image): is the GPU the Mali-G310 the tree
takes, which variant is it, and does the pinned CSF firmware boot on it?
Run on the board on 2026-12-12 (commit `e5f2f045d`): every line below came as written, with the
values in `docs/notes/rk3572-gpu-power.md` ("What the board read").

    west build -p always -b ok3572_c tools/probes/ok3572_c/ok3572_gpu \
      -- -DZEPHYR_MODULES=... -DYAKOGL_DIR=<repo> -DYAKOGL_WERROR=ON

The firmware is the pinned linux-firmware file (`MALI_CSFFW`,
`tools/cts/deps.toml`); the image's build makes its header
(`driver/zephyr/lib/board/CMakeLists.txt`).

## What it does

WDT0 is armed by the board glue before every init hook (`OK3572:A1`,
`OK3572:A2`, the `yakogl-wdt:` marker) and fed for 60 s of uptime; a run
that does not end is reset by it. Every step prints a line before it starts
(`... next`) and one or more lines with what it found, so the last line on
the console says where a hang or a fault is. No GPU register is read before
the power-on has passed. The image ends in the PSCI reset
(`ok3572_c_reset`).

| Step | Entry | Touches |
| --- | --- | --- |
| map | `ok3572_c_gpu_map` | nothing (page tables only) |
| 1 the BL31's rate | `yd_rk3572_gpu_clock_rate` | one SMC `0x82000010`: CLOCK_RATE_GET of SCMI clock 462 |
| 2 power on | `yd_rk3572_gpu_power_on` | PMU domain 1 and SYS_GRF `0x140`; `CLKGATE_CON(84)`; three SMCs (RATE_SET 300 MHz, enable, RATE_GET) |
| 3 identity | `yd_rk3572_gpu_ident` | reads of the GPU's identity registers, no write |
| 4 firmware boot | `yd_rk3572_fw_up` | the power-on again (it finds the GPU on), the soft reset, the L2, AS0, the load, the MCU's boot, the global configuration, one PING |

## The lines of a good run

Prefixes: `ok3572_gpu:` is the probe, `ok3572_c: gpu:` the board glue's
power-on lines (the same in every GL image of the board). `<x>` is a value
the board gives.

```
ok3572_gpu: build <describe>
ok3572_gpu: WDT0 period 22369 ms, fed until 60000 ms of uptime
ok3572_gpu: firmware image 282624 bytes, 7 loaded sections, sha256 a27847ea...405b (mkmalifw.sh's), timer 24000000 Hz
ok3572_gpu: map next: ...
ok3572_gpu: mapped
ok3572_gpu: SCMI clock rate next: one CLOCK_RATE_GET of clock 462 over SMC 0x82000010
ok3572_gpu: SCMI clock 462 at hand-over = <hz> Hz
ok3572_gpu: power on next
ok3572_c: gpu: PD_GPU as found: PWR <x> MEM_STATUS <x> CHAIN_STATUS <x> REQ <x> ACK <x> IDLE <x> REPAIR_STATUS <x> CLK_UNGATE <x> GRF_FW <x>
ok3572_c: gpu: CRU as found: CLKSEL_CON(202) <x> CLKSEL_CON(203) <x> CLKGATE_CON(84) <x>
ok3572_c: gpu: step 1 next: PD_GPU on (PMU domain 1)
ok3572_c: gpu: PD_GPU on: switched, memory reset <ran|not needed>, waited <us>/<us>/<us>/<us> us (power, idle ack, idle, fw shift)
ok3572_c: gpu: step 2 next: the CRU gates of CLKGATE_CON(84)
ok3572_c: gpu: gates open: opened <bits>
ok3572_c: gpu: step 3 next: SCMI clock 462 over SMC 0x82000010: RATE_SET 300000000 Hz, enable, RATE_GET
ok3572_gpu: power on rc 0
ok3572_c: gpu: SCMI clock 462: asked 300000000 Hz, CLOCK_RATE_GET <hz> Hz
ok3572_c: gpu: CRU after: CLKSEL_CON(202) <x> CLKSEL_CON(203) <x> CLKGATE_CON(84) <x> (before: ...)
ok3572_c: gpu: rate as measured (soc::rk3572::MEASURED_RATE_HZ = 300000000)
ok3572_c: gpu: power on: PASS
ok3572_gpu: identity next: the first GPU register read (GPU_ID at 0x2d000000)
ok3572_gpu: identity rc 0
ok3572_gpu: GPU_ID = <x> (arch 10.12 rev 11, product 4, r1p0, status <n>)
ok3572_gpu: GPU_ID against the pre-study's 0xacb41000 (status nibble open): as predicted
ok3572_gpu: CORE_FEATURES = <x>
ok3572_gpu: SHADER_PRESENT = <x>
ok3572_gpu: L2_FEATURES = <x>
ok3572_gpu: TILER_FEATURES = <x>
ok3572_gpu: MMU_FEATURES = <x>
ok3572_gpu: COHERENCY_FEATURES = <x>
ok3572_gpu: MEM_FEATURES / AS_PRESENT / CSF_ID / TILER_PRESENT / L2_PRESENT / GPU_STATUS / MCU_STATUS = <x> (one line each)
ok3572_gpu: model = Mali-G310 (gpu::mali::identify)
ok3572_gpu: variant = <n> (CORE_FEATURES & 0xff, the back end's model row)
ok3572_gpu: firmware directory = arch10.12; page tables for MMU_FEATURES: served
ok3572_gpu: firmware boot next: ...
(the three "step N next" lines again; PD_GPU reads "already on, nothing written", gates "opened 0x0000")
ok3572_gpu: fw: the GPU is powered and clocked; GPU_ID, the soft reset and the L2 next
ok3572_gpu: fw: cache clean <n>: <bytes> bytes, rc 0        (one per flush of the load)
ok3572_gpu: Z3: rc 0 step 0, <ms> ms
ok3572_gpu: Z3: image version 0x01050000, ...                (the seven Z3 lines of t6_fw)
ok3572_gpu: Z3: GLB version <a>.<b>.<c> (<x>), features <x>, instr <x>, <n> groups stride <x>
ok3572_gpu: PASS Mali-G310 variant <n>, GPU_ID <x>, GLB <a>.<b>.<c>, <n> groups, CS features <x>
ok3572_c: reset: ok3572_gpu done ...
```

## What a line that differs means

| Line | Meaning | Next |
| --- | --- | --- |
| nothing after `SCMI clock rate next` | the SMC did not return: the BL31 does not serve function `0x82000010` from this exception level, or the channel is not at `0x4010f000` | WDT0 resets the board; compare with Linux's `/firmware/scmi` node and the EL the image was entered at |
| `SCMI clock 462 at hand-over: rc -5, refusal 30, ... detail lo 0xfffffffd` | the SMC returned a non-zero x0 (`SMC x0`): not an SCMI call the BL31 knows | the same |
| `refusal 30`, detail lo `0xffffffff` / `0xfffffffc` | the channel read busy before the call / was not freed within the SMC: the BL31 answers later, not in the call | the transport needs a wait (`soc::rk3572::SmcShmem`) |
| `refusal 31`, `SCMI status -4` | NOT_FOUND: clock 462 is not the BL31's id for the GPU | read Linux's `clk_summary` and the SCMI clock list |
| `power on stopped at step 1`, refusal 2 | `REPAIR_STATUS` bit 15 did not come: the domain did not power | the `PD_GPU as found` words against Linux's with the GPU on |
| refusal 5, 6 or 7 | the memory reset path stopped (chain, memory off, memory on) | the same; `MEM_STATUS`/`CHAIN_STATUS` polarity |
| refusal 3 or 4 | the idle request was not released | the same |
| refusal 10 | SYS_GRF `0x140` bit 29 (firmware shift) did not come | the same |
| `power on stopped at step 2` | a gate of `CLKGATE_CON(84)` reads gated after the write | the bit; a write mask or a protected register |
| `the rate read back, 0 Hz, is refused` or above 1050 MHz | the BL31's answer is not a GPU rate | `MEASURED_RATE_HZ` stays unset; read the rate under Linux |
| a fatal error (`ESR`, `FAR 0x...2d000000`) after `identity next` | the first GPU register read aborted: the domain or a clock the registers need is off although the power-on passed (`pclk_gpu_root`, or the SCMI enable is not the gate) | `CRU after` against Linux's `CLKGATE_CON(84)` with the GPU active |
| `GPU_ID ...: DIFFERENT` | not the value predicted from the vendor kernel's prints | record it; `model` says whether the tree takes it |
| `FAIL GPU_ID ... is not a Mali-G310` | `gpu::mali::identify` names another model or none | the firmware is not loaded; the board is not the iMX95's stand-in |
| `variant` 0, 1 or 2 | the 16 KiB tile buffer rows: the Verdin iMX95's frame rules apply (it is variant 1) | none: the back end reads the variant at run time |
| `variant` 3 or 4 | the 32 KiB rows: the frames are sized as the G610's | G310 frame-rule questions are not answered here as on the iMX95 |
| `variant` above 4 | no row in the back end's table: a GL image refuses the GPU (`mali: the GPU ... is not a model of Mesa's table`) | a model row, from Mesa's table |
| `page tables for MMU_FEATURES: NOT served` | `gpu::mali::pgtable` has no shape for these widths | step 4 stops at `YD_T6_FW_STEP_MMU` |
| `FAIL step 3`, `Z3: stop 7` / `stop 8` | the soft reset / the L2 did not complete | the `Z3: GPU_ID ..., reset raw ...` line |
| `FAIL step 5` (`csf::boot refused`) | the MCU did not boot the pinned file (`MCU_STATUS`, `JOB_INT_RAWSTAT` in the Z3 lines) | the vendor kernel's embedded build is another build of the same layout (pre-study 4.3): U11 |
| `FAIL step 7` | the GLB version is not the image header's | record both |
