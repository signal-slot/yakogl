/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * imx8mn_display800: the i.MX 8M Nano EVK's HDMI output (LCDIF -> MIPI DSI ->
 * ADV7535) brought up by driver/rust/src/soc/imx8mn/display.rs, showing the
 * 800x800 reference picture (pattern.h) in a 1920x1080 frame, or full screen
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
#include <zephyr/drivers/pinctrl.h>
#include <zephyr/kernel.h>
#include <zephyr/kernel/internal/mm.h>
#include <zephyr/sys/device_mmio.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/util.h>

#include <errno.h>
#include <stdint.h>

#include "imx8mn_display.h"
#include "pattern.h"

/* The largest mode the image draws: 1920x1080, the fallback and the forced one. */
#define FB_W 1920u
#define FB_H 1080u

static uint32_t fb[FB_W * FB_H] __aligned(64);

/* The I2C2 pads (SCL, SDA) as the EVK's Linux sets them: the overlay's
 * &i2c2 pinctrl; the controller itself is ip::imx_i2c's, not Zephyr's. */
PINCTRL_DT_DEFINE(DT_NODELABEL(i2c2));

struct range {
	uintptr_t phys;
	size_t size;
};

/* IMX8MNRM memory map; display.rs's PHYS. */
static const struct range ranges[] = {
	{0x30380000, 0x10000}, /* CCM: roots 0x8000-0xbf80, gates 0x4000-0x4650 */
	{0x30360000, 0x10000}, /* CCM_ANALOG: VIDEO_PLL1 0x28-0x30 */
	{0x303a0000, 0x10000}, /* GPC: 0xec-0x1fc, PGC 0xc00, 0xe80 */
	{0x32e28000, 0x1000},  /* DISPLAY_BLK_CTRL */
	{0x32e00000, 0x1000},  /* LCDIF */
	{0x32e10000, 0x1000},  /* MIPI_DSI */
	{0x30a30000, 0x1000},  /* I2C2 */
};

static void env_busy_wait_us(void *ctx, uint32_t us)
{
	ARG_UNUSED(ctx);
	k_busy_wait(us);
}

static void env_sleep_ms(void *ctx, uint32_t ms)
{
	ARG_UNUSED(ctx);
	k_msleep((int32_t)ms);
}

static void env_log(void *ctx, uint32_t level, const uint8_t *buf, size_t len)
{
	ARG_UNUSED(ctx);
	ARG_UNUSED(level);
	printk("%.*s\n", (int)len, (const char *)buf);
}

/* The ADV7535's bus is ip::imx_i2c inside the crate: the env's I2C and
 * GPIO are never used. */
static int env_no_i2c_write(void *ctx, uint32_t bus, const uint8_t *buf, size_t len)
{
	ARG_UNUSED(ctx);
	ARG_UNUSED(bus);
	ARG_UNUSED(buf);
	ARG_UNUSED(len);
	return -ENOTSUP;
}

static int env_no_i2c_write_read(void *ctx, uint32_t bus, const uint8_t *wbuf, size_t wlen,
				 uint8_t *rbuf, size_t rlen)
{
	ARG_UNUSED(ctx);
	ARG_UNUSED(bus);
	ARG_UNUSED(wbuf);
	ARG_UNUSED(wlen);
	ARG_UNUSED(rbuf);
	ARG_UNUSED(rlen);
	return -ENOTSUP;
}

static int env_no_gpio_set(void *ctx, uint32_t line, uint32_t value)
{
	ARG_UNUSED(ctx);
	ARG_UNUSED(line);
	ARG_UNUSED(value);
	return -ENOTSUP;
}

static const struct yd_env env = {
	.ctx = NULL,
	.busy_wait_us = env_busy_wait_us,
	.sleep_ms = env_sleep_ms,
	.log = env_log,
	.i2c_write = env_no_i2c_write,
	.i2c_write_read = env_no_i2c_write_read,
	.gpio_set = env_no_gpio_set,
};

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
	mm_reg_t virt[ARRAY_SIZE(ranges)];
	uint32_t ox, oy;
	uint64_t phys;
	int rc;

	printk("imx8mn_display800: start\n");
	rc = pinctrl_apply_state(PINCTRL_DT_DEV_CONFIG_GET(DT_NODELABEL(i2c2)), PINCTRL_STATE_DEFAULT);
	if (rc != 0) {
		printk("imx8mn_display800: I2C2 pads not set (%d)\n", rc);
		return 0;
	}
	for (size_t i = 0; i < ARRAY_SIZE(ranges); i++) {
		device_map(&virt[i], ranges[i].phys, ranges[i].size, K_MEM_CACHE_NONE);
	}
	b = (struct yd_imx8mn_display_bases){
		.ccm = virt[0],
		.anatop = virt[1],
		.gpc = virt[2],
		.blk = virt[3],
		.lcdif = virt[4],
		.dsim = virt[5],
		.i2c2 = virt[6],
	};

	if (IS_ENABLED(CONFIG_IMX8MN_DISPLAY800_FORCE_1080P)) {
		rc = yd_imx8mn_display_prepare_1080p(&env, &b, sizeof(fb), &mode);
	} else {
		rc = yd_imx8mn_display_prepare(&env, &b, sizeof(fb), &mode);
	}
	if (rc != 0) {
		printk("imx8mn_display800: failed at stage %u (errno %d)\n", mode.stage, rc);
		return 0;
	}

	pattern_draw(fb, mode.hactive, mode.vactive, &ox, &oy);
	sys_cache_data_flush_range(fb, (size_t)mode.hactive * mode.vactive * sizeof(fb[0]));
	phys = k_mem_phys_addr(fb);
	printk("imx8mn_display800: picture at %u,%u in %ux%u, fb 0x%llx\n", ox, oy, mode.hactive,
	       mode.vactive, (unsigned long long)phys);

	rc = yd_imx8mn_display_start(&env, &b, &mode, phys);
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
