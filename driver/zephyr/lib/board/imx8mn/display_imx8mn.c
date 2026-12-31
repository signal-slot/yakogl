/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* The Zephyr side of the i.MX 8M Nano EVK's display chain (display_imx8mn.h). */
#include <zephyr/devicetree.h>
#include <zephyr/drivers/pinctrl.h>
#include <zephyr/kernel.h>
#include <zephyr/sys/device_mmio.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/util.h>

#include <errno.h>
#include <stdint.h>

#include "display_imx8mn.h"

/* The I2C2 pads (SCL, SDA) as the EVK's Linux sets them: display_i2c2.dtsi's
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

const struct yd_env imx8mn_display_env = {
	.ctx = NULL,
	.busy_wait_us = env_busy_wait_us,
	.sleep_ms = env_sleep_ms,
	.log = env_log,
	.i2c_write = env_no_i2c_write,
	.i2c_write_read = env_no_i2c_write_read,
	.gpio_set = env_no_gpio_set,
};

int imx8mn_display_map(struct yd_imx8mn_display_bases *bases)
{
	mm_reg_t virt[ARRAY_SIZE(ranges)];
	int rc;

	rc = pinctrl_apply_state(PINCTRL_DT_DEV_CONFIG_GET(DT_NODELABEL(i2c2)), PINCTRL_STATE_DEFAULT);
	if (rc != 0) {
		return rc;
	}
	for (size_t i = 0; i < ARRAY_SIZE(ranges); i++) {
		device_map(&virt[i], ranges[i].phys, ranges[i].size, K_MEM_CACHE_NONE);
	}
	*bases = (struct yd_imx8mn_display_bases){
		.ccm = virt[0],
		.anatop = virt[1],
		.gpc = virt[2],
		.blk = virt[3],
		.lcdif = virt[4],
		.dsim = virt[5],
		.i2c2 = virt[6],
	};
	return 0;
}
