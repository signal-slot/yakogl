/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The i.MX 8M Nano EVK's display chain in libyakogl_drivers.a (feature
 * imx8mn): driver/rust/src/soc/imx8mn/display.rs, module `ffi`. The structs
 * are the twins of `Bases` and `ffi::YdImx8mnMode` there; both sides pin the
 * sizes. Call prepare, draw the buffer at the mode's size, clean it from the
 * caches, then start.
 */
#ifndef IMX8MN_DISPLAY800_IMX8MN_DISPLAY_H
#define IMX8MN_DISPLAY800_IMX8MN_DISPLAY_H

#include <stddef.h>
#include <stdint.h>

#include <yakogl_drivers.h>

/* The blocks' register bases as mapped (physical: CCM 0x30380000,
 * CCM_ANALOG 0x30360000, GPC 0x303A0000, DISPLAY_BLK_CTRL 0x32E28000,
 * LCDIF 0x32E00000, MIPI_DSI 0x32E10000, I2C2 0x30A30000). */
struct yd_imx8mn_display_bases {
	uintptr_t ccm;
	uintptr_t anatop;
	uintptr_t gpc;
	uintptr_t blk;
	uintptr_t lcdif;
	uintptr_t dsim;
	uintptr_t i2c2;
};

/* The chosen mode. flags: bit 0 hsync high, 1 vsync high, 2 DE high.
 * stage: the failed step of display.rs's `stage` (0: none). */
struct yd_imx8mn_display_mode {
	uint32_t pixel_clock_hz;
	uint32_t hactive;
	uint32_t hfront;
	uint32_t hsync;
	uint32_t hback;
	uint32_t vactive;
	uint32_t vfront;
	uint32_t vsync;
	uint32_t vback;
	uint32_t flags;
	uint32_t lanes;
	uint32_t lane_rate_hz;
	uint32_t from_edid;
	uint32_t stage;
};

_Static_assert(sizeof(struct yd_imx8mn_display_bases) == 56, "display.rs Bases");
_Static_assert(sizeof(struct yd_imx8mn_display_mode) == 56, "display.rs YdImx8mnMode");

/* Clocks, power, block control, the ADV7535's probe and EDID, the mode;
 * logs "display: mode WxH@<Hz> from edid|fallback, fit <verdict>". */
int yd_imx8mn_display_prepare(const struct yd_env *env, const struct yd_imx8mn_display_bases *bases,
			      size_t fb_bytes, struct yd_imx8mn_display_mode *out);

/* yd_imx8mn_display_prepare with the mode forced to 1920x1080@60 (CEA VIC 16)
 * whatever the EDID, still read, prefers; the line says "forced" for
 * "from edid|fallback". */
int yd_imx8mn_display_prepare_1080p(const struct yd_env *env,
				    const struct yd_imx8mn_display_bases *bases, size_t fb_bytes,
				    struct yd_imx8mn_display_mode *out);

/* The pixel clock, LCDIF, DSIM and ADV7535 for `mode`, scanning out
 * fb_phys (XRGB8888, hactive x vactive, a line of hactive pixels). */
int yd_imx8mn_display_start(const struct yd_env *env, const struct yd_imx8mn_display_bases *bases,
			    struct yd_imx8mn_display_mode *mode, uint64_t fb_phys);

#endif
