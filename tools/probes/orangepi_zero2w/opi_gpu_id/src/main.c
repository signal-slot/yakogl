/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * opi_gpu_id: the Orange Pi Zero 2W's first GPU image (issue #33058). Each
 * step prints its line before the next one runs, so a step that hangs or
 * takes an external abort is the one after the last line:
 *
 *   1. the CCU, the PRCM and the GPU mapped;
 *   2. yd_h618_gpu_up: the power domain on, PLL_GPU at 432 MHz and locked,
 *      the reset deasserted, gpu0 at 216 MHz, the bus gate open
 *      (soc::h618::gpu_up), with the words as found and as left;
 *   3. yd_h618_gpu_ident: the job manager's identity, read with no write;
 *   4. yd_h618_gpu_probe: the reset, the G31's quirk writes, L2, shader
 *      cores and tiler (gpu::mali::jm::probe);
 *
 * then the GPU stopped and off. A GPU_ID other than the G31's (0x70930000 under
 * Armbian) stops at step 4 with nothing written to the GPU.
 */
#include <zephyr/kernel.h>
#include <zephyr/sys/device_mmio.h>
#include <zephyr/sys/printk.h>

#include <yakogl_drivers.h>
#include <noua.h>
#include <orangepi_zero2w.h>

static void delay_us(uint32_t us)
{
	k_busy_wait(us);
}

static uintptr_t map(uintptr_t phys, size_t len)
{
	mm_reg_t v;

	device_map(&v, phys, len, K_MEM_CACHE_NONE);
	return (uintptr_t)v;
}

static void print_ident(const char *when, const struct yd_h618_gpu_ident *i)
{
	printk("opi_gpu_id: %s: GPU_ID 0x%08x model %u L2_FEATURES 0x%08x CORE 0x%08x TILER 0x%08x "
	       "MEM 0x%08x MMU 0x%08x AS 0x%02x JS 0x%02x\n",
	       when, i->gpu_id, i->model, i->l2_features, i->core_features, i->tiler_features,
	       i->mem_features, i->mmu_features, i->as_present, i->js_present);
	printk("opi_gpu_id: %s: THREAD max %u wg %u barrier %u features 0x%08x tls %u COHERENCY 0x%x "
	       "AFBC 0x%x\n",
	       when, i->thread_max_threads, i->thread_max_workgroup_size,
	       i->thread_max_barrier_size, i->thread_features, i->thread_tls_alloc,
	       i->coherency_features, i->afbc_features);
	printk("opi_gpu_id: %s: TEXTURE 0x%08x 0x%08x 0x%08x 0x%08x JS_FEATURES 0x%x 0x%x 0x%x\n",
	       when, i->texture_features[0], i->texture_features[1], i->texture_features[2],
	       i->texture_features[3], i->js_features[0], i->js_features[1], i->js_features[2]);
	printk("opi_gpu_id: %s: SHADER 0x%x TILER 0x%x L2 0x%x STACK 0x%x present\n", when,
	       i->shader_present[0], i->tiler_present[0], i->l2_present[0], i->stack_present[0]);
}

int main(void)
{
	struct yd_h618_bases b;
	struct yd_h618_gpu_up up;
	struct yd_h618_gpu_ident id;
	struct yd_h618_gpu_probe p;
	uintptr_t gpu;
	int rc;

	printk("opi_gpu_id: build %s\n", OPI_GPU_ID_BUILD);
	noua_step(1);
	b.ccu = map(YD_H618_CCU_PHYS, 0x1000);
	b.prcm = map(YD_H618_PRCM_PHYS, 0x1000);
	gpu = map(YD_H618_GPU_PHYS, 0x40000);
	printk("opi_gpu_id: 1 mapped: CCU 0x%lx PRCM 0x%lx GPU 0x%lx\n", (unsigned long)b.ccu,
	       (unsigned long)b.prcm, (unsigned long)gpu);

	noua_step(2);
	rc = yd_h618_gpu_up(&b, delay_us, &up);
	printk("opi_gpu_id: 2 gpu_up rc %d refusal %u: PPU 0x%08x PLL_GPU 0x%08x -> 0x%08x GPU0 "
	       "0x%08x -> 0x%08x BGR 0x%08x -> 0x%08x, lock %u us, %u Hz\n",
	       rc, up.refusal, up.ppu_before, up.pll_before, up.pll, up.gpu0_before, up.gpu0,
	       up.bgr_before, up.bgr, up.lock_us, up.hz);
	if (rc != 0) {
		noua_verdict(NOUA_VERDICT_FAIL);
		orangepi_zero2w_end("opi_gpu_id: the GPU did not come up");
	}
	orangepi_zero2w_gpu_guard(&b, gpu);

	noua_step(3);
	rc = yd_h618_gpu_ident(gpu, &id);
	printk("opi_gpu_id: 3 ident rc %d\n", rc);
	print_ident("3", &id);

	noua_step(4);
	rc = yd_h618_gpu_probe(gpu, delay_us, &p);
	printk("opi_gpu_id: 4 probe rc %d stop %u refusal %u detail 0x%08x%08x: reset soft %u us "
	       "hard %u us, SHADER_CONFIG 0x%08x TILER_CONFIG 0x%08x -> 0x%08x, READY L2 0x%x "
	       "SHADER 0x%x TILER 0x%x\n",
	       rc, p.stop, p.refusal, p.detail[1], p.detail[0], p.soft_reset_us, p.hard_reset_us,
	       p.shader_config, p.tiler_config_read, p.tiler_config, p.ready[0], p.ready[1],
	       p.ready[2]);
	if (p.stop != YD_H618_PROBE_STOP_UNSUPPORTED) {
		print_ident("4", &p.ident);
	}
	printk("opi_gpu_id: %s\n", rc == 0 ? "PASS" : "FAIL");
	noua_verdict(rc == 0 ? NOUA_VERDICT_PASS : NOUA_VERDICT_FAIL);
	orangepi_zero2w_end("opi_gpu_id done");
}
