/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * zephyr_timing.c - the time answers every Zephyr OSAL gives (zephyr.c,
 * zephyr_gc.c, zephyr_v3d.c), in one place so the three cannot drift apart:
 *
 *   OSAL_QUERY_CLOCK_NS    the 64-bit cycle counter in nanoseconds;
 *   OSAL_QUERY_CYCLES      the same counter as it is, with its rate (a draw
 *                          step's lap: no division);
 *   OSAL_QUERY_DRAW_STATS  one timed scope's draw steps (src/core/draw_steps.rs),
 *                          added to the totals osal_draw_stats returns;
 *   OSAL_QUERY_PMU_READ    the CPU's PMU counters (CONFIG_YAKOGL_DRAW_STEP_PMU);
 *   OSAL_QUERY_DRAW_PMU    one timed scope's PMU counts per step, added to the
 *                          totals osal_draw_pmu returns.
 *
 * Each OSAL's query op hands these five ids to osal_zephyr_timing_query.
 * Single-threaded by the GL contract, like the library that reports.
 */

#include <errno.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#include <zephyr/kernel.h>

#include "osal_internal.h"

/* src/core/draw_steps.rs OsalDrawStats has the same layout (its size is pinned
 * there to the same number) */
BUILD_ASSERT(sizeof(struct osal_draw_stats) == 8u * OSAL_DRAW_STEPS + 8u, "struct osal_draw_stats layout");
/* and OsalCycles, OsalPmuRead, OsalDrawPmu */
BUILD_ASSERT(sizeof(struct osal_cycles) == 16u, "struct osal_cycles layout");
BUILD_ASSERT(sizeof(struct osal_pmu_read) == 8u * OSAL_PMU_COUNTERS + 8u, "struct osal_pmu_read layout");
BUILD_ASSERT(sizeof(struct osal_draw_pmu) == 8u * OSAL_DRAW_STEPS * OSAL_PMU_COUNTERS + 4u * OSAL_PMU_COUNTERS + 4u,
	     "struct osal_draw_pmu layout");

static struct {
	bool reported;
	struct osal_draw_stats total;
} s_draw;

static int clock_ns(void *out, size_t out_sz)
{
#ifdef CONFIG_TIMER_HAS_64BIT_CYCLE_COUNTER
	if (out == NULL || out_sz != sizeof(uint64_t)) {
		return -EINVAL;
	}
	/* whole seconds and the remainder apart: the counter times 1e9
	 * overflows 64 bits after about 341 s at the Pi 4's 54 MHz */
	const uint64_t hz = (uint64_t)sys_clock_hw_cycles_per_sec();
	const uint64_t cyc = k_cycle_get_64();

	if (hz == 0u) {
		return -ENOTSUP;
	}
	*(uint64_t *)out = cyc / hz * 1000000000ull + cyc % hz * 1000000000ull / hz;
	return 0;
#else
	(void)out;
	(void)out_sz;
	return -ENOTSUP;
#endif
}

static int clock_cycles(void *out, size_t out_sz)
{
#ifdef CONFIG_TIMER_HAS_64BIT_CYCLE_COUNTER
	if (out == NULL || out_sz != sizeof(struct osal_cycles)) {
		return -EINVAL;
	}
	struct osal_cycles *c = out;

	c->hz = (uint64_t)sys_clock_hw_cycles_per_sec();
	if (c->hz == 0u) {
		return -ENOTSUP;
	}
	c->cycles = k_cycle_get_64();
	return 0;
#else
	(void)out;
	(void)out_sz;
	return -ENOTSUP;
#endif
}

static int draw_stats_add(const void *in, size_t in_sz)
{
	if (in == NULL || in_sz != sizeof(struct osal_draw_stats)) {
		return -EINVAL;
	}
	const struct osal_draw_stats *d = in;

	for (unsigned int i = 0; i < OSAL_DRAW_STEPS; i++) {
		s_draw.total.ns[i] += d->ns[i];
	}
	s_draw.total.untimed += d->untimed;
	s_draw.reported = true;
	return 0;
}

#ifdef CONFIG_YAKOGL_DRAW_STEP_PMU
/* ---- the PMU counts of the draw steps (CONFIG_YAKOGL_DRAW_STEP_PMU) ------
 *
 * ARMv8-A PMUv3 from EL1, as Zephyr's arch/arm64/core/pmuv3.c sets it up
 * (ID_AA64DFR0_EL1.PMUVer, PMCR_EL0.N), but with the event counters read
 * straight from PMEVCNTR<n>_EL0: no PMSELR select and ISB on each read, as
 * each lap reads all of them. Event numbers: ARM DDI 0487 (the common
 * events), ARM DDI 0500 Cortex-A53 TRM table "PMU events".
 *
 * The PMU is per CPU and the GL thread may move between the four cores, so
 * each CPU is set up the first time a read runs on it, and a read says which
 * CPU it was (the library drops a lap whose ends are on two CPUs). */

#include <zephyr/arch/arm64/lib_helpers.h>
#include <zephyr/sys/barrier.h>

#define PMU_EVENT_COUNTERS (OSAL_PMU_COUNTERS - 1u)
#define PMU_EVT_CPU_CYCLES 0x11u

static const uint32_t s_pmu_event[PMU_EVENT_COUNTERS] = {
	CONFIG_YAKOGL_DRAW_STEP_PMU_EVENT1, CONFIG_YAKOGL_DRAW_STEP_PMU_EVENT2,
	CONFIG_YAKOGL_DRAW_STEP_PMU_EVENT3, CONFIG_YAKOGL_DRAW_STEP_PMU_EVENT4,
	CONFIG_YAKOGL_DRAW_STEP_PMU_EVENT5, CONFIG_YAKOGL_DRAW_STEP_PMU_EVENT6,
};

/* PMCR_EL0 bits (ARM DDI 0487 D13.3) */
#define PMU_PMCR_E  BIT(0) /* enable */
#define PMU_PMCR_P  BIT(1) /* event counters to zero */
#define PMU_PMCR_C  BIT(2) /* cycle counter to zero */
#define PMU_PMCR_DP BIT(5) /* no cycle counting where events are prohibited (Secure, EL3), as TF-A sets it */
#define PMU_PMCR_LC BIT(6) /* 64-bit cycle counter */
#define PMU_PMCR_N(v) (((v) >> 11) & 0x1Fu)

static struct {
	/* per CPU: 0 not set up yet, else 1 + the event counters in use */
	uint8_t state[CONFIG_MP_MAX_NUM_CPUS];
	bool none; /* a CPU has no PMUv3 at EL1: every read refused */
	bool reported;
	struct osal_draw_pmu total;
} s_pmu;

/* This CPU's event counters, set up and started; irqs locked by the caller.
 * Returns how many event counters count (0..6), or -1 without a PMU. */
static int pmu_setup_this_cpu(void)
{
	const unsigned int ver = (read_sysreg(id_aa64dfr0_el1) >> 8) & 0xFu;

	if (ver == 0u || ver == 0xFu) {
		return -1; /* not implemented, or IMPLEMENTATION DEFINED */
	}
	/* N as EL1 sees it is MDCR_EL2.HPMN: the counters left to EL1 */
	unsigned int n = PMU_PMCR_N(read_sysreg(pmcr_el0));

	if (n > PMU_EVENT_COUNTERS) {
		n = PMU_EVENT_COUNTERS;
	}
	write_sysreg(0xFFFFFFFFu, pmcntenclr_el0);
	for (unsigned int i = 0; i < n; i++) {
		write_sysreg(i, pmselr_el0);
		barrier_isync_fence_full();
		/* filter bits 0: EL0 and EL1 counted, EL2 not; Non-secure as Secure EL1 */
		write_sysreg(s_pmu_event[i], pmxevtyper_el0);
	}
	/* the cycle counter's filter resets UNKNOWN (an earlier kernel may have
	 * set it): count EL0 and EL1 */
	write_sysreg(0u, pmccfiltr_el0);
	write_sysreg(0xFFFFFFFFu, pmovsclr_el0);
	write_sysreg(PMU_PMCR_E | PMU_PMCR_P | PMU_PMCR_C | PMU_PMCR_DP | PMU_PMCR_LC, pmcr_el0);
	barrier_isync_fence_full();
	uint32_t en = BIT(31); /* the cycle counter */

	for (unsigned int i = 0; i < n; i++) {
		if (s_pmu_event[i] != 0u) {
			en |= BIT(i);
		}
	}
	write_sysreg(en, pmcntenset_el0);
	barrier_isync_fence_full();
	return (int)n;
}

static int pmu_read(void *out, size_t out_sz)
{
	if (out == NULL || out_sz != sizeof(struct osal_pmu_read)) {
		return -EINVAL;
	}
	if (s_pmu.none) {
		return -ENOTSUP;
	}
	struct osal_pmu_read *r = out;
	/* no move to another CPU between the CPU's id and its counters */
	const unsigned int key = arch_irq_lock();
	const uint32_t cpu = arch_curr_cpu()->id;

	if (s_pmu.state[cpu] == 0u) {
		const int n = pmu_setup_this_cpu();

		if (n < 0) {
			s_pmu.none = true;
			arch_irq_unlock(key);
			return -ENOTSUP;
		}
		s_pmu.state[cpu] = (uint8_t)(1 + n);
	}
	const unsigned int n = s_pmu.state[cpu] - 1u;

	memset(r, 0, sizeof(*r));
	r->cpu = cpu;
	r->count[0] = read_sysreg(pmccntr_el0);
	/* PMEVCNTR<n>_EL0 beyond PMCR_EL0.N is UNDEFINED: read only those */
	switch (n) {
	case 6:
		r->count[6] = (uint32_t)read_sysreg(pmevcntr5_el0);
		__fallthrough;
	case 5:
		r->count[5] = (uint32_t)read_sysreg(pmevcntr4_el0);
		__fallthrough;
	case 4:
		r->count[4] = (uint32_t)read_sysreg(pmevcntr3_el0);
		__fallthrough;
	case 3:
		r->count[3] = (uint32_t)read_sysreg(pmevcntr2_el0);
		__fallthrough;
	case 2:
		r->count[2] = (uint32_t)read_sysreg(pmevcntr1_el0);
		__fallthrough;
	case 1:
		r->count[1] = (uint32_t)read_sysreg(pmevcntr0_el0);
		__fallthrough;
	default:
		break;
	}
	arch_irq_unlock(key);
	return 0;
}

static int draw_pmu_add(const void *in, size_t in_sz)
{
	if (in == NULL || in_sz != sizeof(struct osal_draw_pmu)) {
		return -EINVAL;
	}
	const struct osal_draw_pmu *d = in;

	for (unsigned int s = 0; s < OSAL_DRAW_STEPS; s++) {
		for (unsigned int c = 0; c < OSAL_PMU_COUNTERS; c++) {
			s_pmu.total.count[s][c] += d->count[s][c];
		}
	}
	s_pmu.total.unread += d->unread;
	s_pmu.reported = true;
	return 0;
}

bool osal_draw_pmu(struct osal_draw_pmu *out)
{
	if (!s_pmu.reported) {
		return false;
	}
	if (out != NULL) {
		*out = s_pmu.total;
		/* the counters every CPU set up count; the fewest of them is
		 * what every kept lap had */
		unsigned int n = PMU_EVENT_COUNTERS;

		for (unsigned int i = 0; i < CONFIG_MP_MAX_NUM_CPUS; i++) {
			if (s_pmu.state[i] != 0u && s_pmu.state[i] - 1u < n) {
				n = s_pmu.state[i] - 1u;
			}
		}
		out->event[0] = PMU_EVT_CPU_CYCLES;
		for (unsigned int i = 0; i < PMU_EVENT_COUNTERS; i++) {
			out->event[1u + i] = i < n ? s_pmu_event[i] : 0u;
		}
	}
	return true;
}
#else
bool osal_draw_pmu(struct osal_draw_pmu *out)
{
	ARG_UNUSED(out);
	return false;
}
#endif /* CONFIG_YAKOGL_DRAW_STEP_PMU */

int osal_zephyr_timing_query(uint32_t what, void *out, size_t out_sz)
{
	switch (what) {
	case OSAL_QUERY_CLOCK_NS:
		return clock_ns(out, out_sz);
	case OSAL_QUERY_CYCLES:
		return clock_cycles(out, out_sz);
	case OSAL_QUERY_DRAW_STATS:
#ifdef CONFIG_YAKOGL_DRAW_STEP_STATS
		return draw_stats_add(out, out_sz);
#else
		/* no totals kept: the library stops timing its draw steps
		 * (draw_steps.rs, the first refused report) */
		ARG_UNUSED(draw_stats_add);
		return -ENOTSUP;
#endif
	case OSAL_QUERY_PMU_READ:
#ifdef CONFIG_YAKOGL_DRAW_STEP_PMU
		return pmu_read(out, out_sz);
#else
		return -ENOTSUP;
#endif
	case OSAL_QUERY_DRAW_PMU:
#ifdef CONFIG_YAKOGL_DRAW_STEP_PMU
		return draw_pmu_add(out, out_sz);
#else
		return -ENOTSUP;
#endif
	default:
		return -ENOTSUP;
	}
}

bool osal_draw_stats(uint64_t ns[OSAL_DRAW_STEPS], uint32_t *untimed)
{
	if (!s_draw.reported) {
		return false;
	}
	if (ns != NULL) {
		memcpy(ns, s_draw.total.ns, sizeof(s_draw.total.ns));
	}
	if (untimed != NULL) {
		*untimed = s_draw.total.untimed;
	}
	return true;
}
