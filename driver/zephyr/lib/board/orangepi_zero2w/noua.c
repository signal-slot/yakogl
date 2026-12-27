/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The Orange Pi Zero 2W without a UART (CONFIG_YAKOGL_ORANGEPI_ZERO2W_NOUA):
 * the console copied into DRAM, and a status word in the RTC, both read by
 * Linux after the image's reset (tools/probes/orangepi_zero2w/noua/README.md
 * has the route and its evidence).
 *
 * Two channels that do not depend on each other: the status word needs no
 * DRAM and is written from the first C code on; the log needs the DRAM's
 * content to survive the SPL's DRAM init.
 *
 * Order:
 *   z_arm64_el2_plat_init, z_arm64_el1_plat_init (MMU and data cache off):
 *     one store each, the stage. The RTC's bus clock is as U-Boot's script
 *     read it through, or the script would not have seen its token.
 *   PRE_KERNEL_1 1 (after the watchdog's arming at 0): the RTC and the log
 *     mapped uncached, the log emptied, the printk hook installed.
 *   PRE_KERNEL_1 98 (after the UART console, which installs its own hook at
 *     CONSOLE_INIT_PRIORITY): the hook again, before the UART's.
 *   A fatal error: its dump goes through printk into the log; the status
 *     word gets the verdict FATAL, then the run's end (orangepi_zero2w_end).
 *
 * The mappings are uncached: nothing has to be cleaned before the reset.
 */
#include <zephyr/devicetree.h>
#include <zephyr/fatal.h>
#include <zephyr/init.h>
#include <zephyr/kernel.h>
#include <zephyr/sys/device_mmio.h>
#include <zephyr/sys/libc-hooks.h>
#include <zephyr/sys/printk-hooks.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/util.h>

#include "noua.h"
#include "orangepi_zero2w.h"
#include "ramlog.h"

#define RTC_PHYS  DT_REG_ADDR(DT_NODELABEL(rtc))
#define LOG_NODE  DT_NODELABEL(noua_log)
#define LOG_PHYS  DT_REG_ADDR(LOG_NODE)
#define TRACE     0x10u    /* noua_trace: free in the script's record, which it zeroes */
#define ZONE_A    0x10000u /* below it: the U-Boot script's record and witness */
#define ZONE_B    0x20000u
#define ZONE_SIZE 0x10000u

BUILD_ASSERT(DT_REG_SIZE(LOG_NODE) == ZONE_B + ZONE_SIZE, "the log's two zones end the region");
BUILD_ASSERT(LOG_PHYS >= CONFIG_KERNEL_VM_BASE + CONFIG_KERNEL_VM_SIZE,
	     "the log lies above the kernel's virtual space, where it is mapped 1:1");

static mm_reg_t s_rtc;
static mm_reg_t s_log_map;
static struct ramlog s_log;
static printk_hook_fn_t s_next;
static uint32_t s_word = (uint32_t)NOUA_MARK << 24;
static bool s_fatal;
static uint32_t s_left = NOUA_LOG_ALL; /* noua_log_limit */
static uint32_t s_dropped;

/* Leaf functions of a few register accesses: they run with the MMU off. */
void z_arm64_el2_plat_init(void);
void z_arm64_el2_plat_init(void)
{
	*(volatile uint32_t *)(uintptr_t)(RTC_PHYS + NOUA_GP_ZEPHYR) =
		(uint32_t)NOUA_MARK << 24 | NOUA_STAGE_EL2;
}

void z_arm64_el1_plat_init(void);
void z_arm64_el1_plat_init(void)
{
	*(volatile uint32_t *)(uintptr_t)(RTC_PHYS + NOUA_GP_ZEPHYR) =
		(uint32_t)NOUA_MARK << 24 | NOUA_STAGE_EL1;
	/* Unaligned loads and stores of Normal memory do not trap
	 * (CONFIG_YAKOGL_RUST_UNALIGNED, and GCC's code). Zephyr's reset code
	 * clears the bit of the level it is entered at, EL2 here, and at EL1
	 * only adds bits to what the firmware left.
	 */
	write_sctlr_el1(read_sctlr_el1() & ~SCTLR_A_BIT);
}

static void word_set(uint32_t mask, uint32_t value)
{
	unsigned int key = irq_lock();

	s_word = (s_word & ~mask) | value;
	if (s_rtc != 0u) {
		sys_write32(s_word, s_rtc + NOUA_GP_ZEPHYR);
	}
	irq_unlock(key);
}

void noua_stage(enum noua_stage stage)
{
	word_set(0xffu, stage);
}

void noua_step(uint8_t step)
{
	word_set(0xffffu, (uint32_t)step << 8 | NOUA_STAGE_APP);
}

void noua_verdict(enum noua_verdict verdict)
{
	word_set(0xff0000u, (uint32_t)verdict << 16);
}

uint32_t *noua_trace(void)
{
	return (uint32_t *)(s_log_map + TRACE);
}

uint32_t noua_log_room(void)
{
	unsigned int key = irq_lock();
	uint32_t room = ramlog_room(&s_log);

	irq_unlock(key);
	return room;
}

uint32_t noua_log_limit(uint32_t bytes)
{
	unsigned int key = irq_lock();
	uint32_t dropped = s_dropped;

	s_left = bytes;
	s_dropped = 0u;
	irq_unlock(key);
	return dropped;
}

static int log_out(int c)
{
	unsigned int key = irq_lock();

	if (s_left == 0u) {
		s_dropped++;
	} else {
		ramlog_putc(&s_log, (uint8_t)c);
		if (s_left != NOUA_LOG_ALL) {
			s_left--;
		}
	}
	irq_unlock(key);
	return s_next != NULL ? s_next(c) : c;
}

static int noua_open(void)
{
	device_map(&s_rtc, RTC_PHYS, 0x400, K_MEM_CACHE_NONE);
	device_map(&s_log_map, LOG_PHYS, DT_REG_SIZE(LOG_NODE), K_MEM_CACHE_NONE);
	ramlog_init(&s_log, (volatile uint32_t *)(s_log_map + ZONE_A),
		    (volatile uint32_t *)(s_log_map + ZONE_B), ZONE_SIZE,
		    sys_read32(s_rtc + NOUA_GP_RUN));
	__printk_hook_install(log_out);
	noua_stage(NOUA_STAGE_LOG);
	return 0;
}
SYS_INIT(noua_open, PRE_KERNEL_1, 1);

static int noua_chain(void)
{
	printk_hook_fn_t now = __printk_get_hook();

	if (now != log_out) {
		s_next = now;
		__printk_hook_install(log_out);
	}
	__stdout_hook_install(log_out);
	noua_stage(NOUA_STAGE_CONSOLE);
	return 0;
}
SYS_INIT(noua_chain, PRE_KERNEL_1, 98);

static int noua_report(void)
{
	noua_stage(NOUA_STAGE_POST_KERNEL);
	printk("orangepi_zero2w: console copied to RAM at 0x%lx, run 0x%08x\n",
	       (unsigned long)LOG_PHYS, s_log.run);
	return 0;
}
SYS_INIT(noua_report, POST_KERNEL, 1);

void k_sys_fatal_error_handler(unsigned int reason, const struct arch_esf *esf)
{
	ARG_UNUSED(esf);
	(void)arch_irq_lock();
	noua_verdict(NOUA_VERDICT_FATAL);
	noua_stage(NOUA_STAGE_FATAL);
	if (s_fatal) {
		/* the report itself faulted: the watchdog ends the run */
		for (;;) {
			__asm__ volatile("wfi");
		}
	}
	s_fatal = true;
	(void)noua_log_limit(NOUA_LOG_ALL);
	printk("orangepi_zero2w: fatal error, reason %u\n", reason);
	orangepi_zero2w_end("fatal error");
}
