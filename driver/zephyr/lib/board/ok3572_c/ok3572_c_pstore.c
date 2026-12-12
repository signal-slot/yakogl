/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The image's console, copied into the console zone of the board's Linux
 * ramoops (CONFIG_YAKOGL_OK3572_C_PSTORE_CONSOLE), so that Linux, booted
 * after the image's reset, hands it over as
 * /sys/fs/pstore/console-ramoops-0 and the runner reads it over ssh
 * (tools/board.sh ok3572-c, OK3572_IMAGE_CONSOLE=pstore;
 * docs/notes/ok3572-c-uboot-route.md, "The image's console through
 * pstore"). Every byte still goes to uart0 as before.
 *
 * The zone (the factory Linux, read on the board on 2026-12-12): the
 * reserved-memory node ramoops@40110000 (0xe0000 bytes, ecc 0), whose
 * console zone the kernel lists as "ramoops: console 0x80000@0x40140000".
 * Its layout is Linux's struct persistent_ram_buffer
 * (fs/pstore/ram_core.c): a 32-bit signature, the next write position and
 * the bytes held, then the ring of bytes. The console zone's signature is
 * PERSISTENT_RAM_SIG ("DBGC", 0x43474244) xor 0. At its probe Linux keeps a
 * zone whose signature matches and whose start is not past its size and
 * size not past the ring, as the previous boot's console. The zone lies in
 * no range Linux, U-Boot or this image loads into, and the board's DRAM
 * keeps it across the SoC reset of PSCI SYSTEM_RESET (the factory Linux's
 * own console-ramoops-0 after a reboot through an image, 2026-12-12).
 *
 * The copy is installed at PRE_KERNEL_1 98, after the UART console
 * (CONSOLE_INIT_PRIORITY) and before the board glue's report at 99: it
 * starts with the line "OK3572:B console up". The raw lines OK3572:A1/A2,
 * written before any init hook, are on uart0 only. The zone is mapped as
 * device memory (no cache to clean before the reset), and the size is
 * written before the start, so a reset between the two stores leaves a
 * header Linux accepts. A console longer than the ring keeps its last
 * bytes (Linux reads the ring from the start position on).
 */
#include <zephyr/kernel.h>
#include <zephyr/init.h>
#include <zephyr/sys/device_mmio.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/printk-hooks.h>
#include <zephyr/sys/libc-hooks.h>
#include <zephyr/sys/sys_io.h>

#define PRZ_SIG    0x43474244u /* PERSISTENT_RAM_SIG ^ 0, the console zone's */
#define PRZ_HEADER 12u         /* sig, start, size */
#define PRZ_START  4u
#define PRZ_SIZE   8u

BUILD_ASSERT(CONFIG_YAKOGL_OK3572_C_PSTORE_SIZE > 2u * PRZ_HEADER, "the zone holds its header and a ring");

static mm_reg_t s_zone;
static uint32_t s_cap, s_start, s_held;
static printk_hook_fn_t s_uart;

static int pstore_out(int c)
{
	unsigned int key = irq_lock();

	sys_write8((uint8_t)c, s_zone + PRZ_HEADER + s_start);
	s_start = (s_start + 1u == s_cap) ? 0u : s_start + 1u;
	if (s_held < s_cap) {
		s_held++;
	}
	/* the size first: start <= size holds after every store */
	sys_write32(s_held, s_zone + PRZ_SIZE);
	sys_write32(s_start, s_zone + PRZ_START);
	irq_unlock(key);
	return s_uart(c);
}

static int ok3572_c_pstore_init(void)
{
	s_uart = __printk_get_hook();
	if (s_uart == NULL) {
		return 0;
	}
	device_map(&s_zone, CONFIG_YAKOGL_OK3572_C_PSTORE_ADDR, CONFIG_YAKOGL_OK3572_C_PSTORE_SIZE,
		   K_MEM_CACHE_NONE);
	s_cap = CONFIG_YAKOGL_OK3572_C_PSTORE_SIZE - PRZ_HEADER;
	s_start = 0u;
	s_held = 0u;
	sys_write32(0u, s_zone + PRZ_SIZE);
	sys_write32(0u, s_zone + PRZ_START);
	sys_write32(PRZ_SIG, s_zone);
	__printk_hook_install(pstore_out);
	__stdout_hook_install(pstore_out);
	return 0;
}
SYS_INIT(ok3572_c_pstore_init, PRE_KERNEL_1, 98);

static int ok3572_c_pstore_report(void)
{
	if (s_zone != 0u) {
		printk("ok3572_c: console copied to the ramoops console zone 0x%x@0x%x "
		       "(Linux's /sys/fs/pstore/console-ramoops-0 after the reset)\n",
		       (unsigned int)CONFIG_YAKOGL_OK3572_C_PSTORE_SIZE,
		       (unsigned int)CONFIG_YAKOGL_OK3572_C_PSTORE_ADDR);
	}
	return 0;
}
SYS_INIT(ok3572_c_pstore_report, POST_KERNEL, 1);
