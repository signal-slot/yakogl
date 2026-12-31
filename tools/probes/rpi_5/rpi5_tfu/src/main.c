/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * rpi5_tfu: does the Raspberry Pi 5's V3D 7.1.10 run a TFU job, though its
 * HUB_IDENT1 bit 17 ("TFU: no" in Linux's debugfs v3d_ident,
 * tools/v3d/pi5/v3d_ident.txt) is clear? Roadmap P10, first one job:
 *
 *   M1  as rpi5_clear: the V3D clock through the mailbox, the power-on, the
 *       identity, with the raw HUB_IDENT1 and HUB_IDENT3 words and bit 17;
 *       the 7.1 TFU block's CS and SU (0x700, 0x704) read before anything
 *       is written there;
 *   M2  as rpi5_clear: one page table over the probe's static buffers, the
 *       MMU on;
 *   T1  a 64x64 RGBA8 raster source with a known pattern, and the texture's
 *       level 0 tiled by the CPU into the layout Mesa gives a sampled 64x64
 *       RGBA8 texture with 7 levels (v3d_tex_layout: Mesa's v3d_setup_slices,
 *       level 0 UIF), every other byte of the image a sentinel;
 *   T2  one TFU job packed by the driver's 7.1 fill (v3d_tfu71_pack, Mesa's
 *       v3dX(tfu) for 7.1): raster source in, the texture's level 0 as the
 *       destination, NUMMM 6 (levels 1 to 6, down to 1x1) and DIMTW, as
 *       tools/v3d/pi5/gl_mipgen.stdout's job (IOC 0x00086061 there); written
 *       in the order of driver/docs/rpi5-v3d71-facts.md section 7 (IIA, IIS,
 *       ICA, IUA, IOA, IOC, IOS, COEF0..3, ICFG last with its IOC bit: the
 *       ICFG write starts the job); completion polled on the hub's TFUC
 *       status and on TFU_CS (the conversion counter moved, not busy), 1 s at
 *       most;
 *   T3  every level read back and untiled with the same layout: level 0
 *       equal to the pattern (DIMTW: the TFU must not write it, or must
 *       write the same texels), levels 1 to 6 within 2 per channel of a 2x2
 *       box filter of the level above as the CPU computes it ((a+b+c+d+2)/4,
 *       each level from the CPU's previous level: 2 covers the TFU rounding
 *       otherwise at each level), and the bytes of the buffer outside the
 *       levels still the sentinel.
 *
 * Then the cases A1 to A7 and B1 (tile_core.c): the TFU writes a tiled level
 * 0 from a raster image. The mip chain above is case T.
 *
 * One line per step with its raw values, one verdict line per case, then
 * exactly one last line, which tools/board.sh pi5 ends the run on:
 *
 *   v3d_tfu: T PASS|FAIL (...)
 *   v3d_tfu: A1 ... to A7 ..., v3d_tfu: B1 ...
 *   v3d_tfu: PASS|FAIL (<summary>)
 *
 * A case that fails does not stop the next one: after a timeout or an MMU
 * fault the GPU is reset (v3d_reset). Only a step before the cases (M1, M2)
 * that fails leaves them out, and each then says so on its line. Nothing
 * runs afterwards: the board layer's PM watchdog (armed in the first
 * PRE_KERNEL_1 hook, before main) resets the SoC and tryboot brings Linux
 * back.
 *
 * The caches as rpi5_clear: every buffer the GPU reads or writes is a
 * static cleaned and invalidated before the job, and what the job wrote is
 * invalidated again before the CPU reads it back.
 */
#include <zephyr/kernel.h>
#include <zephyr/cache.h>
#include <zephyr/kernel/internal/mm.h>
#include <zephyr/sys/device_mmio.h>
#include <zephyr/sys/printk.h>

#include <errno.h>
#include <string.h>

#include "v3d.h"
#include "v3d_regs.h"
#include "v3d_tex.h"
#include "v3d_tfu71.h"
#include "rpi_mbox.h"
#include "tile_core.h"

#define PAGE 4096u

/* The GPU's view, as rpi5_clear: one page table from VA 0, VA 0 unmapped. */
#define PT_ENTRIES 4096u
#define VA_FIRST   0x00100000u

/* The texture: 64x64 RGBA8, 7 levels (64 down to 1). */
#define TEX_W      64u
#define TEX_H      64u
#define TEX_CPP    4u
#define TEX_LEVELS 7u
#define SRC_STRIDE (TEX_W * TEX_CPP)
/* Mesa's layout of it is about 22 KiB (level 0 16 KiB at the top); the
 * buffer has room past it for the guard bytes. */
#define IMG_BYTES  (32u * 1024u)

#define SENTINEL_BYTE 0xa5u
#define SENTINEL      0xa5a5a5a5u
#define MIP_TOL       2u
/* Every job's bound. All of them running into it, with the resets, must end
 * well before the watchdog (CONFIG_YAKOGL_RPI5_WDOG_HOLD_S). */
#define WAIT_US       200000u

/* Mesa's own job for the same texture (gl_mipgen.stdout, in place from a
 * UIF level 0): only for the comparison line. */
#define MESA_IOC 0x00086061u

static uint32_t pt[PT_ENTRIES] __aligned(PAGE);
static uint8_t scratch[PAGE] __aligned(PAGE);
static uint32_t src[TEX_W * TEX_H] __aligned(PAGE);
static uint8_t img[IMG_BYTES] __aligned(PAGE);
/* CPU only: one level read back, and the expected level and the one above */
static uint32_t got[TEX_W * TEX_H];
static uint32_t want[TEX_W * TEX_H];
static uint32_t prev[TEX_W * TEX_H];

/* The cases A and B1 (tile_core.h) */
static uint32_t tile_src[TILE_SRC_BYTES / 4u] __aligned(PAGE);
static uint32_t tile_dst[TILE_DST_BYTES / 4u] __aligned(PAGE);
static uint32_t tile_want[TILE_DST_BYTES / 4u] __aligned(PAGE);
static uint32_t tile_mask[TILE_DST_BYTES / 4u] __aligned(PAGE);

static uint32_t va_next = VA_FIRST;

static struct v3d_regs r = { .soc = V3D_SOC_BCM2712 };
static uint64_t pt_pa, scratch_pa;

#define CACHE_OPT                                                                                  \
	"CONFIG_CACHE_MANAGEMENT=" STRINGIFY(IS_ENABLED(CONFIG_CACHE_MANAGEMENT)) " CONFIG_DCACHE="  \
	STRINGIFY(IS_ENABLED(CONFIG_DCACHE)) " sys_cache_data_flush_and_invd_range"

static uint32_t gpu_map(void *cpu, uint32_t bytes)
{
	uint32_t va = va_next;
	uint64_t pa = k_mem_phys_addr(cpu);
	int rc = v3d_pte_map(pt, PT_ENTRIES, va, pa, bytes, true);

	if (rc) {
		printk("gpu_map: refused %u bytes at PA 0x%llx (VA 0x%08x): %d\n", bytes,
		       (unsigned long long)pa, va, rc);
		return 0;
	}
	va_next = va + ROUND_UP(bytes, PAGE);
	return va;
}

static int clean(void *p, size_t bytes, const char *name)
{
	int rc = sys_cache_data_flush_and_invd_range(p, bytes);

	if (rc)
		printk("cache clean of %s (%u bytes): %d\n", name, (unsigned int)bytes, rc);
	return rc;
}

static int clock_set(void *ctx, bool on)
{
	ARG_UNUSED(ctx);
	return rpi_clock_state(RPI_FW_CLK_V3D, on);
}

static const struct v3d_clock_ops clk = { .set = clock_set, .ctx = NULL };

static uint32_t hub_rd(uint32_t off)
{
	return sys_read32(r.hub + off);
}

static void hub_wr(uint32_t off, uint32_t v)
{
	sys_write32(v, r.hub + off);
}

/* ---- one job ------------------------------------------------------------- */

static uint32_t now_ns(void)
{
	return (uint32_t)k_cyc_to_ns_floor64(k_cycle_get_64());
}

/* A reset failed: the GPU may be without power, where a register access
 * need not return. No job is started any more. */
static bool gpu_dead;

/* The registers in the order of driver/docs/rpi5-v3d71-facts.md section 7
 * (Linux's v3d_tfu_job_run), ICFG last: its write starts the job. The end is
 * polled without a pause and timed with the CPU's counter (54 MHz): TFUC, or
 * CVTCT moved with BUSY clear. */
static void run_job(const struct v3d_tfu71_job *j, struct tile_done *d)
{
	const uint32_t hub_mmu = V3D_HUB_CTL_INT_STS_INT_MMU_WRV_SET | V3D_HUB_CTL_INT_STS_INT_MMU_PTI_SET |
				 V3D_HUB_CTL_INT_STS_INT_MMU_CAP_SET;
	const uint32_t tfu_ints = V3D_HUB_CTL_INT_STS_INT_TFUC_SET | V3D_HUB_CTL_INT_STS_INT_TFUF_SET;

	*d = (struct tile_done){ .end = TILE_END_DEAD };
	if (gpu_dead)
		return;
	/* a stale completion must not end this wait */
	hub_wr(V3D_HUB_CTL_INT_CLR, tfu_ints);
	d->cs_before = hub_rd(V3D71_TFU_CS);
	hub_wr(V3D71_TFU_IIA, j->iia);
	hub_wr(V3D71_TFU_IIS, j->iis);
	hub_wr(V3D71_TFU_ICA, j->ica);
	hub_wr(V3D71_TFU_IUA, j->iua);
	hub_wr(V3D71_TFU_IOA, j->ioa);
	hub_wr(V3D71_TFU_IOC, j->ioc);
	hub_wr(V3D71_TFU_IOS, j->ios);
	hub_wr(V3D71_TFU_COEF0, j->coef[0]);
	hub_wr(V3D71_TFU_COEF1, j->coef[1]);
	hub_wr(V3D71_TFU_COEF2, j->coef[2]);
	hub_wr(V3D71_TFU_COEF3, j->coef[3]);
	const uint32_t start = now_ns();
	hub_wr(V3D71_TFU_ICFG, j->icfg | V3D_TFU_ICFG_IOC_SET);
	for (;;) {
		d->int_sts = hub_rd(V3D_HUB_CTL_INT_STS);
		d->cs = hub_rd(V3D71_TFU_CS);
		d->ns = now_ns() - start;
		if (d->int_sts & hub_mmu) {
			d->end = TILE_END_FAULT;
			break;
		}
		if ((d->int_sts & V3D_HUB_CTL_INT_STS_INT_TFUC_SET) ||
		    (V3D_TFU_CS_CVTCT_GET(d->cs) != V3D_TFU_CS_CVTCT_GET(d->cs_before) &&
		     !(d->cs & V3D_TFU_CS_BUSY_SET))) {
			d->end = TILE_END_DONE;
			break;
		}
		if (d->ns >= WAIT_US * 1000u) {
			d->end = TILE_END_TIMEOUT;
			break;
		}
	}
	d->su = hub_rd(V3D71_TFU_SU);
	if (d->end == TILE_END_DONE) {
		hub_wr(V3D_HUB_CTL_INT_CLR, tfu_ints);
		(void)v3d_caches_clean(&r); /* reports its own timeout */
		return;
	}
	d->vio_addr = hub_rd(V3D_MMU0_VIO_ADDR);
	d->vio_id = hub_rd(V3D_MMU0_VIO_ID);
	/* the job may still be running or the MMU stopped: a power cycle, the
	 * MMU on the same page table */
	d->reset = v3d_reset(&r, &clk, pt_pa, scratch_pa);
	gpu_dead = d->reset != 0;
}

/* ---- T: the mip chain ---------------------------------------------------- */

/* The source pattern: every channel moves with x or y, so a transposed,
 * shifted or channel-swapped level shows. R in the low byte (RGBA8). */
static uint32_t pattern(uint32_t x, uint32_t y)
{
	uint32_t rr = x * 4u + 2u, gg = y * 4u + 1u, bb = ((x ^ y) * 4u) & 0xffu;
	uint32_t aa = 0xffu - (x + y) * 2u;

	return rr | gg << 8 | bb << 16 | aa << 24;
}

static uint32_t chan(uint32_t v, unsigned int c)
{
	return (v >> (8u * c)) & 0xffu;
}

/* The 2x2 box filter of the CPU's previous level (pw x ph) at (x, y) of the
 * next one, rounded to nearest; a side of 1 repeats its texel. */
static uint32_t box(const uint32_t *p, uint32_t pw, uint32_t ph, uint32_t x, uint32_t y)
{
	uint32_t x0 = pw > 1u ? 2u * x : 0u, x1 = pw > 1u ? 2u * x + 1u : 0u;
	uint32_t y0 = ph > 1u ? 2u * y : 0u, y1 = ph > 1u ? 2u * y + 1u : 0u;
	uint32_t out = 0;

	for (unsigned int c = 0; c < 4u; c++) {
		uint32_t s = chan(p[y0 * pw + x0], c) + chan(p[y0 * pw + x1], c) +
			     chan(p[y1 * pw + x0], c) + chan(p[y1 * pw + x1], c);
		out |= ((s + 2u) / 4u) << (8u * c);
	}
	return out;
}

static uint32_t max_chan_diff(uint32_t a, uint32_t b)
{
	uint32_t m = 0;

	for (unsigned int c = 0; c < 4u; c++) {
		uint32_t ca = chan(a, c), cb = chan(b, c);
		uint32_t d = ca > cb ? ca - cb : cb - ca;
		m = d > m ? d : m;
	}
	return m;
}

static const char *tiling_name(enum v3d_tex_tiling t)
{
	switch (t) {
	case V3D_TEX_TILING_LINEARTILE:
		return "LT";
	case V3D_TEX_TILING_UBLINEAR_1_COLUMN:
		return "UBLINEAR_1";
	case V3D_TEX_TILING_UBLINEAR_2_COLUMN:
		return "UBLINEAR_2";
	case V3D_TEX_TILING_UIF_NO_XOR:
		return "UIF_NO_XOR";
	case V3D_TEX_TILING_UIF_XOR:
		return "UIF_XOR";
	}
	return "?";
}

/* v3d_tex_tiling and v3d_tfu71_tiling are both Mesa's enum v3d_tiling_mode. */
static enum v3d_tfu71_tiling tfu_tiling(enum v3d_tex_tiling t)
{
	switch (t) {
	case V3D_TEX_TILING_LINEARTILE:
		return V3D_TFU71_TILING_LINEARTILE;
	case V3D_TEX_TILING_UBLINEAR_1_COLUMN:
		return V3D_TFU71_TILING_UBLINEAR_1_COLUMN;
	case V3D_TEX_TILING_UBLINEAR_2_COLUMN:
		return V3D_TFU71_TILING_UBLINEAR_2_COLUMN;
	case V3D_TEX_TILING_UIF_NO_XOR:
		return V3D_TFU71_TILING_UIF_NO_XOR;
	case V3D_TEX_TILING_UIF_XOR:
		return V3D_TFU71_TILING_UIF_XOR;
	}
	return V3D_TFU71_TILING_RASTER; /* not a texture layout: the pack refuses it */
}

/* The text of T's verdict, and of the last line. */
static char why[320];

static bool failed(const char *what)
{
	snprintk(why, sizeof(why), "%s", what);
	return false;
}

/* True when the chain is right; `why` says what was found. */
static bool chain_case(uint32_t va_src, uint32_t va_img)
{
	struct v3d_tex_layout l;
	int rc;

	/* T1 */
	if (!v3d_tex_layout(TEX_W, TEX_H, TEX_LEVELS, TEX_CPP, &l) || l.size > IMG_BYTES) {
		printk("T1 layout: %ux%u, %u levels: size %u of %u bytes\n", TEX_W, TEX_H, TEX_LEVELS, l.size,
		       IMG_BYTES);
		return failed("T1 layout");
	}
	uint32_t lo = l.slices[0].offset;
	for (uint32_t i = 0; i < l.levels; i++) {
		const struct v3d_tex_slice *s = &l.slices[i];
		printk("T1 level %u: %ux%u, offset 0x%05x, %s, stride %u, padded height %u, size %u\n", i,
		       MAX(TEX_W >> i, 1u), MAX(TEX_H >> i, 1u), s->offset, tiling_name(s->tiling), s->stride,
		       s->padded_height, s->size);
		lo = MIN(lo, s->offset);
	}
	const uint32_t hi = l.slices[0].offset + l.slices[0].size; /* level 0 is the top */
	for (uint32_t y = 0; y < TEX_H; y++)
		for (uint32_t x = 0; x < TEX_W; x++)
			src[y * TEX_W + x] = pattern(x, y);
	memset(img, SENTINEL_BYTE, sizeof(img));
	v3d_tex_store_level(img, &l, 0, (const uint8_t *)src, SRC_STRIDE);
	if (clean(src, sizeof(src), "source") || clean(img, sizeof(img), "texture"))
		return failed("T1 cache clean");

	/* T2 */
	const struct v3d_tfu71_args a = {
		.ttype = V3D_TFU71_TTYPE_RGBA8,
		.cpp = TEX_CPP,
		.width = TEX_W,
		.height = TEX_H,
		.num_mm = TEX_LEVELS - 1u,
		.src = { .addr = va_src, .tiling = V3D_TFU71_TILING_RASTER,
			 .stride_or_padded_height = SRC_STRIDE },
		.dst = { .addr = va_img + l.slices[0].offset, .tiling = tfu_tiling(l.slices[0].tiling),
			 .stride_or_padded_height = l.slices[0].padded_height },
	};
	struct v3d_tfu71_job j;
	if (!v3d_tfu71_pack(&a, &j))
		return failed("T2 v3d_tfu71_pack refused the job");
	printk("T2 job: ICFG 0x%08x IIA 0x%08x IIS 0x%08x ICA 0x%08x IUA 0x%08x IOC 0x%08x IOA 0x%08x "
	       "IOS 0x%08x COEF 0x%08x 0x%08x 0x%08x 0x%08x\n",
	       j.icfg, j.iia, j.iis, j.ica, j.iua, j.ioc, j.ioa, j.ios, j.coef[0], j.coef[1], j.coef[2],
	       j.coef[3]);
	printk("T2 job: IOC %s Mesa's gl_mipgen 0x%08x (its source is UIF in place, ours raster: ICFG and "
	       "IIS differ)\n",
	       j.ioc == MESA_IOC ? "equals" : "differs from", MESA_IOC);

	struct tile_done d;
	run_job(&j, &d);
	const uint32_t us = d.ns / 1000u;
	const char *by = d.int_sts & V3D_HUB_CTL_INT_STS_INT_TFUC_SET ? "TFUC" : "CS (CVTCT moved, not busy; no TFUC)";
	printk("T2 wait: %s after %u.%03u us: hub INT_STS 0x%08x CS 0x%08x -> 0x%08x SU 0x%08x\n",
	       d.end == TILE_END_DONE ? by : d.end == TILE_END_FAULT ? "a hub MMU fault" : "nothing", us,
	       d.ns % 1000u, d.int_sts, d.cs_before, d.cs, d.su);
	if (d.end != TILE_END_DONE) {
		snprintk(why, sizeof(why),
			 "%s after %u us: hub INT_STS 0x%08x CS 0x%08x SU 0x%08x VIO_ADDR 0x%08x VIO_ID 0x%08x; "
			 "GPU reset: %d",
			 d.end == TILE_END_FAULT ? "MMU fault" : "timeout", us, d.int_sts, d.cs, d.su, d.vio_addr,
			 d.vio_id, d.reset);
		return false;
	}

	/* T3: what the TFU wrote, not a line the CPU still holds */
	rc = sys_cache_data_invd_range(img, sizeof(img));
	if (rc) {
		printk("cache invalidate of the texture: %d\n", rc);
		return failed("T3 cache invalidate");
	}
	uint32_t l0_bad = 0, l0_first = 0;
	if (!v3d_tex_load_box(img, &l, 0, 0, 0, TEX_W, TEX_H, (uint8_t *)got, SRC_STRIDE))
		return failed("T3 level 0 untile refused");
	for (uint32_t i = 0; i < TEX_W * TEX_H; i++) {
		if (got[i] != src[i] && l0_bad++ == 0)
			l0_first = i;
	}
	printk("T3 level 0: %u of %u px differ%s", l0_bad, TEX_W * TEX_H, l0_bad ? "" : "\n");
	if (l0_bad)
		printk(" (first at %u,%u: 0x%08x, want 0x%08x)\n", l0_first % TEX_W, l0_first / TEX_W,
		       got[l0_first], src[l0_first]);

	uint32_t mip_bad = 0, mip_px = 0, mip_untouched = 0, mip_max = 0, bad_level = 0;
	memcpy(prev, src, sizeof(src));
	for (uint32_t lv = 1; lv < TEX_LEVELS; lv++) {
		const uint32_t pw = MAX(TEX_W >> (lv - 1u), 1u), ph = MAX(TEX_H >> (lv - 1u), 1u);
		const uint32_t w = MAX(TEX_W >> lv, 1u), h = MAX(TEX_H >> lv, 1u);
		uint32_t bad = 0, untouched = 0, maxd = 0, first = 0;

		if (!v3d_tex_load_box(img, &l, lv, 0, 0, w, h, (uint8_t *)got, w * TEX_CPP)) {
			snprintk(why, sizeof(why), "T3 level %u untile refused", lv);
			return false;
		}
		for (uint32_t y = 0; y < h; y++) {
			for (uint32_t x = 0; x < w; x++) {
				const uint32_t e = box(prev, pw, ph, x, y), g = got[y * w + x];
				const uint32_t d = max_chan_diff(e, g);

				want[y * w + x] = e;
				untouched += g == SENTINEL;
				maxd = MAX(maxd, d);
				if (d > MIP_TOL && bad++ == 0)
					first = y * w + x;
			}
		}
		printk("T3 level %u: %ux%u, %u px off by more than %u (max %u), %u still the sentinel%s", lv, w, h,
		       bad, MIP_TOL, maxd, untouched, bad ? "" : "\n");
		if (bad)
			printk(" (first at %u,%u: 0x%08x, want 0x%08x)\n", first % w, first / w, got[first],
			       want[first]);
		if (bad && !mip_bad)
			bad_level = lv;
		mip_bad += bad;
		mip_px += w * h;
		mip_untouched += untouched;
		mip_max = MAX(mip_max, maxd);
		memcpy(prev, want, w * h * sizeof(uint32_t));
	}

	uint32_t guard_bad = 0;
	for (uint32_t i = 0; i < IMG_BYTES; i++) {
		if ((i < lo || i >= hi) && img[i] != SENTINEL_BYTE)
			guard_bad++;
	}
	printk("T3 outside the levels (bytes 0x0..0x%05x and 0x%05x..0x%05x): %u of %u changed\n", lo, hi,
	       IMG_BYTES, guard_bad, lo + (IMG_BYTES - hi));

	if (l0_bad)
		snprintk(why, sizeof(why),
			 "level 0 wrong: %u of %u px differ; mips %u of %u px off by more than %u; done by %s "
			 "in %u us",
			 l0_bad, TEX_W * TEX_H, mip_bad, mip_px, MIP_TOL, by, us);
	else if (mip_bad)
		snprintk(why, sizeof(why),
			 "mips wrong: %u of %u px of levels 1-%u off by more than %u (first level %u, max %u, "
			 "%u still the sentinel); level 0 exact; done by %s in %u us",
			 mip_bad, mip_px, TEX_LEVELS - 1u, MIP_TOL, bad_level, mip_max, mip_untouched, by, us);
	else if (guard_bad)
		snprintk(why, sizeof(why),
			 "writes outside the levels: %u bytes changed; levels 0-%u right; done by %s in %u us",
			 guard_bad, TEX_LEVELS - 1u, by, us);
	else
		snprintk(why, sizeof(why),
			 "levels 0-%u checked, 0 px wrong: level 0 exact, levels 1-%u (%u px) within %u of the "
			 "2x2 box (max %u); done by %s in %u us; IOC 0x%08x",
			 TEX_LEVELS - 1u, TEX_LEVELS - 1u, mip_px, MIP_TOL, mip_max, by, us, j.ioc);
	return !l0_bad && !mip_bad && !guard_bad;
}

/* ---- the steps before the cases ------------------------------------------ */

static uint32_t ident1;
static uint32_t va_src, va_img;
static struct tile_mem tile;

/* A second, Normal non-cacheable mapping, as the OSAL makes for the driver's
 * images (src/osal/zephyr_v3d71.c). The cached one is cleaned and dropped
 * around every use of this one. */
static uint32_t *nc_map(void *p, size_t bytes)
{
	uint8_t *nc = NULL;

	k_mem_map_phys_bare(&nc, k_mem_phys_addr(p), bytes, K_MEM_PERM_RW | K_MEM_ARM_NORMAL_NC);
	return (uint32_t *)nc;
}

/* M1 and M2. False with the reason in `why`. */
static bool setup(void)
{
	struct v3d_identity id;
	uint32_t hz = 0;
	int rc;

	printk("v3d_tfu: build %s\n", RPI5_TFU_BUILD);
	printk("v3d_tfu: cache: %s, data line %u bytes\n", CACHE_OPT,
	       (unsigned int)sys_cache_data_line_size_get());
	printk("v3d_tfu: %s, V3D 7.1, T: %ux%u RGBA8 raster to Mesa's tiled layout, %u levels; then A1 to A7 and B1; "
	       "watchdog armed at boot\n",
	       CONFIG_BOARD, TEX_W, TEX_H, TEX_LEVELS);

	/* M1 */
	rc = rpi_mbox_init();
	printk("M1 mailbox: %d\n", rc);
	if (rc)
		return failed("M1 mailbox");
	device_map(&r.hub, BCM2712_V3D_HUB_BASE, 0x4000, K_MEM_CACHE_NONE);
	device_map(&r.core, BCM2712_V3D_CORE0_BASE, 0x6000, K_MEM_CACHE_NONE);
	device_map(&r.pm, BCM2712_PM_BASE, 0x1000, K_MEM_CACHE_NONE);
	device_map(&r.sms, BCM2712_V3D_SMS_BASE, 0x700, K_MEM_CACHE_NONE);

	rc = v3d_power_on(&r, &clk);
	printk("M1 power_on: %d, PM_GRAFX 0x%08x\n", rc, sys_read32(r.pm + BCM2712_PM_GRAFX));
	if (rc)
		return failed("M1 power-on");
	rc = rpi_clock_rate(RPI_FW_CLK_V3D, &hz);
	printk("M1 V3D clock: rate %d (%u Hz)\n", rc, hz);

	rc = v3d_identify(&r, &id);
	printk("M1 identity: HUB_IDENT0..3 0x%08x 0x%08x 0x%08x 0x%08x\n", id.hub_ident[0], id.hub_ident[1],
	       id.hub_ident[2], id.hub_ident[3]);
	printk("M1 identity: CTL_IDENT0..2 0x%08x 0x%08x 0x%08x MMU_DEBUG_INFO 0x%08x\n", id.ctl_ident[0],
	       id.ctl_ident[1], id.ctl_ident[2], id.mmu_debug_info);
	ident1 = id.hub_ident[1];
	const unsigned int tfu_bit = (ident1 & V3D_HUB_CTL_IDENT1_WITH_TFU_SET) ? 1u : 0u;
	printk("M1 identity: HUB_IDENT1 0x%08x (bit 17, WITH_TFU: %u) HUB_IDENT3 0x%08x; V3D %u.%u: %d\n",
	       ident1, tfu_bit, id.hub_ident[3], id.ver / 10, id.ver % 10, rc);
	if (rc)
		return failed("M1 identity");
	const uint32_t cs0 = hub_rd(V3D71_TFU_CS), su0 = hub_rd(V3D71_TFU_SU);
	printk("M1 TFU 7.1 block before the job: CS 0x%08x (CVTCT %u, NFREE %u, BUSY %u) SU 0x%08x\n", cs0,
	       V3D_TFU_CS_CVTCT_GET(cs0), V3D_TFU_CS_NFREE_GET(cs0), cs0 & V3D_TFU_CS_BUSY_SET, su0);
	if (cs0 == 0xffffffffu) {
		snprintk(why, sizeof(why),
			 "TFU registers read all-ones: CS 0x%08x SU 0x%08x before the job", cs0, su0);
		return false;
	}
	if (cs0 & V3D_TFU_CS_BUSY_SET) {
		snprintk(why, sizeof(why), "TFU busy before the job: CS 0x%08x SU 0x%08x", cs0, su0);
		return false;
	}

	/* M2 */
	memset(pt, 0, sizeof(pt));
	memset(scratch, 0, sizeof(scratch));
	va_src = gpu_map(src, sizeof(src));
	va_img = gpu_map(img, sizeof(img));
	tile = (struct tile_mem){
		.src = tile_src, .dst = tile_dst, .want = tile_want, .mask = tile_mask,
		.nc_src = nc_map(tile_src, sizeof(tile_src)),
		.nc_dst = nc_map(tile_dst, sizeof(tile_dst)),
		.nc_want = nc_map(tile_want, sizeof(tile_want)),
		.va_src = gpu_map(tile_src, sizeof(tile_src)),
		.va_dst = gpu_map(tile_dst, sizeof(tile_dst)),
	};
	if (!va_src || !va_img || !tile.va_src || !tile.va_dst)
		return failed("M2 page table");
	pt_pa = k_mem_phys_addr(pt);
	scratch_pa = k_mem_phys_addr(scratch);
	printk("M2 page table: PA 0x%llx, T source VA 0x%08x, texture VA 0x%08x; A and B1 0x%08x, 0x%08x\n",
	       (unsigned long long)pt_pa, va_src, va_img, tile.va_src, tile.va_dst);
	if (clean(pt, sizeof(pt), "page table") || clean(scratch, sizeof(scratch), "scratch page"))
		return failed("M2 cache clean");
	v3d_irq_quiesce(&r);
	v3d_caches_init(&r);
	rc = v3d_mmu_init(&r, pt_pa, scratch_pa);
	printk("M2 mmu_init: %d\n", rc);
	if (rc)
		return failed("M2 MMU");
	return true;
}

static int tile_clean(void *p, size_t bytes)
{
	return clean(p, bytes, "a tile buffer");
}

static int tile_inval(void *p, size_t bytes)
{
	int rc = sys_cache_data_invd_range(p, bytes);

	if (rc)
		printk("cache invalidate of a tile buffer: %d\n", rc);
	return rc;
}

int main(void)
{
	static const struct tile_ops ops = {
		.clean = tile_clean, .inval = tile_inval, .now_ns = now_ns, .run = run_job,
	};
	static struct tile_report rep;
	static char said[200];

	if (setup()) {
		const bool chain = chain_case(va_src, va_img);

		printk("v3d_tfu: T %s (%s)\n", chain ? "PASS" : "FAIL", why);
		tile_run_all(&ops, &tile, &rep);
		const bool all = tile_summary(&rep, said, sizeof(said));
		printk("v3d_tfu: %s (T %s; %s; HUB_IDENT1 0x%08x bit 17 %u)\n", chain && all ? "PASS" : "FAIL",
		       chain ? "PASS" : "FAIL", said, ident1, ident1 & V3D_HUB_CTL_IDENT1_WITH_TFU_SET ? 1u : 0u);
	} else {
		printk("v3d_tfu: T FAIL (not run: %s)\n", why);
		tile_not_run(why);
		printk("v3d_tfu: FAIL (%s)\n", why);
	}
	/* nothing more: the watchdog resets the SoC, tryboot brings Linux back */
	for (;;)
		k_sleep(K_SECONDS(10));
	return 0;
}
