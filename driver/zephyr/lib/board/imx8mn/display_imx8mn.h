/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * What every image that drives the i.MX 8M Nano EVK's display chain
 * (yd_imx8mn_display_*, yakogl_drivers.h) needs from Zephyr: the seven
 * register ranges mapped, the I2C2 pads set, and the crate's services. Used
 * by the board layer's screen (screen_imx8mn.c) and by the sample
 * driver/samples/imx8mn_display800. The devicetree side is
 * display_i2c2.dtsi, included by the image's overlay.
 */
#ifndef DISPLAY_IMX8MN_H
#define DISPLAY_IMX8MN_H

#include <yakogl_drivers.h>

/* k_busy_wait, k_msleep and printk (a line of the crate is one console line,
 * at once); no I2C or GPIO: the ADV7535's bus is ip::imx_i2c in the crate. */
extern const struct yd_env imx8mn_display_env;

/* Set the I2C2 pads and map the register ranges into *bases. Once per image,
 * from a thread. 0, or pinctrl's negative errno with nothing mapped. */
int imx8mn_display_map(struct yd_imx8mn_display_bases *bases);

#endif /* DISPLAY_IMX8MN_H */
