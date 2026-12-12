/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The Mali OSAL's board half on the Forlinx OK3572-C
 * (src/osal/zephyr_mali_board.h; a CONFIG_YAKOGL_GPU_MALI image): the
 * Mali-G310's CSF firmware and the GPU's bring-up, yd_rk3572_osal_up, over
 * the RK3572's blocks (ok3572_c_gpu.c). The NanoPC-T6's half
 * (nanopc_t6/nanopc_t6_mali.c) is the pattern.
 *
 * - The firmware is fw/mali_csffw_blob.h, the header driver/tools/mkmalifw.sh
 *   makes, as on the NanoPC-T6 and the Verdin iMX95; here the image's build
 *   makes it from the file MALI_CSFFW names (the pinned linux-firmware file,
 *   tools/cts/deps.toml; lib/board/CMakeLists.txt says how; never
 *   committed). The G310 is arch 10.12, and linux-firmware's
 *   arm/mali/arch10.12/mali_csffw.bin is the same bytes as the arch10.8
 *   file the T6 embeds (docs/notes/pre-study-ok3572-c.md, section 4.3).
 * - osal_zephyr_mali_board_up maps the blocks and calls yd_rk3572_osal_up
 *   (board::ok3572_c_gpu in yakogl-drivers): PMU domain 1, the CRU gates,
 *   SCMI clock 462 over SMC, then GPU_ID, the soft reset, the L2, the
 *   firmware's boot and the group, the same code as the T6's after its
 *   power-on. A line goes to the console before each step of the power-on
 *   and after it. The arch timer's rate is CNTFRQ_EL0 as the entry before
 *   us left it.
 * - The OSAL polls the GPU: its interrupts (YD_RK3572_GPU_IRQ_*) are not
 *   connected.
 *
 * The watchdog is the board glue's (WDT0, ok3572_c.c): its timer feeds it up
 * to CONFIG_YAKOGL_OK3572_C_LIFETIME_S whatever the sample does, so the
 * OSAL's feed has nothing to mark here.
 */
#include <errno.h>

#include <zephyr/init.h>
#include <zephyr/kernel.h>
#include <zephyr/arch/arm64/lib_helpers.h> /* read_cntfrq_el0; after kernel.h */
#include <zephyr/sys/printk.h>

#include "osal_internal.h" /* struct osal_zephyr_mali_init */
#include "zephyr_mali_board.h"
#include "fw/mali_csffw_blob.h"
#include "ok3572_c_gpu.h"

int osal_zephyr_mali_board_up(const struct osal_zephyr_mali_init *fw,
			      const struct yd_t6_osal_mem *mem,
			      int (*clean)(uintptr_t addr, size_t len),
			      void (*delay_us)(uint32_t us),
			      void (*on_handover)(const struct yd_t6_gpu_up *h),
			      struct yd_t6_gpu_up *z1, struct yd_t6_submit_up *o)
{
	static struct yd_rk3572_gpu_power power;
	uint32_t timer_hz = (uint32_t)read_cntfrq_el0();
	struct yd_rk3572_bases b;
	mm_reg_t gpu;
	int rc;

	ok3572_c_gpu_map(&b, &gpu);
	rc = yd_rk3572_osal_up(&b, ok3572_c_smc, ok3572_c_gpu_step, gpu, YD_RK3572_GPU_SIZE,
			       fw->fw, fw->fw_len, timer_hz, mem, clean, delay_us, on_handover, z1,
			       &power, o);
	if (rc == -EINVAL) {
		printk("ok3572_c: gpu: yd_rk3572_osal_up refused its arguments (timer %u Hz)\n",
		       timer_hz);
		return rc;
	}
	ok3572_c_gpu_power_lines(&power);
	return rc;
}

void osal_zephyr_mali_board_feed(void)
{
}

static const struct osal_zephyr_mali_init ok3572_c_mali_fw = {
	.fw = mali_csffw_blob,
	.fw_len = MALI_CSFFW_SIZE,
};

const struct osal_zephyr_mali_init *osal_zephyr_mali_default_platform(void)
{
	return &ok3572_c_mali_fw;
}

static int ok3572_c_mali_fw_report(void)
{
	printk("ok3572_c: CSF firmware %u bytes embedded, built from a file with sha256 %s "
	       "(mkmalifw.sh's digest, not computed at run time)\n",
	       (unsigned int)MALI_CSFFW_SIZE, MALI_CSFFW_SHA256);
	return 0;
}
SYS_INIT(ok3572_c_mali_fw_report, APPLICATION, 0);
