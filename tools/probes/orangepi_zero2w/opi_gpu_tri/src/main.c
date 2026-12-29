/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * opi_gpu_tri: the Orange Pi Zero 2W's first triangle from Zephyr (issue
 * #33058, stages 3 to 5). Steps 1 to 4 are opi_gpu_id's: the blocks mapped,
 * the GPU powered and clocked, its identity, the job manager's bring-up.
 * Then yd_h618_gpu_tri (board::orangepi_zero2w_tri):
 *
 *   31-34  the page tables, AS0 enabled, the lock and flush protocol, the
 *          registers read back;
 *   41-43  a write-value job on slot 1 and its value in memory;
 *   51-54  pf_tri's vertex/tiler chain on slot 1, its fragment chain on
 *          slot 0, the target against the picture Linux's run drew.
 *
 * A step's number is recorded and its line printed before it runs, so a step
 * that hangs is the last one named; from step 31 on the register access that
 * hangs is named too (noua_trace). The run stops at the first failure. However
 * it ends, the GPU is stopped and powered off before the reset.
 */
#include <zephyr/arch/arm64/arm_mem.h>
#include <zephyr/cache.h>
#include <zephyr/devicetree.h>
#include <zephyr/kernel.h>
#include <zephyr/sys/device_mmio.h>
#include <zephyr/sys/printk.h>

#include <yakogl_drivers.h>
#include <noua.h>
#include <orangepi_zero2w.h>

/*
 * What the CPU and the GPU share, mapped Normal non-cacheable: the GPU is not
 * coherent. DRAM outside the image, because __nocache storage lies between
 * .data and .bss and would make zephyr.bin as large as the tiler heap. It is
 * above zephyr,sram and the kernel's virtual space, and below the console's
 * copy (noua_log); nothing else runs that could own it.
 */
#define ARENA_PHYS 0x62000000u
BUILD_ASSERT(ARENA_PHYS >= DT_REG_ADDR(DT_CHOSEN(zephyr_sram)) + DT_REG_SIZE(DT_CHOSEN(zephyr_sram)));
BUILD_ASSERT(ARENA_PHYS >= CONFIG_KERNEL_VM_BASE + CONFIG_KERNEL_VM_SIZE);
BUILD_ASSERT(ARENA_PHYS + YD_H618_TRI_ARENA_BYTES <= DT_REG_ADDR(DT_NODELABEL(noua_log)));

static void delay_us(uint32_t us)
{
	k_busy_wait(us);
}

static void step(uint32_t n)
{
	noua_step((uint8_t)n);
}

static void line(const char *text)
{
	printk("opi_gpu_tri: %s\n", text);
}

static uintptr_t map(uintptr_t phys, size_t len, uint32_t attr)
{
	mm_reg_t v;

	device_map(&v, phys, len, attr);
	return (uintptr_t)v;
}

static FUNC_NORETURN void end(bool pass, const char *why)
{
	printk("opi_gpu_tri: %s\n", pass ? "PASS" : "FAIL");
	noua_verdict(pass ? NOUA_VERDICT_PASS : NOUA_VERDICT_FAIL);
	orangepi_zero2w_end(why);
}

int main(void)
{
	struct yd_h618_bases b;
	struct yd_h618_gpu_up up;
	struct yd_h618_gpu_ident id;
	struct yd_h618_gpu_probe p;
	struct yd_h618_tri t = {
		.arena_pa = ARENA_PHYS,
		.format = IS_ENABLED(CONFIG_OPI_GPU_TRI_AARCH64_TABLES)
				  ? YD_H618_TRI_FORMAT_AARCH64
				  : YD_H618_TRI_FORMAT_LPAE,
		.last_stage = CONFIG_OPI_GPU_TRI_LAST_STAGE,
		.step = step,
		.line = line,
		.delay_us = delay_us,
		.trace = noua_trace(),
	};
	uintptr_t gpu;
	int rc;

	printk("opi_gpu_tri: build %s, up to stage %u\n", OPI_GPU_TRI_BUILD, t.last_stage);
	noua_step(1);
	b.ccu = map(YD_H618_CCU_PHYS, 0x1000, K_MEM_CACHE_NONE);
	b.prcm = map(YD_H618_PRCM_PHYS, 0x1000, K_MEM_CACHE_NONE);
	gpu = map(YD_H618_GPU_PHYS, 0x40000, K_MEM_CACHE_NONE);
	t.arena = (uint8_t *)map(ARENA_PHYS, YD_H618_TRI_ARENA_BYTES, K_MEM_ARM_NORMAL_NC);
	/* no line an earlier cacheable mapping (U-Boot's) left is written back
	 * over the GPU's memory later
	 */
	sys_cache_data_flush_and_invd_range(t.arena, YD_H618_TRI_ARENA_BYTES);
	printk("opi_gpu_tri: 1 mapped: CCU 0x%lx PRCM 0x%lx GPU 0x%lx, arena 0x%lx PA 0x%llx\n",
	       (unsigned long)b.ccu, (unsigned long)b.prcm, (unsigned long)gpu,
	       (unsigned long)(uintptr_t)t.arena, (unsigned long long)t.arena_pa);

	noua_step(2);
	rc = yd_h618_gpu_up(&b, delay_us, &up);
	printk("opi_gpu_tri: 2 gpu_up rc %d refusal %u: PPU 0x%08x PLL_GPU 0x%08x -> 0x%08x GPU0 "
	       "0x%08x -> 0x%08x BGR 0x%08x -> 0x%08x, lock %u us, %u Hz\n",
	       rc, up.refusal, up.ppu_before, up.pll_before, up.pll, up.gpu0_before, up.gpu0,
	       up.bgr_before, up.bgr, up.lock_us, up.hz);
	if (rc != 0) {
		end(false, "opi_gpu_tri: the GPU did not come up");
	}
	orangepi_zero2w_gpu_guard(&b, gpu);

	noua_step(3);
	rc = yd_h618_gpu_ident(gpu, &id);
	printk("opi_gpu_tri: 3 ident rc %d: GPU_ID 0x%08x model %u MMU 0x%08x TILER 0x%08x "
	       "COHERENCY 0x%x\n",
	       rc, id.gpu_id, id.model, id.mmu_features, id.tiler_features, id.coherency_features);

	noua_step(4);
	rc = yd_h618_gpu_probe(gpu, delay_us, &p);
	printk("opi_gpu_tri: 4 probe rc %d stop %u refusal %u detail 0x%08x%08x: reset %u us, "
	       "READY L2 0x%x SHADER 0x%x TILER 0x%x\n",
	       rc, p.stop, p.refusal, p.detail[1], p.detail[0], p.soft_reset_us, p.ready[0],
	       p.ready[1], p.ready[2]);
	if (rc != 0) {
		end(false, "opi_gpu_tri: the job manager's bring-up failed");
	}

	rc = yd_h618_gpu_tri(gpu, &t);
	if (rc != 0) {
		printk("opi_gpu_tri: stopped at step %d\n", rc);
	}
	end(rc == 0, "opi_gpu_tri done");
}
