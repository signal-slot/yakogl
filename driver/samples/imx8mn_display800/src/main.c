/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * imx8mn_display800: the i.MX 8M Nano EVK's HDMI output (LCDIF -> MIPI DSI ->
 * ADV7535) brought up by driver/rust/src/soc/imx8mn/display.rs, showing the
 * 800x800 test picture (frame.h) in a 1920x1080 frame, or full screen
 * when the sink's preferred mode is 800x800 itself. With
 * CONFIG_IMX8MN_DISPLAY800_FORCE_1080P the frame is always 1920x1080.
 * README.md.
 *
 * Console lines, in order:
 *   imx8mn_display800: start
 *   display: mode WxH@<pixel clock Hz> from edid|from fallback|forced, fit <verdict>
 *   imx8mn_display800: picture at X,Y in WxH, fb 0x<phys>
 *   imx8mn_display800: up, WxH on N lanes at <Hz> a lane
 * or "imx8mn_display800: failed at stage S (errno E)" for a failure.
 */
#include <zephyr/cache.h>
#include <zephyr/kernel.h>
#include <zephyr/kernel/internal/mm.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/util.h>

#include <stdint.h>

#include <yakogl_drivers.h>

#include "display_imx8mn.h"
#include "frame.h"

/* The largest mode the image draws: 1920x1080, the fallback and the forced one. */
#define FB_W 1920u
#define FB_H 1080u

static uint32_t fb[FB_W * FB_H] __aligned(64);

/* The Rust panic handler's hook (yakogl_drivers.h); this image does not
 * link driver/drivers/common/yd_zephyr.c. */
FUNC_NORETURN void yd_panic(const uint8_t *file, size_t file_len, uint32_t line)
{
	printk("imx8mn_display800: Rust panic at %.*s:%u\n", (int)file_len, (const char *)file, line);
	k_panic();
	CODE_UNREACHABLE;
}

int main(void)
{
	struct yd_imx8mn_display_bases b;
	struct yd_imx8mn_display_mode mode = {0};
	uint32_t ox, oy;
	uint64_t phys;
	int rc;

	printk("imx8mn_display800: start\n");
	rc = imx8mn_display_map(&b);
	if (rc != 0) {
		printk("imx8mn_display800: I2C2 pads not set (%d)\n", rc);
		return 0;
	}

	if (IS_ENABLED(CONFIG_IMX8MN_DISPLAY800_FORCE_1080P)) {
		rc = yd_imx8mn_display_prepare_1080p(&imx8mn_display_env, &b, sizeof(fb), &mode);
	} else {
		rc = yd_imx8mn_display_prepare(&imx8mn_display_env, &b, sizeof(fb), &mode);
	}
	if (rc != 0) {
		printk("imx8mn_display800: failed at stage %u (errno %d)\n", mode.stage, rc);
		return 0;
	}

	frame_draw(fb, mode.hactive, mode.vactive, &ox, &oy);
	sys_cache_data_flush_range(fb, (size_t)mode.hactive * mode.vactive * sizeof(fb[0]));
	phys = k_mem_phys_addr(fb);
	printk("imx8mn_display800: picture at %u,%u in %ux%u, fb 0x%llx\n", ox, oy, mode.hactive,
	       mode.vactive, (unsigned long long)phys);

	rc = yd_imx8mn_display_start(&imx8mn_display_env, &b, &mode, phys);
	if (rc != 0) {
		printk("imx8mn_display800: failed at stage %u (errno %d)\n", mode.stage, rc);
		return 0;
	}
	printk("imx8mn_display800: up, %ux%u on %u lanes at %u a lane\n", mode.hactive, mode.vactive,
	       mode.lanes, mode.lane_rate_hz);
	for (;;) {
		k_sleep(K_FOREVER);
	}
	return 0;
}
