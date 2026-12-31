/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * display_yakogl_imx8mp_hdmi.c -- the i.MX 8M Plus HDMI output (LCDIF3 ->
 * PVI -> DesignWare HDMI TX -> HDMI PHY) as a Zephyr display device:
 * registration only. The register logic is Rust
 * (driver/rust/src/soc/imx8mp/hdmi_chain.rs and the modules it calls, written
 * from IMX8MPRM Rev. 3, in libyakogl_drivers.a); this file maps the seven
 * register ranges, fills the devicetree configuration and serialises the
 * calls with a mutex (a bring-up and a flip wait for frames: no spinlock).
 *
 * Two front ends over the one device:
 *  - Zephyr's display API (with CONFIG_DISPLAY): write() of a whole frame
 *    flips to that buffer by address (no copy; the buffer must be
 *    physically contiguous, identity-mapped DMA memory), blanking on/off
 *    stops and starts the scan-out, get_capabilities reports the mode as
 *    ARGB8888.
 *  - The imx8mp_display_* facade (src/display/imx8mp_display.h) the samples
 *    and the Qt glue already call, so an image moves from the adopt driver
 *    (yakogl,imx8mp-lcdif-adopt) to this one by devicetree and Kconfig only.
 *
 * Adopt or cold at boot (CONFIG_YAKOGL_X2_DISPLAY_SWITCH, the Armadillo-X2's
 * devicetree with both nodes): init asks the Rust decision
 * (driver/rust/src/soc/imx8mp/hdmi_boot.rs; register reads only) whether
 * LCDIF3 scans a frame buffer, prints one line naming the path ("x2 display:
 * adopt (...)" / "x2 display: cold (...)", with the mode), and from then on
 * hands every call either to the adopt driver -- src/display/
 * imx8mp_lcdif_adopt.c, compiled as imx8mp_adopt_*, so a kexec start whose
 * LCDIF3 runs is served exactly as before -- or to the cold path here.
 * CONFIG_YAKOGL_X2_DISPLAY_ADOPT / _COLD force the answer.
 *
 * Binding: dts/bindings/display/yakogl,imx8mp-hdmi.yaml. Design and board
 * plan: driver/docs/x2-hdmi-cold.md.
 */
#define DT_DRV_COMPAT yakogl_imx8mp_hdmi

#include <zephyr/kernel.h>
#include <zephyr/device.h>
#include <zephyr/devicetree.h>
#include <zephyr/logging/log.h>
#include <zephyr/sys/device_mmio.h>
#include <errno.h>
#include <string.h>

#if defined(CONFIG_DISPLAY)
#include <zephyr/drivers/display.h>
#endif

#include <yakogl_drivers.h>
#include <yakogl_drv/yd_env.h>

#include "imx8mp_display.h"

LOG_MODULE_REGISTER(imx8mp_hdmi, CONFIG_YAKOGL_DRV_DISPLAY_RUST_LOG_LEVEL);

BUILD_ASSERT(DT_NUM_INST_STATUS_OKAY(DT_DRV_COMPAT) == 1, "exactly one yakogl,imx8mp-hdmi node");

#define NREGS 7
/* reg-names order of the binding */
enum { R_HDMI, R_LCDIF, R_PHY, R_BLK, R_PVI, R_GPC, R_CCM };

struct hdmi_cfg {
	uintptr_t phys[NREGS];
	size_t size[NREGS];
	struct yd_imx8mp_hdmi_config yd;
};

struct hdmi_data {
	struct yd_imx8mp_hdmi_data yd;
	struct yd_env env;
	struct k_mutex lock;
	struct imx8mp_display_info info;
	bool mapped;
	/* The boot decision handed the display to the adopt driver; the last
	 * buffer given to it (for blanking off). */
	bool adopt;
	uint64_t adopt_fb;
	uint32_t adopt_pitch;
	/* The flips that do not wait (cold; the adopt driver keeps its own).
	 * A call that writes the address and waits (on, set_fb, off) clears
	 * flip_known, and the next flip or busy takes the state from the
	 * registers first. */
	struct yd_lcdif_flip flip;
	bool flip_known;
};

#if defined(CONFIG_YAKOGL_X2_DISPLAY_SWITCH)
BUILD_ASSERT(DT_HAS_COMPAT_STATUS_OKAY(yakogl_imx8mp_lcdif_adopt),
	     "the boot-time switch needs the yakogl,imx8mp-lcdif-adopt node");

/* src/display/imx8mp_lcdif_adopt.c under the switch's names. */
int imx8mp_adopt_on(uintptr_t fb_phys, uint32_t pitch);
int imx8mp_adopt_set_fb(uintptr_t fb_phys);
int imx8mp_adopt_flip(uintptr_t fb_phys);
bool imx8mp_adopt_busy(uintptr_t *shown, uintptr_t *pending);
uint64_t imx8mp_adopt_scanout(void);
void imx8mp_adopt_backlight_on(void);
void imx8mp_adopt_off(void);
const struct imx8mp_display_info *imx8mp_adopt_info(void);
bool imx8mp_adopt_is_running(void);
unsigned int imx8mp_adopt_health(void);
int imx8mp_adopt_bridge_irq_stat(void);
void imx8mp_adopt_geometry(uint32_t *width, uint32_t *height);
uint32_t imx8mp_adopt_layer_control(void);

#if defined(CONFIG_YAKOGL_X2_DISPLAY_ADOPT)
#define BOOT_CHOICE YD_IMX8MP_HDMI_BOOT_ADOPT
#define BOOT_FORCED "forced by CONFIG_YAKOGL_X2_DISPLAY_ADOPT"
#elif defined(CONFIG_YAKOGL_X2_DISPLAY_COLD)
#define BOOT_CHOICE YD_IMX8MP_HDMI_BOOT_COLD
#define BOOT_FORCED "forced by CONFIG_YAKOGL_X2_DISPLAY_COLD"
#else
#define BOOT_CHOICE YD_IMX8MP_HDMI_BOOT_AUTO
#define BOOT_FORCED "forced"
#endif

static const char *boot_why(uint32_t why)
{
	switch (why) {
	case YD_IMX8MP_HDMI_BOOT_WHY_RUNNING:
		return "LCDIF3 scanning a frame buffer";
	case YD_IMX8MP_HDMI_BOOT_WHY_FORCED:
		return BOOT_FORCED;
	case YD_IMX8MP_HDMI_BOOT_WHY_HDMIMIX_OFF:
		return "HDMIMIX off";
	case YD_IMX8MP_HDMI_BOOT_WHY_APB_CLOCK_OFF:
		return "HDMI APB clock off";
	case YD_IMX8MP_HDMI_BOOT_WHY_LCDIF_GATED:
		return "LCDIF3 gated or in reset";
	case YD_IMX8MP_HDMI_BOOT_WHY_LCDIF_STOPPED:
		return "LCDIF3 not scanning";
	case YD_IMX8MP_HDMI_BOOT_WHY_NO_FRAME_BUFFER:
		return "LCDIF3 layer not in DRAM";
	default:
		return "?";
	}
}

/* Decide, and say so in one line on the console (printk: whatever the log
 * level, the records show it). */
static void boot_decide(const struct hdmi_cfg *cfg, struct hdmi_data *d)
{
	struct yd_imx8mp_hdmi_boot b = {0};
	int rc = yd_imx8mp_hdmi_boot_decide(&d->yd, BOOT_CHOICE, &b);

	d->adopt = rc == 1;
	if (rc < 0) {
		printk("x2 display: cold (decision failed: %d), %ux%u at %u Hz\n", rc,
		       cfg->yd.hactive, cfg->yd.vactive, cfg->yd.pixel_clock_hz);
	} else if (d->adopt && b.width != 0u) {
		printk("x2 display: adopt (%s), %ux%u %u bpp pitch %u at 0x%llx\n",
		       boot_why(b.why), b.width, b.height, b.bytes_pp * 8u, b.pitch,
		       (unsigned long long)b.phys);
	} else if (d->adopt) {
		printk("x2 display: adopt (%s), no layer found to adopt\n", boot_why(b.why));
	} else if (b.width != 0u) {
		printk("x2 display: cold (%s: %ux%u at 0x%llx), %ux%u at %u Hz\n",
		       boot_why(b.why), b.width, b.height, (unsigned long long)b.phys,
		       cfg->yd.hactive, cfg->yd.vactive, cfg->yd.pixel_clock_hz);
	} else {
		printk("x2 display: cold (%s), %ux%u at %u Hz\n", boot_why(b.why),
		       cfg->yd.hactive, cfg->yd.vactive, cfg->yd.pixel_clock_hz);
	}
}
#define ADOPTING(d) ((d)->adopt)
#else
#define ADOPTING(d) false
#endif

#if defined(CONFIG_YAKOGL_X2_HDMI_DUMP)
/* Board plan (a)'s read list (driver/docs/x2-hdmi-cold.md), in its order,
 * printed as the golden file's lines. Only called when the decision adopted
 * a running chain: every block below is powered and clocked then. */
static void dump_one(const struct hdmi_cfg *cfg, uintptr_t *const base[NREGS], int r, uint32_t off,
		     int width)
{
	uintptr_t va = *base[r] + off;
	uint32_t v = width == 8 ? sys_read8(va) : sys_read32(va);

	printk("hdmi-dump: 0x%08lx %d 0x%0*x\n", (unsigned long)(cfg->phys[r] + off), width,
	       width == 8 ? 2 : 8, v);
}

static void hdmi_dump(const struct hdmi_cfg *cfg, uintptr_t *const base[NREGS])
{
	static const uint16_t ccm[] = {0x8b00, 0x8b80, 0xbc00, 0x45f0};
	static const uint16_t blk[] = {0x00, 0x10, 0x20, 0x40, 0x50, 0x60, 0x70,
				       0x80, 0x90, 0xa0, 0xb0, 0x200, 0x220, 0x230};
	static const uint16_t lcdif[] = {0x00,  0x10,  0x14,  0x18,  0x1c,  0x20,  0x24,  0x28,
					 0x30,  0x34,  0x200, 0x208, 0x20c, 0x210, 0x214, 0x21c,
					 0x220, 0x224, 0x228, 0x22c, 0x230, 0x234, 0x238};
	static const uint16_t ctl[] = {0x0000, 0x0001, 0x0002, 0x0003, 0x01ff, 0x0200, 0x0201,
				       0x0800, 0x0801, 0x0802, 0x0803, 0x0804, 0x10e0, 0x1200,
				       0x3000, 0x3004, 0x3006, 0x3007, 0x4001, 0x4002, 0x4004,
				       0x4005, 0x4006, 0x4100, 0x4101};
	static const uint16_t gpc[] = {0xd8, 0x190, 0x1cc};

	printk("hdmi-dump: begin (board plan (a) read list, adopted chain)\n");
	for (size_t i = 0; i < ARRAY_SIZE(ccm); i++) {
		dump_one(cfg, base, R_CCM, ccm[i], 32);
	}
	for (size_t i = 0; i < ARRAY_SIZE(blk); i++) {
		dump_one(cfg, base, R_BLK, blk[i], 32);
	}
	for (uint32_t o = 0; o <= 0x40; o += 4) {
		dump_one(cfg, base, R_PVI, o, 32);
	}
	for (size_t i = 0; i < ARRAY_SIZE(lcdif); i++) {
		dump_one(cfg, base, R_LCDIF, lcdif[i], 32);
	}
	for (uint32_t n = 1; n <= 47; n++) {
		dump_one(cfg, base, R_PHY, 4 * n, 32);
	}
	for (size_t i = 0; i < ARRAY_SIZE(ctl); i++) {
		dump_one(cfg, base, R_HDMI, ctl[i], 8);
		if (ctl[i] == 0x0804) {
			/* the frame composer's timing and control, 0x1000..0x1013 */
			for (uint32_t o = 0x1000; o <= 0x1013; o++) {
				dump_one(cfg, base, R_HDMI, o, 8);
			}
		}
	}
	for (size_t i = 0; i < ARRAY_SIZE(gpc); i++) {
		dump_one(cfg, base, R_GPC, gpc[i], 32);
	}
	printk("hdmi-dump: end\n");
}
#endif

static int hdmi_init(const struct device *dev)
{
	const struct hdmi_cfg *cfg = dev->config;
	struct hdmi_data *d = dev->data;
	uintptr_t *base[NREGS] = {
		[R_HDMI] = &d->yd.hdmi, [R_LCDIF] = &d->yd.lcdif, [R_PHY] = &d->yd.phy,
		[R_BLK] = &d->yd.blk,   [R_PVI] = &d->yd.pvi,     [R_GPC] = &d->yd.gpc,
		[R_CCM] = &d->yd.ccm,
	};

	k_mutex_init(&d->lock);
	for (int i = 0; i < NREGS; i++) {
		device_map(base[i], cfg->phys[i], cfg->size[i], K_MEM_CACHE_NONE);
	}
	yd_env_init(&d->env, (void *)dev);
	d->mapped = true;
#if defined(CONFIG_YAKOGL_X2_DISPLAY_SWITCH)
	boot_decide(cfg, d);
#if defined(CONFIG_YAKOGL_X2_HDMI_DUMP)
	if (d->adopt) {
		hdmi_dump(cfg, base);
	}
#endif
	if (d->adopt) {
		/* Nothing beyond the decision's reads: the adopt driver's. */
		return 0;
	}
#endif
	/* Reads only what is reachable: HDMIMIX may well be off here. */
	LOG_INF("hdmi: health 0x%x at init", yd_imx8mp_hdmi_health(&d->yd));
	return 0;
}

static int hdmi_on(const struct device *dev, uint64_t fb_phys, uint32_t pitch)
{
	const struct hdmi_cfg *cfg = dev->config;
	struct hdmi_data *d = dev->data;
	int rc;

	k_mutex_lock(&d->lock, K_FOREVER);
	if (ADOPTING(d)) {
#if defined(CONFIG_YAKOGL_X2_DISPLAY_SWITCH)
		rc = imx8mp_adopt_on((uintptr_t)fb_phys, pitch);
		if (rc == 0 && fb_phys != 0u) {
			d->adopt_fb = fb_phys;
			d->adopt_pitch = pitch;
		}
#endif
		k_mutex_unlock(&d->lock);
		return rc;
	}
	d->flip_known = false;
	rc = yd_imx8mp_hdmi_on(&cfg->yd, &d->yd, &d->env, fb_phys, pitch);
	d->info.on = d->yd.on != 0;
	d->info.adopted = d->yd.adopted != 0;
	d->info.width = d->yd.width;
	d->info.height = d->yd.height;
	d->info.pitch = d->yd.pitch;
	d->info.bytes_pp = 4;
	d->info.pixel_clock_hz = d->yd.tmds_hz;
	d->info.refresh_mhz = d->yd.refresh_mhz;
	k_mutex_unlock(&d->lock);
	return rc;
}

static int hdmi_set_fb(const struct device *dev, uint64_t fb_phys)
{
	struct hdmi_data *d = dev->data;
	int rc;

	k_mutex_lock(&d->lock, K_FOREVER);
	if (ADOPTING(d)) {
#if defined(CONFIG_YAKOGL_X2_DISPLAY_SWITCH)
		rc = imx8mp_adopt_set_fb((uintptr_t)fb_phys);
		if (rc == 0) {
			d->adopt_fb = fb_phys;
		}
#endif
	} else {
		d->flip_known = false;
		rc = yd_imx8mp_hdmi_set_fb(&d->yd, &d->env, fb_phys);
	}
	k_mutex_unlock(&d->lock);
	return rc;
}

/* d->lock held, cold: the flip state is the registers' */
static bool hdmi_flip_ready(struct hdmi_data *d)
{
	if (d->yd.on == 0u) {
		return false;
	}
	if (!d->flip_known) {
		yd_lcdif_flip_settle(d->yd.lcdif, &d->flip);
		d->flip_known = true;
	}
	return true;
}

static int hdmi_flip(const struct device *dev, uint64_t fb_phys)
{
	struct hdmi_data *d = dev->data;
	int rc = -ENODEV;

	k_mutex_lock(&d->lock, K_FOREVER);
	if (ADOPTING(d)) {
#if defined(CONFIG_YAKOGL_X2_DISPLAY_SWITCH)
		rc = imx8mp_adopt_flip((uintptr_t)fb_phys);
		if (rc == 0) {
			d->adopt_fb = fb_phys;
		}
#endif
	} else if (fb_phys == 0u) {
		rc = -EINVAL;
	} else if (hdmi_flip_ready(d)) {
		rc = yd_lcdif_flip_nowait(d->yd.lcdif, &d->flip, fb_phys);
		if (rc == 0) {
			d->yd.fb = fb_phys;
		}
	}
	k_mutex_unlock(&d->lock);
	return rc;
}

static bool hdmi_busy(const struct device *dev, uintptr_t *shown, uintptr_t *pending)
{
	struct hdmi_data *d = dev->data;
	bool busy = false;

	*shown = 0u;
	*pending = 0u;
	k_mutex_lock(&d->lock, K_FOREVER);
	if (ADOPTING(d)) {
#if defined(CONFIG_YAKOGL_X2_DISPLAY_SWITCH)
		busy = imx8mp_adopt_busy(shown, pending);
#endif
	} else if (hdmi_flip_ready(d)) {
		busy = yd_lcdif_flip_busy(d->yd.lcdif, &d->flip);
		*shown = (uintptr_t)d->flip.shown;
		*pending = busy ? (uintptr_t)d->flip.pending : 0u;
	}
	k_mutex_unlock(&d->lock);
	return busy;
}

static void hdmi_off(const struct device *dev)
{
	struct hdmi_data *d = dev->data;

	k_mutex_lock(&d->lock, K_FOREVER);
	if (ADOPTING(d)) {
#if defined(CONFIG_YAKOGL_X2_DISPLAY_SWITCH)
		imx8mp_adopt_off();
#endif
	} else {
		d->flip_known = false;
		yd_imx8mp_hdmi_off(&d->yd, &d->env);
	}
	d->info.on = false;
	k_mutex_unlock(&d->lock);
}

/* ---- Zephyr display API ------------------------------------------------ */

#if defined(CONFIG_DISPLAY)
static bool hdmi_is_on(const struct hdmi_data *d)
{
#if defined(CONFIG_YAKOGL_X2_DISPLAY_SWITCH)
	if (d->adopt) {
		return imx8mp_adopt_info()->on;
	}
#endif
	return d->yd.on != 0;
}

static int hdmi_write(const struct device *dev, const uint16_t x, const uint16_t y,
		      const struct display_buffer_descriptor *desc, const void *buf)
{
	const struct hdmi_cfg *cfg = dev->config;
	struct hdmi_data *d = dev->data;

	/* Whole frames only: the write is a flip to that buffer. */
	if (x != 0 || y != 0 || desc->width != cfg->yd.hactive ||
	    desc->height != cfg->yd.vactive || desc->frame_incomplete) {
		return -ENOTSUP;
	}
	if (!hdmi_is_on(d)) {
		return hdmi_on(dev, (uint64_t)(uintptr_t)buf, (uint32_t)desc->pitch * 4u);
	}
	return hdmi_set_fb(dev, (uint64_t)(uintptr_t)buf);
}

static int hdmi_blanking_on(const struct device *dev)
{
	hdmi_off(dev);
	return 0;
}

static int hdmi_blanking_off(const struct device *dev)
{
	struct hdmi_data *d = dev->data;

	/* Scanning resumes on the last buffer; before the first write there
	 * is none, and the first write starts the display. */
	if (ADOPTING(d)) {
		return d->adopt_fb != 0 ? hdmi_on(dev, d->adopt_fb, d->adopt_pitch) : 0;
	}
	return d->yd.fb != 0 ? hdmi_on(dev, d->yd.fb, d->yd.pitch) : 0;
}

static void hdmi_get_capabilities(const struct device *dev, struct display_capabilities *caps)
{
	const struct hdmi_cfg *cfg = dev->config;

	memset(caps, 0, sizeof(*caps));
	caps->x_resolution = (uint16_t)cfg->yd.hactive;
	caps->y_resolution = (uint16_t)cfg->yd.vactive;
	caps->supported_pixel_formats = PIXEL_FORMAT_ARGB_8888;
	caps->current_pixel_format = PIXEL_FORMAT_ARGB_8888;
	caps->current_orientation = DISPLAY_ORIENTATION_NORMAL;
}

static int hdmi_set_pixel_format(const struct device *dev, const enum display_pixel_format pf)
{
	ARG_UNUSED(dev);
	return pf == PIXEL_FORMAT_ARGB_8888 ? 0 : -ENOTSUP;
}

static DEVICE_API(display, hdmi_api) = {
	.blanking_on = hdmi_blanking_on,
	.blanking_off = hdmi_blanking_off,
	.write = hdmi_write,
	.get_capabilities = hdmi_get_capabilities,
	.set_pixel_format = hdmi_set_pixel_format,
};
#define HDMI_API (&hdmi_api)
#else
#define HDMI_API NULL
#endif

/* ---- the devicetree instance ------------------------------------------- */

#define NODE DT_DRV_INST(0)

#define FLAG_IF(cond, flag) ((cond) ? (flag) : 0u)
#define SEL_FLAGS(prop, set, one)                                                              \
	COND_CODE_1(DT_NODE_HAS_PROP(NODE, prop),                                              \
		    ((set) | FLAG_IF(DT_PROP(NODE, prop) != 0, (one))), (0u))

#define HDMI_FLAGS                                                                             \
	(FLAG_IF(DT_PROP(NODE, hsync_active), YD_IMX8MP_HDMI_HSYNC_HIGH) |                     \
	 FLAG_IF(DT_PROP(NODE, vsync_active), YD_IMX8MP_HDMI_VSYNC_HIGH) |                     \
	 FLAG_IF(DT_PROP(NODE, de_active), YD_IMX8MP_HDMI_DE_HIGH) |                           \
	 FLAG_IF(DT_PROP(NODE, lcdif_pixclk_rising), YD_IMX8MP_HDMI_PXCK_RISING) |             \
	 FLAG_IF(DT_PROP(NODE, force_cold), YD_IMX8MP_HDMI_FORCE_COLD) |                       \
	 FLAG_IF(DT_PROP(NODE, power_cycle), YD_IMX8MP_HDMI_POWER_CYCLE) |                     \
	 SEL_FLAGS(htx_pipe_clk_sel, YD_IMX8MP_HDMI_PIPE_SEL_SET, YD_IMX8MP_HDMI_PIPE_SEL_ONE) | \
	 SEL_FLAGS(htxphy_clk_sel, YD_IMX8MP_HDMI_PHY_SEL_SET, YD_IMX8MP_HDMI_PHY_SEL_ONE) |    \
	 SEL_FLAGS(lcdif_clk_sel, YD_IMX8MP_HDMI_LCDIF_SEL_SET, YD_IMX8MP_HDMI_LCDIF_SEL_ONE) | \
	 COND_CODE_1(DT_NODE_HAS_PROP(NODE, dw_phy_conf0), (YD_IMX8MP_HDMI_CONF0_SET), (0u)) | \
	 COND_CODE_1(DT_NODE_HAS_PROP(NODE, dw_phy_rstz), (YD_IMX8MP_HDMI_PHYRSTZ_SET), (0u)) | \
	 FLAG_IF(DT_ENUM_IDX(NODE, test_picture) == 1, YD_IMX8MP_HDMI_TEST_FORCED) |           \
	 FLAG_IF(DT_ENUM_IDX(NODE, test_picture) == 2, YD_IMX8MP_HDMI_TEST_BGND))

#define REG_PHYS(name) DT_REG_ADDR_BY_NAME(NODE, name)
#define REG_SIZE(name) DT_REG_SIZE_BY_NAME(NODE, name)

static const struct hdmi_cfg hdmi_cfg0 = {
	.phys = {REG_PHYS(hdmi), REG_PHYS(lcdif), REG_PHYS(phy), REG_PHYS(blk), REG_PHYS(pvi),
		 REG_PHYS(gpc), REG_PHYS(ccm)},
	.size = {REG_SIZE(hdmi), REG_SIZE(lcdif), REG_SIZE(phy), REG_SIZE(blk), REG_SIZE(pvi),
		 REG_SIZE(gpc), REG_SIZE(ccm)},
	.yd = {
		.pixel_clock_hz = DT_PROP(NODE, clock_frequency),
		.hactive = DT_PROP(NODE, hactive),
		.hfront = DT_PROP(NODE, hfront_porch),
		.hsync = DT_PROP(NODE, hsync_len),
		.hback = DT_PROP(NODE, hback_porch),
		.vactive = DT_PROP(NODE, vactive),
		.vfront = DT_PROP(NODE, vfront_porch),
		.vsync = DT_PROP(NODE, vsync_len),
		.vback = DT_PROP(NODE, vback_porch),
		.flags = HDMI_FLAGS,
		.max_ppm = DT_PROP(NODE, max_ppm),
		.desc3_extra = DT_PROP(NODE, lcdif_desc3_extra),
		.noc_hurry = DT_PROP(NODE, lcdif_noc_hurry),
		.panic_low = COND_CODE_1(DT_NODE_HAS_PROP(NODE, lcdif_panic_thresholds),
					 (DT_PROP_BY_IDX(NODE, lcdif_panic_thresholds, 0)), (0)),
		.panic_high = COND_CODE_1(DT_NODE_HAS_PROP(NODE, lcdif_panic_thresholds),
					  (DT_PROP_BY_IDX(NODE, lcdif_panic_thresholds, 1)), (0)),
		.stop_after = DT_PROP(NODE, stop_after),
		.test_rgb = DT_PROP(NODE, test_rgb),
		.phy_conf0 = DT_PROP_OR(NODE, dw_phy_conf0, 0),
		.phyrstz = DT_PROP_OR(NODE, dw_phy_rstz, 0),
		.phy_regs = COND_CODE_1(DT_NODE_HAS_PROP(NODE, phy_regs), (DT_PROP(NODE, phy_regs)), ({0})),
		.phy_regs_set = DT_NODE_HAS_PROP(NODE, phy_regs),
		.blk_clk0 = DT_PROP_OR(NODE, blk_clk_ctl0, 0),
		.blk_clk1 = DT_PROP_OR(NODE, blk_clk_ctl1, 0),
		.blk_resets = DT_PROP_OR(NODE, blk_reset_ctl0, 0),
	},
};

BUILD_ASSERT(DT_PROP_LEN_OR(NODE, phy_regs, 47) == 47, "phy-regs is PHY_REG1..47: 47 bytes");

static struct hdmi_data hdmi_data0;

DEVICE_DT_INST_DEFINE(0, hdmi_init, NULL, &hdmi_data0, &hdmi_cfg0, POST_KERNEL,
		      CONFIG_YAKOGL_DRV_DISPLAY_IMX8MP_HDMI_INIT_PRIORITY, HDMI_API);

/* ---- the imx8mp_display_* facade --------------------------------------- */

#define DEV DEVICE_DT_INST_GET(0)

/* Under the switch, an adopting image hands each call to the adopt driver. */
#if defined(CONFIG_YAKOGL_X2_DISPLAY_SWITCH)
#define TO_ADOPT(call)                                                                         \
	do {                                                                                   \
		if (hdmi_data0.adopt) {                                                        \
			return call;                                                           \
		}                                                                              \
	} while (0)
#else
#define TO_ADOPT(call) do { } while (0)
#endif

int imx8mp_display_on(uintptr_t fb_phys, uint32_t pitch)
{
	int rc = hdmi_on(DEV, fb_phys, pitch);

	if (ADOPTING(&hdmi_data0)) {
		return rc;   /* the adopt driver logged it */
	}

	LOG_INF("hdmi: on = %d (stage %u, %s), PLL P %u M %u S %u -> %u Hz (%d ppm), "
		"%u.%03u Hz",
		rc, hdmi_data0.yd.stage, hdmi_data0.yd.adopted ? "adopted" : "cold",
		hdmi_data0.yd.pll_pms & 0xffu, (hdmi_data0.yd.pll_pms >> 8) & 0xffu,
		hdmi_data0.yd.pll_pms >> 16, hdmi_data0.yd.tmds_hz, hdmi_data0.yd.err_ppm,
		hdmi_data0.yd.refresh_mhz / 1000u, hdmi_data0.yd.refresh_mhz % 1000u);
	return rc;
}

int imx8mp_display_set_fb(uintptr_t fb_phys)
{
	return hdmi_set_fb(DEV, fb_phys);
}

int imx8mp_display_flip(uintptr_t fb_phys)
{
	return hdmi_flip(DEV, fb_phys);
}

bool imx8mp_display_busy(uintptr_t *shown, uintptr_t *pending)
{
	return hdmi_busy(DEV, shown, pending);
}

uint64_t imx8mp_display_scanout(void)
{
	TO_ADOPT(imx8mp_adopt_scanout());
	return hdmi_data0.mapped ? yd_imx8mp_hdmi_scanout(&hdmi_data0.yd) : 0;
}

/* An HDMI sink has no backlight: the board layer's call after the first frame
 * has nothing to do. */
void imx8mp_display_backlight_on(void)
{
#if defined(CONFIG_YAKOGL_X2_DISPLAY_SWITCH)
	if (hdmi_data0.adopt) {
		imx8mp_adopt_backlight_on();
	}
#endif
}

void imx8mp_display_off(void)
{
	hdmi_off(DEV);
}

const struct imx8mp_display_info *imx8mp_display_info(void)
{
	TO_ADOPT(imx8mp_adopt_info());
	return &hdmi_data0.info;
}

bool imx8mp_display_is_running(void)
{
	TO_ADOPT(imx8mp_adopt_is_running());
	return hdmi_data0.mapped && yd_imx8mp_hdmi_is_running(&hdmi_data0.yd);
}

unsigned int imx8mp_display_health(void)
{
	TO_ADOPT(imx8mp_adopt_health());
	return hdmi_data0.mapped ? yd_imx8mp_hdmi_health(&hdmi_data0.yd) : 0u;
}

/* No SN65DSI84 is this driver's to ask. */
int imx8mp_display_bridge_irq_stat(void)
{
	TO_ADOPT(imx8mp_adopt_bridge_irq_stat());
	return -ENODEV;
}

void imx8mp_display_geometry(uint32_t *width, uint32_t *height)
{
#if defined(CONFIG_YAKOGL_X2_DISPLAY_SWITCH)
	if (hdmi_data0.adopt) {
		imx8mp_adopt_geometry(width, height);
		return;
	}
#endif
	*width = hdmi_cfg0.yd.hactive;
	*height = hdmi_cfg0.yd.vactive;
}

uint32_t imx8mp_display_layer_control(void)
{
	TO_ADOPT(imx8mp_adopt_layer_control());
	return hdmi_data0.mapped ? yd_imx8mp_hdmi_layer_control(&hdmi_data0.yd) : 0u;
}
