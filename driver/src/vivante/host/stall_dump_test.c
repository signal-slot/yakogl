/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * stall_dump_test.c: the register lines of gc_render_stall_dump()
 * (gc_render.c, included here unchanged against shim/) on a register block
 * whose every register reads a value of its own. Prints the dump's lines;
 * stall_dump_test.sh compares them. A read at or above 0x800 ends the run
 * with status 1: on the board such a read from the CPU resets it
 * (driver/docs/vivante-kernel-rust.md).
 *
 *   stall_dump_test [dump]   the dump on a GPU whose vertex shader runs and
 *                            whose pixel shader, rasterizer and pixel engine
 *                            do not
 *   stall_dump_test pixel    the dump with those the other way round, and a
 *                            perf setting chosen before it
 *   stall_dump_test reset    a perf setting chosen, a reset, then the dump:
 *                            both selects end at 0
 *   stall_dump_test zero     the dump on a GPU whose shader counters, and the
 *                            rasterizer's and the pixel engine's, read 0
 *   stall_dump_test run      200 submits and no stall, a perf setting chosen
 *                            before and a reset half-way through the check
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <zephyr/kernel.h>

#define REGS 0x38000000u

/* The profile counters as galcore uses them: free-running, MC_PROFILE_CONFIG0
 * and, for the rasterizer, MC_PROFILE_CONFIG1 choosing which one a read
 * returns. */
static uint32_t config0, config1;
static bool vs_runs, ps_runs, all_zero;
static unsigned int accesses, config0_writes;
extern int64_t model_us;

static uint32_t counter(bool runs, uint32_t base)
{
	return base + (runs ? (uint32_t)model_us : 0u);
}

static uint32_t reg_read(uintptr_t addr)
{
	uintptr_t off = addr - REGS;

	accesses++;

	if (off >= 0x800u) {
		printf("FAIL  read of register 0x%lx, at or above 0x800\n", (unsigned long)off);
		exit(1);
	}
	if (all_zero && (off == 0x448u || off == 0x454u || off == 0x45cu)) {
		return 0;
	}
	if (off == 0x448u) { /* pixels, quads, primitives: a base each */
		return counter(ps_runs, 6000u + 100000u * (config1 >> 16 & 0xffu));
	}
	if (off == 0x45cu && config0 >> 24 == 9u) {
		return counter(vs_runs, 4294966000u); /* wraps in the dump's 5 ms */
	}
	if (off == 0x45cu && config0 >> 24 == 7u) {
		return counter(ps_runs, 2000u);
	}
	if (off == 0x454u && (config0 >> 16 & 0xffu) == 2u) {
		return counter(ps_runs, 3000u);
	}
	return 0xa5000000u | (uint32_t)off;
}

static void reg_write(uint32_t val, uintptr_t addr)
{
	accesses++;
	if (addr - REGS == 0x470u) {
		config0 = val;
		config0_writes++;
	}
	if (addr - REGS == 0x474u) {
		config1 = val;
	}
}
#define sys_read32 reg_read
#define sys_write32 reg_write
#ifndef BUILD_ASSERT
#define BUILD_ASSERT(cond, ...) _Static_assert(cond, "" __VA_ARGS__)
#endif

#include "../gc_render.c"

/* --- the shim's clock and log --- */
int64_t model_us;
unsigned int model_log_errors;
bool model_log_quiet;

int64_t model_advance(int64_t until_us, struct k_sem *sem)
{
	ARG_UNUSED(sem);
	return until_us;
}

/* --- the rest of the dump, which the Rust tests cover --- */
void gc_ring_dump(struct gc_dev *g)
{
	ARG_UNUSED(g);
	printf("gc_ring_dump\n");
}
void gc_mmu_dump(struct gc_dev *g)
{
	ARG_UNUSED(g);
}
void gc_irq_dump(struct gc_dev *g)
{
	ARG_UNUSED(g);
}
void gc_idle_state_decode(uint32_t idle)
{
	ARG_UNUSED(idle);
}

/* --- what a submit and a recovery call --- */
int gc_event_alloc(struct gc_dev *g, uint32_t fence, uint32_t timeout_ms)
{
	ARG_UNUSED(g);
	ARG_UNUSED(fence);
	ARG_UNUSED(timeout_ms);
	return 0;
}
int gc_ring_submit(struct gc_dev *g, const struct gc_submit *s, uint32_t event, uint32_t fence)
{
	ARG_UNUSED(s);
	ARG_UNUSED(event);
	g->fence_done = fence;
	return 0;
}
int gc_bringup_reset(mm_reg_t regs, const struct gc_identity *idp)
{
	ARG_UNUSED(regs);
	ARG_UNUSED(idp);
	config0 = 0;
	config1 = 0;
	return 0;
}
int gc_hw_init(struct gc_dev *g)
{
	ARG_UNUSED(g);
	return 0;
}
int gc_mmu_enable(struct gc_dev *g)
{
	ARG_UNUSED(g);
	return 0;
}
int gc_ring_init(struct gc_dev *g)
{
	ARG_UNUSED(g);
	return 0;
}

/* any setting that is none of the dump's selects */
#define CHOSEN 0x0a03000cu
#define CHOSEN1 0x03020100u

static int expect_selects(const char *when, uint32_t want0, uint32_t want1)
{
	if (config0 == want0 && config1 == want1) {
		printf("ok    MC_PROFILE_CONFIG0/1 0x%08x 0x%08x %s\n", want0, want1, when);
		return 0;
	}
	printf("FAIL  MC_PROFILE_CONFIG0/1 0x%08x 0x%08x %s, not 0x%08x 0x%08x\n", config0, config1,
	       when, want0, want1);
	return 1;
}

/* `n` submits, one a millisecond, each retired and waited for. */
static void submits(unsigned int n)
{
	const struct gc_submit s = { 0 };
	uint32_t fence;

	while (n-- > 0u) {
		model_us += 1000;
		if (gc_render_submit(&s, &fence) != 0 || gc_render_wait(fence, 2000) != 0) {
			printf("FAIL  a submit or its wait\n");
			exit(1);
		}
	}
}

static int run(void)
{
	int bad;

	s_ready = true;
	gc_dev_get()->fence_next = 1;
	vs_runs = true;
	ps_runs = true;
	submits(40);
	if (gc_render_reset_idle() != 0) {
		printf("FAIL  the idle reset\n");
		return 1;
	}
	bad = expect_selects("after a reset", 0, 0);
	gc_render_perf_select(CHOSEN, CHOSEN1);
	submits(160);
	bad |= expect_selects("chosen, after 160 submits", CHOSEN, CHOSEN1);
	printf("accesses %u, of them MC_PROFILE_CONFIG0 writes %u\n", accesses, config0_writes);
	return bad;
}

static int reset_then_dump(void)
{
	s_ready = true;
	gc_dev_get()->fence_next = 1;
	gc_render_perf_select(CHOSEN, CHOSEN1);
	if (gc_render_reset_idle() != 0) {
		printf("FAIL  the idle reset\n");
		return 1;
	}
	gc_render_stall_dump("test");
	return expect_selects("chosen, reset, after the dump", 0, 0);
}

int main(int argc, char **argv)
{
	const char *mode = argc > 1 ? argv[1] : "dump";
	int bad;

	gc_dev_get()->regs = REGS;
	if (strcmp(mode, "run") == 0) {
		return run();
	}
	if (strcmp(mode, "reset") == 0) {
		return reset_then_dump();
	}
	if (strcmp(mode, "pixel") == 0) {
		ps_runs = true;
		gc_render_perf_select(CHOSEN, CHOSEN1);
		gc_render_stall_dump("test");
		return expect_selects("chosen, after the dump", CHOSEN, CHOSEN1);
	}
	if (strcmp(mode, "zero") == 0) {
		all_zero = true;
	} else {
		vs_runs = true;
	}
	gc_render_stall_dump("test");
	bad = expect_selects("after the dump, none chosen", 0, 0);
	return bad;
}
