/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * stall_dump_test.c: the register lines of gc_render_stall_dump()
 * (gc_render.c, included here unchanged against shim/) on a register block
 * whose every register reads a value of its own. Prints the dump's lines;
 * stall_dump_test.sh compares them. A read at or above 0x800 ends the run
 * with status 1: on the board such a read from the CPU resets it
 * (driver/docs/vivante-kernel-rust.md).
 */
#include <stdio.h>
#include <stdlib.h>

#include <zephyr/kernel.h>

#define REGS 0x38000000u

static uint32_t reg_read(uintptr_t addr)
{
	uintptr_t off = addr - REGS;

	if (off >= 0x800u) {
		printf("FAIL  read of register 0x%lx, at or above 0x800\n", (unsigned long)off);
		exit(1);
	}
	return 0xa5000000u | (uint32_t)off;
}
#define sys_read32 reg_read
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

int main(void)
{
	gc_dev_get()->regs = REGS;
	gc_render_stall_dump("test");
	return 0;
}
