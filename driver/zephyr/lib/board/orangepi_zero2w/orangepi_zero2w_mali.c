/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The Mali OSAL's board half on the Orange Pi Zero 2W
 * (src/osal/zephyr_mali_jm_board.h; a CONFIG_YAKOGL_GPU_MALI image): the
 * H618's blocks mapped, the GPU powered (yd_h618_gpu_up), and the run's end
 * told to turn it off (orangepi_zero2w_gpu_guard).
 *
 * An image with a picture brings the display up first: its guard is to run
 * before the GPU's (orangepi_zero2w.h), and the CCU's page is then mapped.
 */
#include <errno.h>
#include <stdbool.h>

#include <zephyr/devicetree.h>
#include <zephyr/irq.h>
#include <zephyr/kernel.h>
#include <zephyr/kernel/mm.h>
#include <zephyr/sys/device_mmio.h>
#include <zephyr/sys/printk.h>

#include <yakogl_drivers.h>

#include "noua.h"
#include "orangepi_zero2w.h"
#include "zephyr_mali_jm_board.h"

/* The GPU's job interrupt: SPI 95, a level (Linux v6.18 sun50i-h616.dtsi:153-160,
 * the board's devicetree). The GPU's other two, MMU and GPU, stay off: what they
 * would say, a look at the registers finds. */
#define JOB_IRQ DT_IRQ_BY_NAME(DT_NODELABEL(gpu), job, irq)
BUILD_ASSERT(JOB_IRQ == 95 + 32, "SPI 95 is the GIC's interrupt 127");

static void job_isr(const void *arg)
{
	ARG_UNUSED(arg);
	if (!osal_zephyr_mali_jm_isr()) {
		irq_disable(JOB_IRQ);
	}
}

void osal_zephyr_mali_jm_board_irq_on(void)
{
	IRQ_CONNECT(JOB_IRQ, IRQ_DEFAULT_PRIORITY, job_isr, NULL, IRQ_TYPE_LEVEL);
	irq_enable(JOB_IRQ);
}

/* The page range at its physical address, unless it is there already (the
 * display's pages hold the CCU's). */
static int map(uintptr_t phys, size_t len)
{
	uintptr_t at = 0;
	mm_reg_t v;

	if (arch_page_phys_get((void *)phys, &at) == 0) {
		return at == phys ? 0 : -EFAULT;
	}
	device_map(&v, phys, len, K_MEM_CACHE_NONE);
	return v == phys ? 0 : -EFAULT;
}

static void delay_us(uint32_t us)
{
	k_busy_wait(us);
}

int osal_zephyr_mali_jm_board_up(uintptr_t *gpu, uint32_t **trace)
{
	static const struct yd_h618_bases b = {.ccu = YD_H618_CCU_PHYS, .prcm = YD_H618_PRCM_PHYS};
	static bool powered;
	struct yd_h618_gpu_up up = {0};
	int rc;

	*gpu = YD_H618_GPU_PHYS;
	*trace = noua_trace();
	if (powered) {
		return 0;
	}
	rc = map(YD_H618_CCU_PHYS, 0x1000);
	rc = rc != 0 ? rc : map(YD_H618_PRCM_PHYS, 0x1000);
	rc = rc != 0 ? rc : map(YD_H618_GPU_PHYS, 0x40000);
	if (rc != 0) {
		printk("orangepi_zero2w: the GPU's blocks are not mapped 1:1\n");
		return rc;
	}
	rc = IS_ENABLED(CONFIG_YAKOGL_ORANGEPI_ZERO2W_GPU_432MHZ) ? yd_h618_gpu_up_432(&b, delay_us, &up)
								  : yd_h618_gpu_up(&b, delay_us, &up);
	printk("orangepi_zero2w: GPU power rc %d refusal %u: PLL_GPU 0x%08x GPU0 0x%08x BGR 0x%08x, "
	       "lock %u us, %u Hz\n",
	       rc, up.refusal, up.pll, up.gpu0, up.bgr, up.lock_us, up.hz);
	if (rc != 0) {
		return rc;
	}
	orangepi_zero2w_gpu_guard(&b, YD_H618_GPU_PHYS);
	powered = true;
	return 0;
}
