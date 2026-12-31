/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * fb_plane: does the Pi 4's firmware show a buffer in our own memory as a
 * plane (the mailbox call SET_PLANE), and when does it take a new address? The
 * route docs/notes/window-show-without-copy.md names after the tall
 * framebuffer. How to build, run and read it: README.md. The measurement is
 * plane_core.c; this file is the board.
 *
 * No HVS register is written: the firmware owns the block. The console is the
 * mini UART alone, so the screen shows the plain colours.
 */
#include <errno.h>
#include <string.h>
#include <zephyr/cache.h>
#include <zephyr/kernel.h>
#include <zephyr/kernel/internal/mm.h>
#include <zephyr/sys/device_mmio.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/sys_io.h>

#include "plane_core.h"
#include "rpi_mbox.h"
#include "rpi_wdog.h"
#include "yakogl_record.h"

#define HVS_BASE 0xfe400000u /* bcm2711.dtsi:292-294, bus 0x7e400000 */
#define HVS_SIZE 0x8000u

/* raspberrypi-firmware.h (Raspberry Pi's Linux 6.12.123) */
#define TAG_GET_PHYSICAL     0x00040003u
#define TAG_GET_NUM_DISPLAYS 0x00040013u
#define TAG_GET_DISPLAY_ID   0x00040016u
#define TAG_SET_PLANE        0x00048015u
#define TAG_ANSWERED         0x80000000u

#define FB_W  CONFIG_FB_PLANE_WIDTH
#define FB_H  CONFIG_FB_PLANE_HEIGHT
#define WIN_W 800u
#define WIN_H 600u
#define PITCH 4096u /* 1024 pixels: wider than the window */
#define BYTES (PITCH * WIN_H)

BUILD_ASSERT(FB_W >= WIN_W && FB_H >= WIN_H, "the window fits the framebuffer");

/* The carve-out of src/osal/zephyr_v3d.c in small: a static of the image,
 * written through a Normal non-cacheable view. */
static uint8_t carve[PLANE_BUFS * BYTES] __aligned(4096) __noinit;
static uint8_t *nc;

static mm_reg_t hvs;
static struct rpi_fb fb;
static volatile bool finished;

/* The feeding stops after the verdict; the reset follows within 10 s. */
bool rpi_wdog_alive(void)
{
	return !finished;
}

static void b_fill(uint32_t which, uint32_t colour)
{
	const bool console = which == PLANE_CONSOLE;
	uint8_t *base = console ? fb.cpu : nc + which * BYTES;
	const uint32_t pitch = console ? fb.pitch : PITCH, w = console ? FB_W : WIN_W, h = console ? FB_H : WIN_H;

	for (uint32_t y = 0; y < h; y++) {
		uint32_t *p = (uint32_t *)(base + (size_t)y * pitch);

		for (uint32_t x = 0; x < pitch / 4u; x++) {
			p[x] = x < w ? colour : 0xff000000u;
		}
	}
}

static int b_set(const uint32_t msg[PLANE_WORDS])
{
	static bool shown;
	uint32_t t[3 + PLANE_WORDS] = { TAG_SET_PLANE, PLANE_WORDS * 4u, 0 };
	int rc;

	memcpy(&t[3], msg, PLANE_WORDS * 4u);
	rc = rpi_mbox_request_timed(t, ARRAY_SIZE(t), NULL);
	if (!shown) {
		/* Linux looks at no word of the answer; kept for the record. */
		shown = true;
		printk("fb_plane: the first answer (%d): tag code 0x%08x, words", rc, t[2]);
		for (uint32_t i = 0; i < PLANE_WORDS; i++) {
			printk(" %08x", t[3 + i]);
		}
		printk("\n");
	}
	return rc != 0 ? rc : (t[2] & TAG_ANSWERED) ? 0 : -EIO;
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

static const struct plane_ops board = {
	.fill = b_fill,
	.set = b_set,
	.rd = b_rd,
	.now_us = b_now_us,
	.wait_us = b_wait_us,
};

/* The ID of the firmware's display 0, the one its framebuffer is on. */
static uint32_t display_id(void)
{
	uint32_t n = 0, first = 0;
	int rc = rpi_mbox_tag(TAG_GET_NUM_DISPLAYS, &n, 1);

	printk("fb_plane: the firmware reports %u display(s) (%d)\n", n, rc);
	n = rc == 0 ? CLAMP(n, 1u, 4u) : 1u;
	for (uint32_t i = 0; i < n; i++) {
		uint32_t id = i;

		rc = rpi_mbox_tag(TAG_GET_DISPLAY_ID, &id, 1);
		printk("fb_plane: display %u has ID %u (%d)\n", i, id, rc);
		if (i == 0u && rc == 0) {
			first = id;
		}
	}
	return first;
}

static int prepare(struct plane_cfg *cfg)
{
	uint32_t size[2] = { 0, 0 }, got[4] = { 0 };
	uintptr_t phys = k_mem_phys_addr(carve);
	int rc = rpi_mbox_init();

	if (rc != 0) {
		printk("fb_plane: no mailbox (%d)\n", rc);
		return rc;
	}
	/* before any size is set: the display's own */
	rc = rpi_mbox_tag(TAG_GET_PHYSICAL, size, 2);
	printk("fb_plane: the firmware reports a %ux%u screen (%d)\n", size[0], size[1], rc);
	rc = rpi_fb_alloc_virtual(FB_W, FB_H, FB_H, &fb, got);
	printk("fb_plane: framebuffer %ux%u (%d): pitch %u phys 0x%08x\n", got[0], got[1], rc, fb.pitch, fb.phys);
	if (rc != 0) {
		return rc;
	}
	/* the cacheable alias written back and dropped once, then never used */
	rc = sys_cache_data_flush_and_invd_range(carve, sizeof(carve));
	if (rc != 0) {
		printk("fb_plane: the cache is not cleaned (%d)\n", rc);
		return rc;
	}
	k_mem_map_phys_bare(&nc, phys, sizeof(carve), K_MEM_PERM_RW | K_MEM_ARM_NORMAL_NC);
	device_map(&hvs, HVS_BASE, HVS_SIZE, K_MEM_CACHE_NONE);
	*cfg = (struct plane_cfg){
		.display = display_id(),
		.w = WIN_W,
		.h = WIN_H,
		.pitch = PITCH,
		.x = CONFIG_FB_PLANE_X,
		.y = CONFIG_FB_PLANE_Y,
		.phys = (uint32_t)phys,
		.console_phys = fb.phys,
		.hold_ms = CONFIG_FB_PLANE_HOLD_S * 1000u,
	};
	printk("fb_plane: %u buffers of %u bytes at phys 0x%08x\n", PLANE_BUFS, BYTES, cfg->phys);
	return 0;
}

int main(void)
{
	static struct plane_result res;
	struct plane_cfg cfg;

	printk("fb_plane: build %s\n", FB_PLANE_BUILD);
	rpi_wdog_announce();
	if (prepare(&cfg) == 0) {
		plane_measure(&board, &cfg, &res);
	}
	plane_verdict(&res);
	/* tools/board.sh's result line: pass when every question has an answer */
	printk(YK_RECORD_LINE_FMT, 0x594b0001u | YK_RECORD_KIND_APP << 8,
	       plane_answered(&res) ? YK_RECORD_STATUS_PASS : YK_RECORD_STATUS_FAIL, 0u, 0u);
	finished = true;
	printk("fb_plane: feeding stopped, reset within 10 s\n");
	k_sleep(K_FOREVER);
	return 0;
}
