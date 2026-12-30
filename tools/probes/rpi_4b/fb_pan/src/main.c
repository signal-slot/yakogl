/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * fb_pan: does the Pi 4's firmware grant a framebuffer four screens tall, and
 * does the display block (HVS) show when a pan is taken? Change 4 of
 * docs/notes/window-show-without-copy.md. How to build, run and read it:
 * README.md. The measurement is pan_core.c; this file is the board.
 *
 * No HVS register is written: the firmware owns the block. The console is the
 * mini UART alone, so the screen shows the plain colours.
 */
#include <zephyr/kernel.h>
#include <zephyr/sys/device_mmio.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/sys_io.h>

#include "pan_core.h"
#include "rpi_mbox.h"
#include "rpi_wdog.h"
#include "yakogl_record.h"

#define HVS_BASE 0xfe400000u /* bcm2711.dtsi:292-294, bus 0x7e400000 */
#define HVS_SIZE 0x8000u
#define TAG_GET_PHYSICAL 0x00040003u /* raspberrypi-firmware.h:99 */

static mm_reg_t hvs;
static struct rpi_fb fb;
static volatile bool finished;

/* The feeding stops after the verdict; the reset follows within 10 s. */
bool rpi_wdog_alive(void)
{
	return !finished;
}

static int b_alloc(uint32_t w, uint32_t h, uint32_t virt_h, struct pan_fb *out, uint32_t got[4])
{
	int rc = rpi_fb_alloc_virtual(w, h, virt_h, &fb, got);

	if (rc == 0) {
		*out = (struct pan_fb){ .phys = fb.phys, .pitch = fb.pitch, .size = fb.size };
	}
	return rc;
}

static void b_fill(uint32_t y, uint32_t rows, uint32_t w, uint32_t colour)
{
	for (uint32_t r = y; r < y + rows; r++) {
		uint32_t *p = (uint32_t *)(fb.cpu + (size_t)r * fb.pitch);

		for (uint32_t x = 0; x < w; x++) {
			p[x] = colour;
		}
	}
}

static int b_pan(uint32_t y)
{
	uint32_t echo = UINT32_MAX;
	int rc = rpi_fb_pan(y, &echo, NULL);

	return rc != 0 ? rc : echo == y ? 0 : -EIO;
}

static uint32_t b_rd(uint32_t off)
{
	return sys_read32(hvs + off);
}

static uint64_t b_now_us(void)
{
	return k_cyc_to_us_floor64(k_cycle_get_64());
}

static void b_wait_us(uint32_t us)
{
	if (us >= 50000u) {
		k_sleep(K_USEC(us));
	} else {
		k_busy_wait(us);
	}
}

static const struct pan_ops board = {
	.alloc = b_alloc,
	.fill = b_fill,
	.pan = b_pan,
	.rd = b_rd,
	.now_us = b_now_us,
	.wait_us = b_wait_us,
};

int main(void)
{
	static struct pan_result res[2];
	uint32_t size[2] = { 0, 0 }, n = 0;
	int rc;

	printk("fb_pan: build %s\n", FB_PAN_BUILD);
	rpi_wdog_announce();
	rc = rpi_mbox_init();
	if (rc == 0) {
		/* before any size is set: the display's own */
		rc = rpi_mbox_tag(TAG_GET_PHYSICAL, size, 2);
		printk("fb_pan: the firmware reports a %ux%u screen (%d)\n", size[0], size[1], rc);
		device_map(&hvs, HVS_BASE, HVS_SIZE, K_MEM_CACHE_NONE);
		pan_measure(&board, CONFIG_FB_PAN_WIDTH, CONFIG_FB_PAN_HEIGHT, CONFIG_FB_PAN_HOLD_S * 1000u,
			    &res[n++]);
		if (rc != 0 || size[0] < 320u || size[1] < 240u || size[0] > 4096u || size[1] > 2160u) {
			printk("fb_pan: the reported size is not used\n");
		} else if (size[0] == CONFIG_FB_PAN_WIDTH && size[1] == CONFIG_FB_PAN_HEIGHT) {
			printk("fb_pan: the reported size is the one measured\n");
		} else {
			pan_measure(&board, size[0], size[1], CONFIG_FB_PAN_HOLD_S * 1000u, &res[n++]);
		}
	} else {
		printk("fb_pan: no mailbox (%d)\n", rc);
		n = 1;
	}
	pan_verdict(res, n);
	/* tools/board.sh's result line: pass when both questions have an answer */
	printk(YK_RECORD_LINE_FMT, 0x594b0001u | YK_RECORD_KIND_APP << 8,
	       pan_answered(&res[0]) ? YK_RECORD_STATUS_PASS : YK_RECORD_STATUS_FAIL, 0u, 0u);
	finished = true;
	printk("fb_pan: feeding stopped, reset within 10 s\n");
	k_sleep(K_FOREVER);
	return 0;
}
