/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * imx8mp_lcdif_adopt.c -- the imx8mp_display_* API over an LCDIFv3 that the
 * previous kernel left running (yakogl,imx8mp-lcdif-adopt).
 *
 * The full pipeline (imx8mp_display.c) owns the Verdin's LCDIF1 -> DSIM ->
 * SN65DSI84 chain and can bring it up from cold. A board whose chain the
 * driver cannot yet bring up -- the Armadillo-X2's LCDIF3 -> PVI -> DW-HDMI
 * -> HDMI PHY -- still gets a picture on the crash route, because nothing is
 * shut down there: the chain keeps scanning whatever Linux last gave it, and
 * all an image has to do is point the layer at its own buffer. This file does
 * exactly that and nothing else. It never touches a clock, a power domain or
 * anything downstream of the LCDIF.
 *
 * Built instead of imx8mp_display.c (zephyr/CMakeLists.txt), so the samples
 * and the Qt glue call the same functions on either kind of board.
 *
 * With CONFIG_YAKOGL_X2_DISPLAY_SWITCH (the Armadillo-X2's boot-time adopt
 * or cold choice) the same functions are compiled as imx8mp_adopt_*: the
 * HDMI driver (drivers/display/display_yakogl_imx8mp_hdmi.c) owns the
 * imx8mp_display_* names and calls these when it decided to adopt.
 */
#define DT_DRV_COMPAT yakogl_imx8mp_lcdif_adopt

#include <zephyr/kernel.h>
#include <zephyr/device.h>
#include <zephyr/devicetree.h>
#include <zephyr/logging/log.h>
#include <errno.h>

#include "display_internal.h"

LOG_MODULE_REGISTER(imx8mp_disp, CONFIG_YAKOGL_DRV_DISPLAY_IMX8MP_LOG_LEVEL);

BUILD_ASSERT(DT_NUM_INST_STATUS_OKAY(DT_DRV_COMPAT) == 1,
	     "exactly one yakogl,imx8mp-lcdif-adopt node");

#define NODE DT_DRV_INST(0)

#if defined(CONFIG_YAKOGL_X2_DISPLAY_SWITCH)
#define FACADE(name) imx8mp_adopt_##name
#else
#define FACADE(name) imx8mp_display_##name
#endif

/* The two LCDIFv3 layer registers the adopt path writes besides the address
 * (imx8mp_lcdif.c has the whole map; these two are all this file needs). */
#define LCDC_V8_CTRLDESCL0_3      0x208
#define LCDC_V8_CTRLDESCL0_5      0x214
#define CTRLDESCL0_3_PITCH_MASK   0xffffu
#define CTRLDESCL0_5_BPP_MASK     GENMASK(27, 24)
#define CTRLDESCL0_5_BPP_32_ARGB8888 (0x9u << 24)

static mm_reg_t s_lcdif;
static struct imx8mp_display_info s_info;
static uint64_t s_linux_fb;   /* what the previous kernel was scanning */
static uint32_t s_linux_desc3, s_linux_desc5;   /* ...and its pitch and format */
static uint32_t s_our_pitch;   /* the pitch of our buffers */
static bool s_layout_ours;     /* the layer has our pitch and format */
/* The flips that do not wait. A call that writes the address and waits (on,
 * set_fb, off) clears s_flip_known, and the next flip or busy takes the state
 * from the registers first. */
static struct lcdif_flip s_flip;
static bool s_flip_known;

/* Our buffers are XRGB8888 whatever the previous client used (fbcon may run
 * RGB565), and their pitch is ours. Both go through the same shadow load as
 * the address that follows, so the panel switches in one frame. */
static void apply_our_layout(void)
{
	wr32(s_lcdif, LCDC_V8_CTRLDESCL0_3,
	     (s_linux_desc3 & ~CTRLDESCL0_3_PITCH_MASK) | s_our_pitch);
	wr32(s_lcdif, LCDC_V8_CTRLDESCL0_5,
	     (s_linux_desc5 & ~CTRLDESCL0_5_BPP_MASK) | CTRLDESCL0_5_BPP_32_ARGB8888);
	s_layout_ours = true;
}

static int adopt_init(const struct device *dev)
{
	ARG_UNUSED(dev);
	device_map(&s_lcdif, DT_REG_ADDR(NODE), DT_REG_SIZE(NODE), K_MEM_CACHE_NONE);
	return 0;
}
DEVICE_DT_INST_DEFINE(0, adopt_init, NULL, NULL, NULL, POST_KERNEL,
		      CONFIG_YAKOGL_DRV_DISPLAY_IMX8MP_INIT_PRIORITY, NULL);

const struct imx8mp_display_info *FACADE(info)(void)
{
	return &s_info;
}

bool FACADE(is_running)(void)
{
	return s_lcdif != 0 && lcdif_is_running(s_lcdif);
}

uint32_t FACADE(layer_control)(void)
{
	return s_lcdif != 0 ? lcdif_layer_control(s_lcdif) : 0u;
}

void FACADE(geometry)(uint32_t *width, uint32_t *height)
{
	*width = DT_PROP(NODE, hactive);
	*height = DT_PROP(NODE, vactive);
}

unsigned int FACADE(health)(void)
{
	return FACADE(is_running)() ? IMX8MP_DISPLAY_HEALTH_LCDIF_RUNNING : 0u;
}

/* No SN65DSI84 is this driver's to ask. */
int FACADE(bridge_irq_stat)(void)
{
	return -ENODEV;
}

uint64_t FACADE(scanout)(void)
{
	uint32_t w, h, pitch, bpp;
	uint64_t phys;

	if (s_lcdif == 0 || !lcdif_read_scanout(s_lcdif, &w, &h, &pitch, &bpp, &phys)) {
		return 0;
	}
	return phys;
}

int FACADE(on)(uintptr_t fb_phys, uint32_t pitch)
{
	uint32_t w, h, run_pitch, bpp;
	uint64_t phys;

	if (s_lcdif == 0) {
		return -ENODEV;
	}
	s_flip_known = false;
	if (!lcdif_read_scanout(s_lcdif, &w, &h, &run_pitch, &bpp, &phys)) {
		LOG_ERR("the LCDIF is not scanning: nothing to adopt (this mode never "
			"brings a chain up)");
		return -ENODEV;
	}
	/* The devicetree describes the buffer. A sink that scans less than
	 * that (a 1920x1080 capture device behind a 1920x1200 buffer) is
	 * scanned in place from the larger buffer: the picture is cropped,
	 * the buffer and its pitch stay the devicetree's. A mode larger than
	 * the buffer would read past it. */
	if (w == 0u || h == 0u || w > DT_PROP(NODE, hactive) ||
	    h > DT_PROP(NODE, vactive)) {
		LOG_ERR("the LCDIF runs %ux%u, the devicetree buffer is %ux%u", w, h,
			(unsigned int)DT_PROP(NODE, hactive),
			(unsigned int)DT_PROP(NODE, vactive));
		return -EINVAL;
	}
	if (w != DT_PROP(NODE, hactive) || h != DT_PROP(NODE, vactive)) {
		LOG_INF("the LCDIF runs %ux%u inside the %ux%u buffer: cropped", w, h,
			(unsigned int)DT_PROP(NODE, hactive),
			(unsigned int)DT_PROP(NODE, vactive));
	}
	if (pitch == 0u) {
		pitch = DT_PROP(NODE, hactive) * 4u;
	}
	/* What the previous kernel was scanning is captured once, at the first
	 * adopt: a second call finds our own buffer in the registers, and
	 * imx8mp_display_off() must hand back Linux's, not that. */
	if (s_linux_fb == 0u) {
		s_linux_fb = phys;
		s_linux_desc3 = rd32(s_lcdif, LCDC_V8_CTRLDESCL0_3);
		s_linux_desc5 = rd32(s_lcdif, LCDC_V8_CTRLDESCL0_5);
	}
	s_info.adopted = true;
	s_info.width = DT_PROP(NODE, hactive);   /* the buffer, not the sink */
	s_info.height = DT_PROP(NODE, vactive);
	s_info.bytes_pp = 4;
	s_info.on = true;

	/*
	 * No address: adopt and change nothing, as imx8mp_display.c does
	 * ("adopting can do without an address"). The samples call
	 * imx8mp_display_on(0, 0) first, to own the display before any GL
	 * work, and the real buffer comes later. Writing 0 here instead -- as
	 * this file did until 2026-10-01 -- points the LCDIF's DMA at physical
	 * address zero: 9 MB of boot ROM, CAAM secure RAM, OCRAM_S and the
	 * M7's TCM, scanned 60 times a second. On the Armadillo-X2 that wedged
	 * the interconnect within a second of the call: the UART stopped
	 * mid-line and the watchdog took the board (RESULTS.md at 275bb1519,
	 * "Armadillo-X2: first gc_slint run").
	 */
	if (fb_phys == 0u) {
		s_info.pitch = run_pitch;
		s_our_pitch = pitch;
		s_layout_ours = false;
		LOG_INF("adopting the LCDIF: %ux%u, %u bpp, pitch %u at 0x%llx, scan-out kept",
			w, h, bpp * 8u, run_pitch, (unsigned long long)phys);
		return 0;
	}

	s_info.pitch = pitch;
	s_our_pitch = pitch;
	LOG_INF("adopting the LCDIF: %ux%u, %u bpp, pitch %u at 0x%llx -> ours, pitch %u",
		w, h, bpp * 8u, run_pitch, (unsigned long long)phys, pitch);
	apply_our_layout();
	if (lcdif_set_fb(s_lcdif, fb_phys) != 0) {
		LOG_ERR("the LCDIF did not latch the first frame");
		return -ETIMEDOUT;
	}
	return 0;
}

int FACADE(set_fb)(uintptr_t fb_phys)
{
	if (!s_info.on) {
		return -ENODEV;
	}
	if (fb_phys == 0u) {
		return -EINVAL;   /* never scan out of physical zero; see above */
	}
	if (!s_layout_ours) {
		/* Adopted with no address: the first buffer of ours brings our
		 * pitch and format with it, in the same shadow load. */
		s_info.pitch = s_our_pitch;
		apply_our_layout();
	}
	s_flip_known = false;
	return lcdif_set_fb(s_lcdif, fb_phys);
}

static bool flip_ready(void)
{
	if (!s_info.on) {
		return false;
	}
	if (!s_flip_known) {
		lcdif_flip_settle(s_lcdif, &s_flip);
		s_flip_known = true;
	}
	return true;
}

int FACADE(flip)(uintptr_t fb_phys)
{
	if (!s_info.on) {
		return -ENODEV;
	}
	if (fb_phys == 0u) {
		return -EINVAL;   /* never scan out of physical zero; see above */
	}
	if (!s_layout_ours) {
		/* Adopted with no address: the first buffer of ours brings our
		 * pitch and format, and that one load is waited for, so no
		 * frame is scanned with one owner's layout and the other's
		 * address. */
		return FACADE(set_fb)(fb_phys);
	}
	(void)flip_ready();
	return lcdif_flip(s_lcdif, &s_flip, fb_phys);
}

bool FACADE(busy)(uintptr_t *shown, uintptr_t *pending)
{
	bool busy = flip_ready() && lcdif_flip_busy(s_lcdif, &s_flip);

	*shown = s_info.on ? (uintptr_t)s_flip.shown : 0u;
	*pending = busy ? (uintptr_t)s_flip.pending : 0u;
	return busy;
}

/* The backlight is the previous kernel's and stays as it is: nothing to turn
 * on after the first frame (the board layer calls this on every i.MX8MP
 * display driver, see imx8mp_display.h). */
void FACADE(backlight_on)(void)
{
}

void FACADE(off)(void)
{
	/* Nothing downstream is ours to stop, so "off" gives the panel back
	 * the buffer, pitch and format the previous kernel was scanning. */
	if (s_info.on && s_linux_fb != 0u) {
		wr32(s_lcdif, LCDC_V8_CTRLDESCL0_3, s_linux_desc3);
		wr32(s_lcdif, LCDC_V8_CTRLDESCL0_5, s_linux_desc5);
		(void)lcdif_set_fb(s_lcdif, s_linux_fb);
	}
	s_flip_known = false;
	s_layout_ours = false;
	s_info.on = false;
}
