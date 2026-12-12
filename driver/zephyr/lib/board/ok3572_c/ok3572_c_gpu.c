/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The Forlinx OK3572-C's part of the Mali-G310's power-on (ok3572_c_gpu.h):
 * the RK3572's blocks mapped for soc::rk3572 of the drivers crate, the SMC
 * conduit to the BL31's SCMI clock server, and the console lines. The
 * NanoPC-T6's board half (nanopc_t6/nanopc_t6_mali.c) is the pattern: the
 * blocks are mapped here by their physical addresses and handed to the
 * crate, which holds the sequence.
 *
 * The addresses are yakogl_drivers.h's YD_RK3572_*_PHYS, pinned there
 * against soc::rk3572, which cites each (Rockchip kernel develop-6.12,
 * rk3572.dtsi). The SCMI channel's shared memory is DRAM below the first
 * bank Linux uses (0x4010f000, 0x100 bytes); it is mapped uncached, as the
 * BL31 reads and writes it behind the image's back. The GPU's QoS block
 * and its shaping word share one page.
 *
 * What the board measures (nothing here has run on it): the rate
 * CLOCK_RATE_GET answers after CLOCK_RATE_SET of 300 MHz. Until
 * soc::rk3572::MEASURED_RATE_HZ holds it, ok3572_c_gpu_power_lines prints
 * the line "ok3572_c: gpu: MEASURE ..." with the value to put there.
 */
#include <zephyr/kernel.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/util.h>

#include "ok3572_c_gpu.h"

#define P(fmt, ...) printk("ok3572_c: gpu: " fmt "\n", ##__VA_ARGS__)

#define PAGE_OF(a)   ((a) & ~0xfffUL)
#define OFFSET_OF(a) ((a) & 0xfffUL)

BUILD_ASSERT(PAGE_OF(YD_RK3572_QOS_GPU_PHYS) == PAGE_OF(YD_RK3572_SHAPING_GPU_PHYS),
	     "the QoS block and the shaping word are mapped as one page");

void ok3572_c_gpu_map(struct yd_rk3572_bases *b, mm_reg_t *gpu)
{
	static struct yd_rk3572_bases s_b;
	static mm_reg_t s_gpu;

	if (s_gpu == 0) {
		mm_reg_t cru, pmu, grf, qos, shmem;

		device_map(&cru, YD_RK3572_CRU_PHYS, 0x1000, K_MEM_CACHE_NONE);
		device_map(&pmu, YD_RK3572_PMU_PHYS, 0x1000, K_MEM_CACHE_NONE);
		device_map(&grf, YD_RK3572_SYS_GRF_PHYS, 0x1000, K_MEM_CACHE_NONE);
		device_map(&qos, PAGE_OF(YD_RK3572_QOS_GPU_PHYS), 0x1000, K_MEM_CACHE_NONE);
		device_map(&shmem, PAGE_OF(YD_RK3572_SCMI_SHMEM_PHYS), 0x1000, K_MEM_CACHE_NONE);
		device_map(&s_gpu, YD_RK3572_GPU_PHYS, YD_RK3572_GPU_SIZE, K_MEM_CACHE_NONE);
		s_b.cru = cru;
		s_b.pmu = pmu;
		s_b.grf = grf;
		s_b.qos = qos + OFFSET_OF(YD_RK3572_QOS_GPU_PHYS);
		s_b.shaping = qos + OFFSET_OF(YD_RK3572_SHAPING_GPU_PHYS);
		s_b.shmem = shmem + OFFSET_OF(YD_RK3572_SCMI_SHMEM_PHYS);
	}
	*b = s_b;
	*gpu = s_gpu;
}

uint64_t ok3572_c_smc(uint32_t fid)
{
	register uint64_t x0 __asm__("x0") = fid;
	register uint64_t x1 __asm__("x1") = 0;
	register uint64_t x2 __asm__("x2") = 0;
	register uint64_t x3 __asm__("x3") = 0;
	register uint64_t x4 __asm__("x4") = 0;
	register uint64_t x5 __asm__("x5") = 0;
	register uint64_t x6 __asm__("x6") = 0;
	register uint64_t x7 __asm__("x7") = 0;

	/* SMCCC: x0-x3 are results; x4-x17 may come back changed from a
	 * firmware older than SMCCC 1.1. */
	__asm__ volatile("smc #0"
			 : "+r"(x0), "+r"(x1), "+r"(x2), "+r"(x3), "+r"(x4), "+r"(x5), "+r"(x6),
			   "+r"(x7)
			 :
			 : "x8", "x9", "x10", "x11", "x12", "x13", "x14", "x15", "x16", "x17",
			   "memory");
	return x0;
}

static void found_lines(const struct yd_rk3572_gpu_power *p)
{
	P("PD_GPU as found: PWR 0x%08x MEM_STATUS 0x%08x CHAIN_STATUS 0x%08x REQ 0x%08x ACK 0x%08x "
	  "IDLE 0x%08x REPAIR_STATUS 0x%08x CLK_UNGATE 0x%08x GRF_FW 0x%08x",
	  p->pd_before[0], p->pd_before[1], p->pd_before[2], p->pd_before[3], p->pd_before[4],
	  p->pd_before[5], p->pd_before[6], p->pd_before[7], p->pd_before[8]);
	P("CRU as found: CLKSEL_CON(202) 0x%08x CLKSEL_CON(203) 0x%08x CLKGATE_CON(84) 0x%08x",
	  p->cru_before[0], p->cru_before[1], p->cru_before[2]);
}

static void domain_line(const struct yd_rk3572_gpu_power *p)
{
	P("PD_GPU on: %s, memory reset %s, waited %u/%u/%u/%u us (power, idle ack, idle, fw shift)",
	  p->pd_was_there ? "already on, nothing written" : "switched",
	  p->pd_mem_reset ? "ran" : "not needed", p->pd_waited_us[0], p->pd_waited_us[1],
	  p->pd_waited_us[2], p->pd_waited_us[3]);
}

void ok3572_c_gpu_step(uint32_t step, const struct yd_rk3572_gpu_power *so_far)
{
	switch (step) {
	case YD_RK3572_GPU_STEP_DOMAIN:
		found_lines(so_far);
		P("step 1 next: PD_GPU on (PMU domain 1)");
		break;
	case YD_RK3572_GPU_STEP_GATES:
		domain_line(so_far);
		P("step 2 next: the CRU gates of CLKGATE_CON(84)");
		break;
	case YD_RK3572_GPU_STEP_CLOCK:
		P("gates open: opened 0x%04x", so_far->opened);
		P("step 3 next: SCMI clock %u over SMC 0x%08x: RATE_SET %u Hz, enable, RATE_GET",
		  YD_RK3572_SCMI_CLK_GPU, YD_RK3572_SCMI_SMC_ID, YD_RK3572_GPU_DEFAULT_RATE_HZ);
		break;
	default:
		P("step %u next", step);
		break;
	}
}

static unsigned long long u64_of(const uint32_t w[2])
{
	return (unsigned long long)w[1] << 32 | w[0];
}

void ok3572_c_gpu_power_lines(const struct yd_rk3572_gpu_power *p)
{
	if (p->clock_done) {
		P("SCMI clock %u: asked %llu Hz, CLOCK_RATE_GET %llu Hz", YD_RK3572_SCMI_CLK_GPU,
		  u64_of(p->asked_hz), u64_of(p->rate_hz));
		P("CRU after: CLKSEL_CON(202) 0x%08x CLKSEL_CON(203) 0x%08x CLKGATE_CON(84) 0x%08x "
		  "(before: 0x%08x 0x%08x 0x%08x)",
		  p->cru_after[0], p->cru_after[1], p->cru_after[2], p->cru_before[0],
		  p->cru_before[1], p->cru_before[2]);
		if (p->measured) {
			P("rate as measured (soc::rk3572::MEASURED_RATE_HZ = %llu)",
			  u64_of(p->measured_hz));
		} else {
			P("MEASURE soc::rk3572::MEASURED_RATE_HZ = Some(%llu) (unset in this build: "
			  "any rate up to 1050 MHz was accepted)",
			  u64_of(p->rate_hz));
		}
	}
	if (p->on) {
		P("power on: PASS");
		return;
	}
	if (!p->pd_done) {
		P("power on stopped at step 1 (PD_GPU): refusal %u, the word polled read 0x%08x",
		  p->refusal, p->detail[0]);
	} else if (!p->gates_done) {
		domain_line(p);
		P("power on stopped at step 2 (gates): refusal %u, bit %u, CLKGATE_CON(84) 0x%08x",
		  p->refusal, p->detail[1], p->detail[0]);
	} else {
		P("power on stopped at step 3 (SCMI clock): refusal %u, message 0x%x, SCMI status "
		  "%d, detail 0x%08x%08x, SMC x0 0x%08x%08x",
		  p->refusal, p->message, p->status, p->detail[1], p->detail[0], p->smc_x0[1],
		  p->smc_x0[0]);
		if (p->refusal == YD_RK3572_GPU_REFUSAL_RATE) {
			P("the rate read back, %llu Hz, is refused (asked %llu Hz)",
			  u64_of(p->rate_hz), u64_of(p->asked_hz));
		}
	}
}
