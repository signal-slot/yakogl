<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# The GC7000 kernel side in Rust

Status 2026-10-03: **the only kernel side; the C is deleted.** On the
Verdin i.MX8M Plus every sample and dEQP group read byte-identical SNVS
records with the C and with the Rust kernel side: gc_gl_triangle (parity),
the gc_gl_test regression set (35/38), gc_slint (1666 frames), dEQP
fragment_ops.blend 1060/0, shaders.texture_functions 20/0 and fbo 711/0
(records not kept). The staged smaller
steps (gc_identify, gc_fence, gc_clear, gc_triangle) and the X2 adopt run
were not run with the Rust before the switch. Source-form group C
(docs/source-form.md): `gc_bringup.c`, `gc_hw.c`,
`gc_mmu.c` and `gc_cmdbuf.c` followed the Linux etnaviv kernel driver (GPL).
They are rewritten as original Rust, `gpu::vivante` in the drivers crate
(`driver/rust/src/gpu/vivante/`, feature `vivante`), from permissive sources
only, and `CONFIG_YAKOGL_DRV_GPU_VIVANTE` builds it; the four C files, the switch
`CONFIG_YAKOGL_DRV_GC_KERNEL_RUST` and `gclab/kerneltest` are gone.
The Linux module `gclab` (`gcgpu.ko`) was built from the C and
is retired with it (its README).

Linux etnaviv (`drivers/gpu/drm/etnaviv`) was not read for this work. Every
fact the C took from it is derived again below from a permissive source or
from a measurement on the board.

## Sources

| short name | what | licence | how used |
| --- | --- | --- | --- |
| rnndb | etna_viv rules-ng-ng headers in `driver/src/vivante/hw/*.xml.h` | MIT | register names, offsets, fields, command words; `regs.rs` is checked against them by a test |
| galcore | NXP's Vivante kernel driver, `drivers/mxc/gpu-viv` of [nxp-imx/linux-imx](https://github.com/nxp-imx/linux-imx) branch `lf-6.12.y` (commit `df24f942`, 2025-11-21) | dual MIT / GPL-2.0-or-later, used under MIT | documentation of sequences and of the part's database entry; cited by file and function; nothing copied or vendored |
| RM | i.MX 8M Plus Applications Processor Reference Manual, IMX8MPRM Rev. 3, 08/2024 | NXP document | GPC, CCM, the GPU register block, the interrupt |
| board | measurements on the Verdin iMX8M Plus ("Hardware findings that still hold" below; the bring-up record `docs/notes/imx8mp-gc-driver-notes.md`) | test data | values that differ from galcore and have run on the board since 2026-09-20 |

galcore's licence: every `.c` and `.h` of the 112 under `drivers/mxc/gpu-viv`
carries the same header. It begins "The MIT License (MIT) / Copyright (c) 2014 -
2024 Vivante Corporation", follows with "The GPL License (GPL)", and ends:
"Note: This software is released under dual MIT and GPL licenses. A recipient
may use this file under the terms of either the MIT license or GPL License."

galcore files cited below (paths under `drivers/mxc/gpu-viv/hal/`):
`kernel/arch/gc_hal_kernel_hardware.c` (HW), `kernel/arch/gc_hal_kernel_hardware_waitlink_fe.c`
(WLFE), `kernel/arch/gc_hal_kernel_hardware_func.c` (FUNC), `kernel/gc_hal_kernel_mmu.c`
(MMU), `kernel/gc_hal_kernel_command.c` (CMD), `kernel/gc_hal_kernel_event.c` (EVT),
`kernel/inc/gc_feature_database.h` (DB).

## Layout

```
driver/rust/src/gpu/vivante/
  mod.rs      GcCore (the struct gc_dev prefix), GcIdentity, GcSubmit, the carveout layout, Mem, dmb_sy
  regs.rs     rnndb constants (test: equal to hw/*.xml.h by name)
  power.rs    GPU clock roots/gates and power domains over soc::imx8mp::{ccm,gpc}
  hw.rs       identify (galcore DB entry), reset, init after reset, idle decode, FE double read
  mmu.rs      MMU v2 tables, map, the secure-mode enable, the fault dump
  cmd.rs      command words (LOAD_STATE, LINK, WAIT, END, EVENT, semaphore, stall)
  cmdbuf.rs   FE start, wait idle, the WAIT/LINK ring, one submit, the stall dump
  irq.rs      event claim, the interrupt's bookkeeping
  tests.rs    host tests on the model bus; c_golden.rs: the C's record
driver/rust/src/ffi/vivante.rs           yd_gc_* entry points, layout asserts
driver/rust/include/yakogl_drivers.h     their C declarations
driver/drivers/gpu/gpu_vivante_gc_rust.c the Zephyr side
```

`c_golden.rs` was written by `gclab/kerneltest`, which compiled
the C on the host; both were deleted with the C (in the history before the public snapshot). The record stays
as the replay test's data.

The shim keeps the names and signatures of `gc.h` and `gc_internal.h`, so the
composition code (`gc_render.c`, `gc_draw.c`, `gc_cmd.c`) built unchanged
against both implementations while both existed. The shim is the Zephyr device
(`DEVICE_DT_INST_DEFINE`, `device_map` of the GPU, GPC and CCM ranges,
`gc_read`/`gc_write`/`gc_identity`/`gc_alive`, `gc_bringup_attach`). It owns
`IRQ_CONNECT` and the ISR, and the kernel objects of `struct gc_dev`: it takes
the spinlock around `yd_gc_event_claim` and `yd_gc_irq_handle`, gives the event
semaphore once per freed event, and sleeps on it in `gc_event_alloc`. It also
provides `gc_now_ns`, and the log under the `gpu_gc` module and level.
`struct gc_dev` stays C's. Rust's `GcCore` mirrors its fields up to
`dump_seen`, the part before the kernel objects. The offsets are pinned three
ways: `BUILD_ASSERT`s in the shim, `const` asserts in `ffi/vivante.rs`, and a
host test against the layout kerneltest recorded from the C header.

`gc.h` and `gc_internal.h` are ours. Their etnaviv references were removed in
this step. They stay C, as the declarations shared by the composition code and
the shim.

## Provenance, per C function

| C function (file) | source the C named | source now (Rust) |
| --- | --- | --- |
| `gc_clocks_on` (bringup) | Linux clk-imx8mp.c | RM §5.1.2 Table 5-1: slices 3 GPU3D_CORE (0x8180) and 4 GPU3D_SHADER (0x8200), mux 2 = SYSTEM_PLL1; 24 GPU_AXI (0x8C00) and 25 GPU_AHB (0x8C80), mux 1 = SYSTEM_PLL1; maxima 1000/1000/800/400 MHz. §5.1.7.10: no pre divider on core slices. Table 5-9: CCGR87 "GPU", CCGR70 "GPU3D". `power::power_on` over `soc::imx8mp::ccm` |
| `gpc_power_up` (bringup) | Linux gpcv2.c | RM §5.2.10.37/.72, §5.2.11, §5.2.10.57 through `soc::imx8mp::gpc` (GPU_SHARE_LOGIC PGC 7, GPU_3D PGC 9, GPUMIX handshake bits 9/25) |
| `gc_hwdb` (bringup) | etnaviv_hwdb.c | DB entry `gc7000UL_6200` (chip 0x7000, rev 0x6202, product 0x70003, informal: matched on rev & 0xfff0): TempRegisters 64, ThreadCount 512, NumShaderCores 2, InstructionCount 512, NumberOfConstants 320, NumPixelPipes 1, **Streams 8**, VaryingCount 16, VertexOutputBufferSize 1024, VertexCacheSize 16, REG_MMU, SECURITY, SECURITY_AHB. `hw::DB` |
| `gc_identify` (bringup) | etnaviv_hw_identify | HW `_IdentifyHardwareByDatabase`: CHIP_IDENTITY, MODEL, REV, DATE, CUSTOMER_ID, PRODUCT_ID, ECO_ID, FEATURE, MINOR_FEATURE_0..6 read as registers; capabilities from the DB (`gcQueryFeatureDB`). Offsets from rnndb. `hw::identify` |
| `gc_bringup_reset` (bringup) | etnaviv_hw_reset | HW `_ResetGPU`: clock gating off, pulse eater 0x015B0880 with DISABLE pulsed, FSCALE 64 loaded, isolate, soft reset through MMUv2_AHB_CONTROL on a SECURITY_AHB part ("secure in normal" mode, HW `_SetHardwareOptions`), release, de-isolate, IDLE_STATE, CLOCK_CONTROL IDLE_3D/2D, MMU enable bit clear (SEC_CONTROL 0x388 / CONTROL 0x18C). `hw::reset`. Board values: see below |
| `gc_bringup_attach`, `gc_init`, accessors (bringup) | ours | shim C |
| `gc_rd_fe` (hw) | etnaviv gpu_read | HW reads the FE debug registers 0x660..0x66C twice (HW:718, 3600, 4992, 7468, 9680). `hw::rd_fe` |
| `gc_wr_sync` (hw) | etnaviv gpu_write_power_sync | ours (a posted write read back before what follows) |
| `gc_enable_mlcg` (hw) | etnaviv_gpu_enable_mlcg | HW `gckHARDWARE_InitializeHardware` (lines at `df24f942`): PM_POWER_CONTROLS bit 0 set (HW:2440-2462), PM_MODULE_CONTROLS RA_HZ (bit 17) and RA_EZ (bit 16) unconditionally (HW:2721-2729). For the GC7000UL also: TX gating off (bit 7) by its revision list, which names 0x6203 and 0x6204 (HW:2669-2694); GPIPE gating off (bit 22) on chips with NEW_GPIPE and without GPIPE_CLOCK_GATE_FIX (HW:2696-2709), which holds for both revisions (DB:18302 for 0x6203, DB:19196 and DB:20090 for 0x6204; galcore answers the fix with false, HW:1320-1322). Board values: see below. `hw::init` |
| `gc_setup_pulse_eater` (hw) | etnaviv_gpu_setup_pulse_eater | HW `gckHARDWARE_InitializeHardware`: read-modify-write of 0x10C when rev > 0x5420 and a 3D pipe. Board value (bit 18): see below |
| `gc_reg_absent` (hw) | ours | board: MMUv2_AHB_CONTROL and undecoded addresses read 0xdeadde.. ("Hardware findings that still hold", 2026-09-22); RM silent |
| `gc_hw_init` (hw) | etnaviv_gpu_hw_init | HW `gckHARDWARE_InitializeHardware`: AHB_CONTROL NONSEC_ACCESS (0x2) on a secure-AHB part; INTR_ENBL 0xffffffff. AXI_CONFIG 0x2200: board value, see below |
| `gc_idle_state_decode` (hw) | ours | ours (rnndb bit names) |
| `gc_event_alloc` (hw) | etnaviv event_alloc | ours: `irq::claim` under the shim's lock, the wait in the shim |
| `gc_irq_handle` (hw) | etnaviv irq_handler | HW `gckHARDWARE_Interrupt` (INTR_ACKNOWLEDGE read to clear, zero = not ours), EVT `gckEVENT_Notify` (bit 31 AXI bus error, bit 30 MMU exception, bits 29:0 events). Fence bookkeeping ours. `irq::handle` |
| `gc_isr`, `gc_irq_connect` (hw) | Zephyr | shim C |
| PTE bits, shifts (mmu) | etnaviv_iommu_v2.c | MMU `_SetPage` (phys 31:12, phys 39:32 in 11:4, bit 2 writable, bit 0 present, bit 1 exception), `_ConstructDynamicStlb` (master entry = slave table \| present); gc_hal_kernel_mmu.h 4 KiB mode (shift 22, 1024 x 1024). `mmu.rs` |
| safe page pattern (mmu) | etnaviv_mmu.c | ours (galcore: 256 zero bytes); any content works |
| `stlb_for`, `gc_mmu_map`, `gc_mmu_init` (mmu) | ours, over the formats | ours, over galcore's formats; carveout layout and identity mapping ours |
| `gc_mmu_enable` (mmu) | etnaviv_iommuv2_restore_sec | HW `_InitPageTableArray` (PTA_ADDRESS_LOW/HIGH 0x38C/0x390), FUNC `_FuncExecute_MMU_CMD` (PTA_CONTROL 0x394 = 1, safe addresses 0x398/0x39C, SAFE_ADDRESS_CONFIG 0x3A0 high bits), FUNC `_ProgramMMUStates` (PTA entry = MTLB phys \| mode, the stream LOAD_STATE MMUv2_PTA_CONFIG INDEX(0) + END run with the MMU off), HW `gckHARDWARE_SetMMU` (then SEC_CONTROL 0x388 = ENABLE) |
| `gc_mmu_dump` (mmu) | etnaviv dump_mmu_fault | EVT / HW `gckHARDWARE_DumpMMUException`: SEC_STATUS 0x384, SEC_EXCEPTION_ADDR 0x380, codes 1..6 |
| `wait_cycles` (cmdbuf) | etnaviv (core_hz >> 15) | board value (galcore: fixed 200, HW `gckHARDWARE_Construct`) |
| `gc_fe_start` (cmdbuf) | etnaviv_gpu_start_fe | WLFE `gckWLFE_Execute`: FE_COMMAND_ADDRESS 0x654, FE_COMMAND_CONTROL 0x658 = ENABLE \| (bytes+7)>>3, then with the secure AHB SEC_COMMAND_CONTROL 0x3A4 = the same, in that order |
| `gc_fe_wait_idle` (cmdbuf) | ours | ours (galcore polls IDLE_STATE too, FUNC `_FuncExecute_MMU_CMD`) |
| `gc_cmd_build_pta_config` (cmdbuf) | etnaviv | FUNC `_ProgramMMUStates` (first state and END) |
| `emit_idle_loop`, `replace_wait` (cmdbuf) | etnaviv_buffer.c | WLFE `gckWLFE_WaitLink` (WAIT, LINK prefetch 2 back to the WAIT), `gckWLFE_Link` (address word, barrier, header word, barrier), CMD `_CommitWaitLinkOnce` |
| `gc_ring_init`, `gc_ring_submit` (cmdbuf) | etnaviv_buffer_init/queue | HW `gckHARDWARE_PipeSelect` (flush, FE->PE semaphore + stall, PIPE_SELECT 0), `gckHARDWARE_Flush` (GL_FLUSH_CACHE bits, TS_FLUSH_CACHE 0x1650 = 1), WLFE `gckWLFE_Event` (GL_EVENT id \| FROM_PE; REG_BltEngine 0 on this part). Ring arithmetic, link-not-copy, flush sets ours/board |
| `gc_ring_dump` (cmdbuf) | ours | ours |

## Where galcore differs, and what is kept

The rewrite reproduces the C's register and memory traffic exactly (see
"Host identity"). Where galcore does something else for this part, the C's
value is kept: it has run on every board run since 2026-09-20 (gc_identify,
gc_fence, gc_clear, gc_triangle, gc_gl_triangle, gc_gl_test, dEQP-GLES2,
gc_slint at 60 fps). The galcore variants are candidates for board
experiments, not changes.

One default-off option, `CONFIG_YAKOGL_IMX8MN_GC_INIT_AS_GALCORE`, gives some
of galcore's writes to the i.MX 8M Nano's GPU, as a diagnostic. It acts on
revision 0x6203 alone (`hw::galcore_init_applies`), in the reset
(`hw::reset_with`), the init (`hw::init_with`, which then runs
`init_as_galcore`) and the MMU setup stream (`mmu::enable_with`). The last
column says what it writes; "as kept" means the option does not change the
row. The second column is what the driver writes by default, with the option
off. The GPU hang in glmark2's `[loop]` scenes also happens with the option
set (`docs/notes/imx8mn-gc-differences.md` 4.6).

| what | ours by default: the board's value (kept) | galcore | with the option, revision 0x6203 |
| --- | --- | --- | --- |
| reset: clock gating off | PM_POWER_CONTROLS = 0 | PM_MODULE_CONTROLS = 0 | as kept |
| reset: pulse eater writes | 0x015B0880, then \| DISABLE | the same two, then 0x015B0880 again | galcore's three writes |
| reset: soft reset in MMUv2_AHB_CONTROL 0x3A8 (secure-AHB part) | 0x1, not written back | 0x1, then 0x0 (HW `_ResetGPU`) | 0x1, then 0x0 |
| reset: CLOCK_CONTROL value | FSCALE 64 alone (0x100) | 0x00070900 (adds DISABLE_DEBUG_REGISTERS and the read-only idle bits) | as kept |
| reset: waits | 20 us after the soft reset; 10 ms between attempts | 1 ms after FSCALE, 1 ms after release | as kept |
| reset: idle check | every module but AXI_LP, one clean pass | IDLE_STATE bit 0 (FE) only, two clean passes | as kept |
| init: module clock gating | on (POWER_CONTROLS bit 0), MODULE_CONTROLS \|= 0x00030000, and TX (bit 7) on 0x6202 and 0x6203, SE and RA (bits 5, 6) on 0x6202 | on, MODULE_CONTROLS \|= 0x00430080 for rev 0x6203 and 0x6204 (RA_HZ, RA_EZ, TX, GPIPE; HW:2669-2729); for rev 0x6202: off again, MODULE_CONTROLS 0x004300E0 (HW:2762-2791); lines at `df24f942` | on, MODULE_CONTROLS \|= 0x00430080 |
| init: AXI_CONFIG 0x008 | AWCACHE 2 \| ARCACHE 2 (0x2200) | written only for a list of older parts, not 0x6203 (HW:2837-2845) | not written |
| init: non-secure grant in 0x3A8 | the value read \| 0x2; 0x2 alone where the read gives the pattern of an absent register | 0x2 alone, no read (HW:2407-2414) | 0x2 alone |
| init: memory counter reset 0x03C | not written | written all ones, then 0 (HW:2415-2420) | all ones, then 0 |
| init: pulse eater 0x10C | \| INTERNAL_DFS (bit 18) | set bit 17, bit 16 stays as read (each ORed term keeps the other's old bit; HW:2853-2867, `df24f942`); bit 18 only with gcdDVFS (0 by default, `kernel/inc/gc_hal_options.h`:813-814). Rev 0x6203 and 0x6204 have an earlier write that does clear bit 16 and set bit 17, only with a shader frequency scale other than 64 (HW:2532-2564; 64 from construction, HW:2067) | sets bit 17, bit 16 as read, bit 18 not set |
| init: MC_L2_CACHE_CONFIG 0x55C | not written | 0x00FFFFFF on parts without the 64K L2, which `df24f942` takes every part to be (HW:1214, HW:2006-2010, in `gckHARDWARE_Construct`) | 0x00FFFFFF, in every init |
| init: MEMORY_DEBUG 0x414, fast clear and compression bypass (bits 20, 21) | not written | both cleared, read-modify-write, on this part (HW `gckHARDWARE_SetFastClear`, HW:5644-5665; called at construction and after each power-up init) | both cleared, read-modify-write, in every init |
| init: 0x090, bit 6 | not written | cleared, read-modify-write (HW:2043-2056, in `gckHARDWARE_Construct`; without gcdDEC_ENABLE_AHB, which is 0 by default) | cleared, read-modify-write, in every init |
| MMU mode | 4 KiB (1024 x 1024) | 1 KiB by default (gcdENABLE_MMU_1KMODE) | as kept |
| unused master entries | exception bit | 0 | as kept |
| MMU setup stream: PTA_CONFIG | 0 (index 0) | 0xFFFE0000: index 0, the unused bits 31:17 set (FUNC `_ProgramMMUStates`) | 0xFFFE0000 |
| MMU setup stream: state 0x3848 | not sent | 0x01490000 (bits 16, 19, 22, 24) | 0x01490000 |
| MMU setup stream: state 0x3878 | not sent | four writes, 0x010A0000 to 0x010A0003 | the same four |
| MMU setup stream: before END | nothing | FE-to-PE semaphore and stall | the same semaphore and stall |
| MMU setup stream: END's second word | 0 | galcore's execute count, a debug number | as kept |
| WAIT delay | core clock >> 15 (24414 at 800 MHz) | 200 | as kept |
| stream count | 8 (galcore's DB, now) | 8. The C's etnaviv-derived table said 16; nothing in the driver reads it | as kept |

## Identity: what changed

The C took the feature words from etnaviv's table. Galcore reads them as
registers and takes capabilities from its database, and so does the Rust:
`features` and `minor_features[0..5]` are the registers (minor 6 at 0xDC is
read by galcore but has no rnndb name, so it is not read). The database's
REG_MMU, SECURITY and SECURITY_AHB are folded in as the rnndb bits of words
1, 7 and 10, so `secure_ahb` and the reset's MMU check come out as before. The
database is a table of rows (`hw::DB`), each keyed on model, revision (with
a mask where the source row is informal), product, and eco and customer where
the row gives them (`None` matches any); a row also names the one
`board_revision` the init has run on. Rows:

- i.MX8MP, galcore's `gc7000UL_6200`: model 0x7000, revision & 0xfff0 =
  0x6200 and = 0x6204, product 0x70003 (galcore's rule); 8 streams, every
  value unchanged;
- STM32MP257F-DK, `GCNANOULTRA31_VIP2`: model 0x8000, revision 0x6205,
  product 0x80003, eco 0, customer not matched (the board read 0x15 on
  2026-11-21, see the GC8000 section); Mesa st `gc_feature_database.h`, Linux `etnaviv_hwdb.c`:
  temps 64, threads 512, 2 shader cores, 512 instructions, 320 constants, 1
  pixel pipe, **16 streams**, 16 varyings, vertex output buffer 0x400, vertex
  cache 0x10, MMU v2, security and security AHB. The other candidate rows of
  the pre-study are not entered (nothing read them on a board).

Model 0, all ones, or the absent pattern is -ENODEV. A part in no row is
identified from its registers alone, with a warning (the C did the same).

## Host identity with the C

`gclab/kerneltest` (deleted with the C) compiled the shipped C
files on the host, against a recording register file and a 64 MiB carveout at
the board's 0x58000000. It ran one scenario and wrote `c_golden.rs`, and the
gate row `cc GC7000 kernel C == c_golden.rs (kerneltest)` kept that record
equal to the C while the C existed. The host test
`the_c_scenario_comes_out_identical` replays the scenario on the Rust and
asserts:

- identify + reset: the C's ten identity reads in its order, then the five
  minor-feature reads (new), then every reset access as the C; the reset
  alone (recovery) and the init after reset: every register access identical;
- the MMU: `gc_mmu_init`, a 3-page mapping of physical 0x1_2345_6000 (above
  4 GiB), a 2-page mapping across a 4 MiB master boundary, then
  `gc_mmu_enable`. Its register writes are identical, and so is every byte
  of MTLB, PTA, safe page, PTA stream and the 18 slave tables (FNV-1a over
  0x16000 bytes, plus the words around each mapping);
- the ring: `gc_ring_init`'s writes, then 1000 submits cycling five flag sets,
  eight buffers and seven sizes. The ring wraps at submit 786. Every
  (ring_pos, wait_pos), the 64 KiB ring and the LINKs written back into the
  buffers are byte-identical; a submit touches no register; misaligned
  buffers give -EINVAL and buffers outside the carveout -EFAULT;
- events and the interrupt: ids 0..4 for fences 1..5. Then an interrupt with
  events 0, 2, 29 and both error bits, and a late event 1: fence_done,
  event_free, irq_errors, the perf counters and the semaphore count all
  identical;
- refusals: a misaligned map (-EINVAL), and running out of slave tables
  (-ENOMEM, 64 used, tables byte-identical).

The other tests cover the sequences' own properties and their failures. The
power order: roots, then gates, then GPUMIX, its handshake, then GPU3D, with
the model failing any GPU access before that. Failures: a stuck or refused
GPC trigger, a missing handshake acknowledge, identify refusals, a GPU that
never idles (bounded at 100 attempts), an MMU left on, the non-secure reset
path, an FE timeout, MMU enable when already on or when the PTA stream hangs,
and a carveout above 4 GiB or too small. Also: entry formats, events running
out, a corrupt bitmap, fence_done across the u32 wrap, the error bits, the
idle decode, the WAIT clamp, and the rnndb constants against the headers.

## What only the board can confirm

The board runs above passed with records identical to the C's. Whether each
item below was read in the board's log is not recorded; they stay listed as
what to look at first if a GPU bring-up problem appears.

1. The GPUMIX handshake acknowledge (PU_PWRHSK bit 25) after power-up.
   `soc::imx8mp::gpc::adb_wait_up` waits for it. The C did not, and the RM
   does not describe the handshake on the way up. A timeout is logged as a
   warning and the identity read decides.
2. The GPC status checks and the PSR clear `gpc::power_up` adds, and
   `ccm::set_root` keeping the bits it does not own (the C overwrote
   TARGET_ROOT whole).
3. Reading MINOR_FEATURE_1..5 (galcore reads them on this SoC; the C did not).
   The values are only logged, but they fill the exported words, so the
   gc_identify log changes.
4. The product id 0x70003 match (measured once, 2026-09; customer
   and eco ids not recorded).
5. The ISR now holds the spinlock across the INTR_ACKNOWLEDGE read (the C took
   it per event).
6. That inline `dmb sy` and the volatile stores give the front end the same
   ordering as Zephyr's `barrier_dmem_fence_full()` and plain C stores did.
   The disassembly of `yd_gc_ring_submit` has the four `dmb sy`.

Everything else is the same traffic as the C, by the host record.

## Hardware findings that still hold

Measured on the Verdin iMX8M Plus in September 2026, with the C kernel side
and the Linux harness that are now gone. They are facts about the part, so
they hold for the Rust. The full accounts are in
`docs/notes/imx8mp-gc-driver-notes.md` (the old
`NOTES.md`) and
`docs/notes/imx8mp-gc-bringup.md`.

Registers:

- **`MMUv2_AHB_CONTROL` (0x3a8) does not exist on this part.** It reads
  `0xdeaddeae`, the interconnect's pattern for an address no slave decodes.
  `hw::init` writes the non-secure grant alone and logs that the register is
  absent. Whether the grant is needed at all is open: the evidence says the
  AHB is already non-secure, since everything works.
- **`HI_AXI_CONFIG` (0x08) reads back 0** after the 0x2200 write. It is
  write-only or absent. The write stays; it is harmless either way.
- `HI_INTR_ENBL` does read back, so the register block itself is alive.
- **Never read the 0x0800+ state space from the CPU.** Two builds that read
  shader-state registers from the CPU rebooted the board, one of them after
  a draw that completed. Dozens of runs without such reads, many with
  deliberate GPU hangs, never did. Neither etnaviv nor the vendor driver
  reads at or above 0x800 from the CPU. The stall dump reads only the HI,
  PM and MC registers, and that is safe.

Clock gating:

- Module-level clock gating is on (`PM_POWER_CONTROLS` bit 0), with RA_HZ
  and RA_EZ excluded, and TX too on revision 0x6203.
- Whether a unit gated while stalled causes a GPU hang depends on which hang.
  On 2026-09-22, on the Verdin's i.MX8MP (revision 0x6204), the stall dumps of
  the register-heavy shader hang showed the gated set (PA, SE, RA, TX) and the
  busy set (FE, PE, SH) not intersecting. The dumps were from one build and one
  hang shape, and say nothing about gating during the approach to the hang.
- **Module clock gating does not cause the i.MX 8M Nano's hang** (revision
  0x6203, glmark2's `[loop]` scenes). Under the driver's default, most of the
  dumps in
  `tools/cts/log/2027-01-01-imx8mn-glmark2-b4639cc2-loophang/` and
  `tools/cts/log/2027-01-01-imx8mn-glmark2-59b844ac-loophang/` read PA, SE and
  RA busy and, by `MODULE_STATUS` (0x00200070), clock-gated at once. That
  overlap is not the cause: in board runs of one commit and one `[loop]` scene
  list the GPU hung in the control with no gating option
  (`tools/cts/log/2027-01-01-imx8mn-glmark2-36b01cd6-gatingctl/`), with GPIPE
  gating off, `PM_MODULE_CONTROLS` bit 22 set
  (`tools/cts/log/2027-01-01-imx8mn-glmark2-36b01cd6-gpipecgoff/`), and with
  all module gating off, `PM_POWER_CONTROLS` bit 0 clear
  (`tools/cts/log/2027-01-01-imx8mn-glmark2-36b01cd6-modulecgoff/`). With each
  option the front end stopped at the same place before the ring's idle WAIT
  as in the control, and the stall dumps show that the option was in force.
  `MODULE_STATUS` 0x00200070 is no sign of a fault: NXP's own driver reads it
  during normal rendering too (`docs/notes/imx8mn-gc-differences.md` 4.5).
- Limits of that result: the runs are too few to say whether an option changes
  how often the GPU hangs, and they are of revision 0x6203 alone. The cause of
  the hang is still open.
- NXP's galcore turns GPIPE clock gating off (`PM_MODULE_CONTROLS` bit 22) on
  revision 0x6203 (`gckHARDWARE_InitializeHardware`, HW). Our init
  (`hw::init_with`) does not set that bit by default. This difference does not
  explain the hang.
- **Neither galcore's register init nor the GPU clock causes that hang.** The
  GPU also hangs with the init galcore gives it, as far as
  `CONFIG_YAKOGL_IMX8MN_GC_INIT_AS_GALCORE` gives it, and with the GPU at
  400 MHz instead of 600 MHz. The board runs and their limits are in
  `docs/notes/imx8mn-gc-differences.md` 4.6.
- The pulse eater after the default init reads 0x015d0880: the value it reads
  after reset, 0x01590880, with `INTERNAL_DFS` (bit 18) set, as the init writes
  it. The reset's constant is 0x015B0880, which differs from 0x01590880 in bit
  17; that constant with bit 18 set would be 0x015F0880.

Shaders and hangs:

- `VS_TEMP_REGISTER_CONTROL` (0x080c) and `PS_TEMP_REGISTER_CONTROL`
  (0x100c) have a 6-bit `NUM_TEMPS` field, so 63 is the largest count either
  stage can program. A larger count is refused by name
  (`src/vivante/shader.rs`); it used to be masked (67 went out as 3).
- `VS/PS_START_PC` and `END_PC` are not programmed, and need not be: Mesa
  emits them only for parts without unified instruction memory, and this
  HALTI5 part has it. A program's extent comes from `RANGE_HIGH` and
  `ICACHE_COUNT`.
- A vertex shader hang is **correlated with** the temporary-register count
  but is **not a function of** it: on one ladder 26 temps pass and 27 hang,
  but a 28-temp, 95-instruction shader draws. So the ceiling the compiler
  uses is a mitigation, not a rule. Mesa's own bound (64 temps) would emit
  shaders that hang here. The measurement that would give a rule: run the
  same ladder at a second `num_out`, since the load-balancing word depends
  on `num_out` alone.
- **Recovery.** A fence wait that times out resets the GPU and restores it
  (`gc_render_recover()` in `driver/src/vivante/gc_render.c`: reset, init,
  MMU, ring). Work the reset threw away returns `-ECANCELED`; the deferred
  free treats it as done. On Zephyr the timeout is the OSAL's
  `GC_WAIT_FOREVER_MS` (2 s, `src/osal/zephyr_gc.c`), and recovery is always
  on. Measured on 2026-09-22: a dEQP sweep that used to stop the GPU for
  good at 1,431 cases completed 11,366 results with 2 recoveries. A reset is
  the floor, not the fix: the compiler must not emit a program that cannot
  terminate.

Still open (not measured):

1. Whether the GC7000 can bound shader execution in hardware (an
   instruction-count or watchdog limit).
2. Whether 24414 is the right idle-loop `WAIT` delay (core clock >> 15 at
   the assumed 800 MHz). It costs latency only.
3. Whether the tile-status cache flush in the epilogue is needed with no
   tile status.
4. Whether the instruction cache needs code padded or aligned beyond 64
   bytes.

## The STM32MP257F-DK's GC8000

The same Rust kernel side also targets the STM32MP257F-DK's GPU (Cortex-A35
image, plan #322, issues #7 and #1281). The identity, the power-up, the idle
and the RCC reset were read on the DK on 2026-11-21 with `mp2_gpu` (the
list under "Read on the board" below; records in
`docs/notes/stm32mp257f-dk-bringup.md`, "Step 4" and "Board verdicts",
commits 226cd9a2 and 2da6568d). Everything else here is still unrun on the
DK. How it differs from the i.MX8MP's GC7000UL:

- **Identity.** model 0x8000, revision 0x6205, product 0x80003, eco 0; the
  table-driven row is `hw::DB_STM32MP257F`, `GCNANOULTRA31_VIP2`, customer not
  matched (`driver/rust/src/gpu/vivante/hw.rs`; the ST row of the
  golden-stream shim is 3dd64152). Limits are Mesa's st row and Linux's hwdb
  (the comment above `DB_STM32MP257F`); 16 streams against the i.MX8MP's 8 (pre-study, section
  5.2, Q1 in `docs/notes/pre-study-stm32mp257f-dk.md`). The
  board image refuses any other model and revision with one line and resets
  through PSCI (`driver/zephyr/lib/board/stm32mp2/gc_power_mp2.c`).
- **Power.** Not the GPC and CCM of the i.MX8MP: the `vivante,gc` node has no
  "gpc" or "ccm" ranges, so `gpu_vivante_gc_rust.c` calls the weak
  `gc_board_power_on` (31e07d90), which `gc_power_mp2.c` implements
  through `yd_mp2_gpu_power_on`: OP-TEE's SCMI pseudo-TA (PERFORMANCE domain 1,
  POWER domain 0), then the gate and reset in `RCC_GPUCFGR` (offset 0x83C),
  then `HI_IDLE_STATE` until idle. The order and the register are in
  `driver/rust/src/soc/stm32mp2/power.rs` and `rcc.rs`; the
  offset is "unconfirmed from RM0457" there.
- **No IOMMU.** The GPU node has no `iommus` (ST's `stm32mp255.dtsi`,
  pre-study Q10, `docs/notes/pre-study-stm32mp257f-dk.md`), so the
  carveout is mapped flat in the GPU's own MMU v2, as on the i.MX8MP.
- **Carveout.** 64 MiB no-map `gpu-reserved` at 0xfa800000, below 4 GiB
  (`driver/zephyr/lib/board/stm32mp2/app.overlay`, pre-study Q10); the
  binding asks for at least 64 MiB (`driver/dts/bindings/gpu/vivante,gc.yaml`).
- **Interrupt.** GIC SPI 183, register block 0x48280000, 0x800 bytes
  (`app.overlay`). Nothing at or above 0x800 is read from the CPU
  (`gc_power_mp2.c`, as in "Hardware findings that still hold").
- **Samples.** `gc_fence` and `gc_clear` build for the DK's A35, with the
  power through `stm32mp2_gpu.h` (31e07d90, `driver/samples/zephyr/gc_fence/README.md`,
  `gc_clear/README.md`). That commit's message says "Not run on a board"; both have since run (items 8-10 below).

Read on the board (2026-11-21, `mp2_gpu` from U-Boot's `go`, image
`9e520020`, run `20261121-1107-mp2_gpu-9e520020`; the bring-up note's
"Step 4: `mp2_gpu`: PASS" and "Q1, Q6 and Q8"; verdict lines `verdict
gpu-identity`, `gpu-intr`, `gpu-idle`):

1. Identity: `identity ...: GC8000 rev 0x6205 product 0x80003 customer 0x15
   eco 0`, model 0x8000, features 0xe0687ca5, minor0 0xc9799eff, minor1
   0xfefbfadb, `table=1 streams=16`. The customer id is **0x15** (Q1; the
   row above does not match it). `mp2_gpu: verdict PASS model=0x8000
   rev=0x6205 product=0x80003 eco=0x0 customer=0x15 intr=ok idle=ok`.
2. `HI_INTR_ENBL` wrote 0xffffffff and read back 0xffffffff (then 0).
3. Idle: `IDLE_STATE` read 0x7fffffff after one read, both at power-up and in
   the reset-to-idle path (`reset: rcc 0x00000007 held, 0x00000006 released;
   idle 0x7fffffff after 1 reads`).
4. `RCC_GPUCFGR` polarity: bit 0 set means the reset is asserted. It read
   0x6 at entry, 0x7 with the reset held, 0x6 after the release. The bit
   needed several reads after the release before it cleared in the first run
   (rc=-5, `a=0x7`); the fix (2da6568d) waits a bounded number of
   reads, `rcc::RELEASE_READS`, and logs the count (1 in the re-run).
   Bit 2 reads set at entry and is not explained yet (bit 1 is the gate).
5. SCMI and OP-TEE: capability 0x8074, PERFORMANCE domain 1 at 800000 kHz
   (read, set, read back), POWER domain 0 on (set, read back); every SCMI
   status was 0 and there was no OP-TEE panic (Q3 for the power path).
6. Arch timer `CNTFRQ_EL0` 40 MHz (Q6) and the U-Boot hand-over (EL2, caches
   off, x0 = 1; Q8), from the same boots.
7. Nothing at or above 0x800 was read from the CPU, as the rule requires.

8. SPI 183 (INTID 215) reaches the A35: `gc_irq: spi=183 intid=215 enable=1
   … target=0x01 … route=ours`, and the fence's interrupt arrived.
   `GICD_IGROUPR6` reads 0 from non-secure (RAZ, `secext=1`), so
   `igroupr=0x00000000 … mismatch` next to `route=ours` is the expected
   pair, not a wrong group. `docs/notes/stm32mp257f-dk-bringup.md`,
   "gc_fence".
9. `gc_fence: fence 1 irqs 1 elapsed 4169 us irq-latency 21 us`, PASS
   (record `594b0206`).
10. `gc_clear: 256x128 wrong pixels 0 (clear 1 0, clear 2 0, guard 0)`, PASS:
    the clear reads back through the resolve engine.
11. 0x3A8 is not decoded on this board: `0xdeaddeac` after reset,
    `0xdeaddeae` after init (the interconnect's pattern for no slave), so no
    secure-AHB release is needed on the DK and the opt-in stays off. The
    reset reached idle on the first attempt: `reset-attempt n=1
    004=0x7fffffff`.
12. The 64 MiB carveout at 0xfa800000 works mapped Normal non-cacheable by
    the CPU (no cache maintenance) and identity-mapped by the GPU's MMU v2,
    for the ring, the page tables, the fence, the clears and the triangle.
13. The customer id read is 0x15 (`CHIP_CUSTOMER_ID`).
14. `gc_triangle` passes (2026-11-23): the three-apex read-back (red
    (128,19) = ee0809ff, green (35,111) = 09ee08ff, blue (220,111) =
    0908eeff), the outside check and 10506 covered pixels (8388..12582
    expected), `gc_triangle: PASS (0 failing checks)`, record
    `594b0209 00000001 0000290a 01000080`. `gl_test` case 1 also passes
    (10 checks ok, record `594b0103`). `docs/notes/stm32mp257f-dk-bringup.md`,
    steps 7-8.

All of items 8-14 are in `docs/notes/stm32mp257f-dk-bringup.md`, "Board
verdicts". The rule above still stands: nothing at or above 0x800 was read
from the CPU in any of these runs.

Still unverified on the board:

1. The core clock rate beyond the SCMI level read: PERFORMANCE domain 1 read
   back 800000 kHz, but the 800 MHz clock itself was never read
   (`app.overlay`).
2. A cacheable mapping of the carveout with clean/invalidate (Q14): only the
   non-cacheable one was tried.
3. The minimum reset assert time: the reset was held for one write and read
   back, and the shortest assert that still resets is unknown.
4. The GL regression set beyond case 1, and the display (P8, P9).

## Board runs, and what is left

The Verdin i.MX8MP is off the farm since 2026-11-16 (no return date); the
same i.MX8MP work (this GPU, the samples and dEQP below) runs on the
Armadillo-X2 (same SoC and GPU), with `tools/board.sh x2` (a kexec
development run). A record measured there says so.

Done on the Verdin iMX8M Plus, C kernel against Rust kernel, byte-identical
SNVS records: `gc_gl_triangle` (parity), `gc_gl_test` (regression set),
`gc_slint`, dEQP `fragment_ops.blend`, `shaders.texture_functions` and `fbo`
(RESULTS). Then the default flipped, and the four C files, kerneltest and its
gate row, the switch and NOTICE's etnaviv mention were removed (2026-10-03).

Left:

- The Armadillo-X2 `gc_gl_triangle` adopt run with the Rust kernel side.
- `gclab` and `gcgpu.ko` are removed (`git ls-files
  driver/tools/gclab` is empty).
- The galcore variants in the table above can be tried one at a time,
  measured, never folded in unmeasured.
