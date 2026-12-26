/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * opi_gpu_tri_hdmi: the triangle the Mali-G31 draws, on the HDMI output.
 *
 *   101-134  the display on (disp_common; opi_disp_bars' steps + 100), showing
 *            the render target while it is still black;
 *   1-4      the GPU powered, its identity, the job manager's bring-up;
 *   31-54    opi_gpu_tri's stages 3 to 5: the target becomes the triangle
 *            before the display's eyes, and is compared with Linux's picture;
 *   102      with CONFIG_OPI_TRI_HDMI_COPY: the target copied, enlarged;
 *   140-142  the registers printed, the picture held, the memory read again.
 *
 * The display engine reads the target in place (YD_H618_DISP_WINDOW): linear,
 * R, G, B, A in memory, which is its XBGR8888 with the alpha ignored (the
 * clear leaves alpha 0). The picture is in the middle of the screen on a dark
 * brown.
 *
 * The first line in memory is the top line on the screen and GL's bottom one,
 * so the triangle stands on its head against tools/mali/panfrost/tri/
 * pf_tri_g31.ppm, which was written from the last line up. That is not
 * corrected here: a surface that is shown is drawn top-down, by the viewport
 * (DrawCall::flip_y in src/mali/frame.rs), and pf_tri's frame is not such a
 * one. The display engine has no register for it.
 *
 * However the run ends, the display is turned off, then the GPU, before the
 * reset.
 */
#include <zephyr/arch/arm64/arm_mem.h>
#include <zephyr/devicetree.h>
#include <zephyr/kernel.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/util.h>
#include <string.h>

#include <yakogl_drivers.h>
#include <noua.h>
#include <orangepi_zero2w.h>

#include "disp_run.h"

#define NAME "opi_gpu_tri_hdmi"

/* The display's steps, after the GPU's. */
#define DISP_STEP0 100

/* The GPU's memory, as opi_gpu_tri's, and above it the copy's framebuffer:
 * apart from each other, the image, the kernel's virtual space and the
 * console's copy. Both are mapped Normal non-cacheable.
 */
#define ARENA_PHYS  0x62000000u
#define TARGET_PHYS (ARENA_PHYS + YD_H618_TRI_TARGET_OFFSET)
#define FB_PHYS     0x63200000u
BUILD_ASSERT(ARENA_PHYS >= DT_REG_ADDR(DT_CHOSEN(zephyr_sram)) + DT_REG_SIZE(DT_CHOSEN(zephyr_sram)));
BUILD_ASSERT(ARENA_PHYS >= CONFIG_KERNEL_VM_BASE + CONFIG_KERNEL_VM_SIZE);
BUILD_ASSERT(FB_PHYS >= ARENA_PHYS + YD_H618_TRI_ARENA_BYTES);
BUILD_ASSERT(FB_PHYS + YD_H618_DISP_FB_BYTES_1080P <= DT_REG_ADDR(DT_NODELABEL(noua_log)));

/* 0xRRGGBB: dark, no colour of the picture's, and dark blue if red and blue
 * are swapped */
#define BACKGROUND 0x402000u

/* The uptime the picture ends at: what follows (the memory read again, the
 * display off) is done by 12 s. */
#define HOLD_END_MS 11400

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
	printk(NAME ": %s\n", text);
}

static uint32_t copy(uint32_t mode, uint32_t write)
{
	return yd_h618_tri_enlarge((const uint8_t *)(uintptr_t)TARGET_PHYS, mode,
				   (uint32_t *)(uintptr_t)FB_PHYS, BACKGROUND, write);
}

/* What the display engine is to show, and that memory black (its picture for
 * now), before it reads any of it. */
static struct yd_h618_disp prepare(void)
{
	const bool in_place = !IS_ENABLED(CONFIG_OPI_TRI_HDMI_COPY);
	struct yd_h618_disp d = disp_config(in_place ? YD_H618_DISP_WINDOW : YD_H618_DISP_LAYER);

	disp_map_buffer(ARENA_PHYS, YD_H618_TRI_ARENA_BYTES);
	memset((void *)(uintptr_t)TARGET_PHYS, 0, YD_H618_TRI_TARGET_BYTES);
	if (in_place) {
		d.fb_pa = TARGET_PHYS;
		d.background = BACKGROUND;
		d.width = YD_H618_TRI_TARGET_WIDTH;
		d.height = YD_H618_TRI_TARGET_HEIGHT;
		d.pitch = YD_H618_TRI_TARGET_PITCH;
		d.format = YD_H618_DISP_XBGR8888;
	} else {
		uint32_t wrong;

		disp_step(STEP_FILL);
		disp_map_buffer(FB_PHYS, DISP_FB_BYTES);
		d.fb_pa = FB_PHYS;
		wrong = copy(d.mode, 1);
		if (wrong != 0u) {
			printk(NAME ": %u pixels wrong\n", wrong);
			disp_end(false, "the framebuffer does not hold what was written");
		}
	}
	/* the stores reach the DRAM before the display engine reads it */
	__asm__ volatile("dsb sy" ::: "memory");
	return d;
}

/* opi_gpu_tri's run: the GPU up, then its stages 3 to 5. */
static void draw(const struct yd_h618_tri *t)
{
	/* the CCU's page is one of the display's, mapped already */
	const struct yd_h618_bases b = {.ccu = YD_H618_CCU_PHYS, .prcm = YD_H618_PRCM_PHYS};
	const uintptr_t gpu = YD_H618_GPU_PHYS;
	struct yd_h618_gpu_up up;
	struct yd_h618_gpu_ident id;
	struct yd_h618_gpu_probe p;
	int rc;

	step(1);
	disp_map(YD_H618_PRCM_PHYS, 0x1000, K_MEM_CACHE_NONE);
	disp_map(YD_H618_GPU_PHYS, 0x40000, K_MEM_CACHE_NONE);

	step(2);
	rc = yd_h618_gpu_up(&b, delay_us, &up);
	printk(NAME ": 2 gpu_up rc %d refusal %u: PPU 0x%08x PLL_GPU 0x%08x -> 0x%08x GPU0 "
	       "0x%08x -> 0x%08x BGR 0x%08x -> 0x%08x, lock %u us, %u Hz\n",
	       rc, up.refusal, up.ppu_before, up.pll_before, up.pll, up.gpu0_before, up.gpu0,
	       up.bgr_before, up.bgr, up.lock_us, up.hz);
	if (rc != 0) {
		disp_end(false, "the GPU did not come up");
	}
	orangepi_zero2w_gpu_guard(&b, gpu);

	step(3);
	rc = yd_h618_gpu_ident(gpu, &id);
	printk(NAME ": 3 ident rc %d: GPU_ID 0x%08x model %u MMU 0x%08x TILER 0x%08x "
	       "COHERENCY 0x%x\n",
	       rc, id.gpu_id, id.model, id.mmu_features, id.tiler_features, id.coherency_features);

	step(4);
	rc = yd_h618_gpu_probe(gpu, delay_us, &p);
	printk(NAME ": 4 probe rc %d stop %u refusal %u detail 0x%08x%08x: reset %u us, "
	       "READY L2 0x%x SHADER 0x%x TILER 0x%x\n",
	       rc, p.stop, p.refusal, p.detail[1], p.detail[0], p.soft_reset_us, p.ready[0],
	       p.ready[1], p.ready[2]);
	if (rc != 0) {
		disp_end(false, "the job manager's bring-up failed");
	}

	rc = yd_h618_gpu_tri(gpu, t);
	if (rc != 0) {
		printk(NAME ": stopped at step %d\n", rc);
		disp_end(false, "the GPU did not draw the picture");
	}
}

int main(void)
{
	const struct yd_h618_tri t = {
		.arena = (uint8_t *)(uintptr_t)ARENA_PHYS,
		.arena_pa = ARENA_PHYS,
		.format = YD_H618_TRI_FORMAT_LPAE,
		.last_stage = 5,
		.step = step,
		.line = line,
		.delay_us = delay_us,
		.trace = noua_trace(),
	};
	struct yd_h618_disp d;
	uint32_t differing, wrong = 0;
	bool good;

	disp_open(NAME, OPI_DISP_BUILD, DISP_STEP0);
	d = prepare();
	disp_up(&d);
	draw(&t);
	if (IS_ENABLED(CONFIG_OPI_TRI_HDMI_COPY)) {
		disp_step(STEP_FILL);
		wrong = copy(d.mode, 1);
		__asm__ volatile("dsb sy" ::: "memory");
		printk(NAME ": the copy at 0x%x, %u pixels wrong\n", FB_PHYS, wrong);
		if (wrong != 0u) {
			disp_end(false, "the framebuffer does not hold the copy");
		}
	}
	printk(NAME ": the GPU's picture is on the screen (%s), its first line on top, at %lld ms\n",
	       IS_ENABLED(CONFIG_OPI_TRI_HDMI_COPY) ? "a copy, enlarged" : "the target in place",
	       (long long)k_uptime_get());

	good = disp_hold(&d, HOLD_END_MS);
	disp_step(STEP_REREAD);
	differing = yd_h618_tri_differing(&t);
	if (IS_ENABLED(CONFIG_OPI_TRI_HDMI_COPY)) {
		wrong = copy(d.mode, 0);
	}
	printk(NAME ": again: %u pixels of the target differ from Linux's, %u of the copy wrong\n",
	       differing, wrong);
	disp_end(good && differing == 0u && wrong == 0u, "the picture was held");
}
