/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * rpi5_tfu's level 0 cases (tile_core.h, README.md).
 *
 * The job is Mesa's v3dX(tfu) for a copy (src/gallium/drivers/v3d/v3dx_tfu.c,
 * 7.1 branch): NUMMM is last_level - base_level, DIMTW is set only when that
 * is not 0, IIS is the raster stride in texels, and a 4-byte texel is copied
 * as R32F whatever its format. v3d_tfu71_pack gives those words. B1's form
 * (levels after the base, DIMTW clear) is never made by Mesa and the packer
 * has no input for it, so DIMTW is cleared here in the packed IOC.
 */
#include "v3d_mesa_posix.h" /* first: see the file */
#include "tile_core.h"
#include "v3d_tex.h"

#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wunused-parameter"
#pragma GCC diagnostic ignored "-Wsign-compare"
#include "util/box.h"
#include "common/v3d_tiling.h"
#pragma GCC diagnostic pop

#ifdef __ZEPHYR__
#undef likely /* Mesa's util/macros.h; Zephyr's toolchain header has its own */
#undef unlikely
#include <zephyr/sys/printk.h>
#define P  printk
#define SP snprintk
#else
#include <stdio.h>
#define P  printf
#define SP snprintf
#endif
#include <string.h>

#define TTYPE_R32F 29u /* v3d_packet.xml:365, as v3d_tfu71_supports */

#define FILL_A 0xa5a5a5a5u
#define FILL_B 0x5a5a5a5au /* the one-job run: a level no job wrote differs from the reference */

#define IMG    (TILE_GUARD / 4u) /* the image's first word in dst, want and mask */
#define WORDS  (TILE_DST_BYTES / 4u)

struct shape {
	uint32_t w, h, pitch; /* texels */
	uint32_t src_off;     /* words from the source's page */
};

static const struct shape a_shape[TILE_A_CASES] = {
	{ 64, 64, 64, 0 },     /* A1 */
	{ 256, 256, 256, 0 },  /* A2 */
	{ 800, 600, 800, 0 },  /* A3 */
	{ 95, 211, 95, 0 },    /* A4 */
	{ 33, 32, 34, 0 },     /* A5 */
	{ 16, 4, 16, 0 },      /* A6: one utile high, LINEARTILE */
	{ 64, 64, 64, 1 },     /* A7 */
};
static const struct shape b_shape[TILE_RUNS] = {
	{ 64, 64, 64, 0 },
	{ 800, 600, 800, 0 },
};

static const char *const type_name[TILE_RUNS] = { "R32F", "RGBA8" };

/* What one run found; `fail` is NULL when it passed. */
struct outcome {
	const char *fail;
	uint32_t ns;
};

struct diff {
	uint32_t texels, bad, first; /* first: a word index, valid when bad */
	uint32_t bad_nan, bad_denormal;
	uint32_t padding; /* words of the slices that hold no texel and changed */
	uint32_t outside; /* words outside the slices that changed */
};

/* R and G are x and y, the low half of B their upper bits; A and the high
 * half of B walk through R32F's classes: signalling and quiet NaNs of both
 * signs (A 0xff or 0x7f, B from 0x80), infinity's neighbours, denormals of
 * both signs (A 0x00 or 0x80, B below 0x80), and ordinary numbers. The
 * smallest case, 16x4, has each class too. */
uint32_t tile_pattern(uint32_t x, uint32_t y)
{
	static const uint8_t alpha[8] = { 0xff, 0x7f, 0x00, 0xff, 0x80, 0x3f, 0xc5, 0x12 };
	const uint32_t a = alpha[(x + 3u * y) & 7u];
	const uint32_t bh = (5u * (x >> 1) + 3u * (y >> 1)) & 0xfu;

	return (x & 0xffu) | (y & 0xffu) << 8 | ((x >> 8) & 3u) << 16 | ((y >> 8) & 3u) << 18 | bh << 20 |
	       a << 24;
}

static uint32_t pattern_x(uint32_t v)
{
	return (v & 0xffu) | ((v >> 16) & 3u) << 8;
}

static uint32_t pattern_y(uint32_t v)
{
	return ((v >> 8) & 0xffu) | ((v >> 18) & 3u) << 8;
}

static const char *tiling_name(enum v3d_tex_tiling t)
{
	switch (t) {
	case V3D_TEX_TILING_LINEARTILE:
		return "LINEARTILE";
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

static void fill(uint32_t *p, uint32_t words, uint32_t v)
{
	for (uint32_t i = 0; i < words; i++)
		p[i] = v;
}

/* Mesa's own tiler on level 0 */
static void mesa_tile(uint32_t *img, const struct v3d_tex_layout *l, const uint32_t *src, uint32_t pitch)
{
	const struct v3d_tex_slice *s = &l->slices[0];
	struct pipe_box box;

	memset(&box, 0, sizeof(box));
	box.width = (int32_t)l->width;
	box.height = (int32_t)l->height;
	box.depth = 1;
	v3d_store_tiled_image((uint8_t *)img + s->offset, s->stride, (void *)(uintptr_t)src, pitch * TILE_CPP,
			      (enum v3d_tiling_mode)s->tiling, (int)TILE_CPP, s->padded_height, &box);
}

/* The layout, the mask (a word is not 0 where a texel lies) and the source. */
static bool prepare(const struct tile_mem *m, const struct shape *s, uint32_t levels,
		    struct v3d_tex_layout *l)
{
	const uint32_t src_words = s->src_off + s->pitch * s->h;

	if (!v3d_tex_layout(s->w, s->h, levels, TILE_CPP, l) || l->size > TILE_DST_BYTES - 2u * TILE_GUARD ||
	    src_words > TILE_SRC_BYTES / 4u)
		return false;
	fill(m->src, src_words, 0xffffffffu);
	fill(m->mask, WORDS, 0);
	for (uint32_t lv = 0; lv < levels; lv++)
		v3d_tex_store_level((uint8_t *)(m->mask + IMG), l, lv, (const uint8_t *)m->src,
				    s->pitch * TILE_CPP);
	/* the source; what is not a texel of the image is all-ones, which no
	 * pattern texel is */
	for (uint32_t y = 0; y < s->h; y++)
		for (uint32_t x = 0; x < s->w; x++)
			m->src[s->src_off + y * s->pitch + x] = tile_pattern(x, y);
	return true;
}

static bool pack(const struct tile_mem *m, const struct shape *s, const struct v3d_tex_layout *l,
		 uint32_t ttype, struct v3d_tfu71_job *j)
{
	const struct v3d_tfu71_args a = {
		.ttype = ttype,
		.cpp = TILE_CPP,
		.width = s->w,
		.height = s->h,
		.num_mm = l->levels - 1u,
		.src = { .addr = m->va_src + s->src_off * 4u, .tiling = V3D_TFU71_TILING_RASTER,
			 .stride_or_padded_height = s->pitch * TILE_CPP },
		/* both enums are Mesa's enum v3d_tiling_mode */
		.dst = { .addr = m->va_dst + TILE_GUARD + l->slices[0].offset,
			 .tiling = (enum v3d_tfu71_tiling)l->slices[0].tiling,
			 .stride_or_padded_height = l->slices[0].padded_height },
	};

	return v3d_tfu71_pack(&a, j);
}

static uint32_t changed(const uint32_t *p, uint32_t from, uint32_t to, uint32_t v)
{
	uint32_t n = 0;

	for (uint32_t i = from; i < to; i++)
		n += p[i] != v;
	return n;
}

/* Every word of one level in dst: its texels against want, the
 * rest against the fill. */
static void compare_level(const struct tile_mem *m, const struct v3d_tex_layout *l, uint32_t lv,
			  uint32_t fill_word, struct diff *d)
{
	const uint32_t from = IMG + l->slices[lv].offset / 4u, to = from + l->slices[lv].size / 4u;

	for (uint32_t i = from; i < to; i++) {
		if (!m->mask[i]) {
			d->padding += m->dst[i] != fill_word;
			continue;
		}
		d->texels++;
		if (m->dst[i] == m->want[i])
			continue;
		if (d->bad++ == 0)
			d->first = i;
		const uint32_t e = m->want[i] & 0x7f800000u, f = m->want[i] & 0x007fffffu;
		d->bad_nan += e == 0x7f800000u && f;
		d->bad_denormal += e == 0 && f;
	}
}

static uint32_t compare_outside(const struct tile_mem *m, const struct v3d_tex_layout *l, uint32_t fill_word)
{
	uint32_t n = 0, pos = 0;

	/* from the smallest level up: the order in memory */
	for (uint32_t lv = l->levels; lv-- > 0;) {
		const uint32_t from = IMG + l->slices[lv].offset / 4u;
		n += changed(m->dst, pos, from, fill_word);
		pos = from + l->slices[lv].size / 4u;
	}
	return n + changed(m->dst, pos, WORDS, fill_word);
}

/* One job on a cleaned dst, and dst dropped from the CPU's cache after it.
 * NULL, or why there is nothing to compare. */
static const char *run_job(const struct tile_ops *ops, const struct tile_mem *m, const char *name,
			   const struct v3d_tfu71_job *j, struct tile_done *d)
{
	if (ops->clean(m->src, TILE_SRC_BYTES) || ops->clean(m->dst, TILE_DST_BYTES))
		return "cache clean";
	memset(d, 0, sizeof(*d));
	ops->run(j, d);
	P("%s job: ICFG 0x%08x IIA 0x%08x IIS 0x%08x IOA 0x%08x IOC 0x%08x IOS 0x%08x\n", name, j->icfg, j->iia,
	  j->iis, j->ioa, j->ioc, j->ios);
	if (d->end == TILE_END_DEAD)
		return "not run: no GPU after a reset";
	if (d->end != TILE_END_DONE) {
		P("%s %s after %u us: INT_STS 0x%08x CS 0x%08x -> 0x%08x SU 0x%08x VIO_ADDR 0x%08x VIO_ID 0x%08x; "
		  "GPU reset: %d\n",
		  name, d->end == TILE_END_FAULT ? "MMU fault" : "timeout", d->ns / 1000u, d->int_sts, d->cs_before,
		  d->cs, d->su, d->vio_addr, d->vio_id, d->reset);
		return d->end == TILE_END_FAULT ? "MMU fault" : "timeout";
	}
	if (ops->inval(m->dst, TILE_DST_BYTES))
		return "cache invalidate";
	return NULL;
}

static void print_first(const struct tile_mem *m, const char *name, const struct diff *d, bool level0)
{
	const uint32_t w = m->want[d->first], g = m->dst[d->first];

	if (!d->bad)
		return;
	P("%s first wrong: image byte 0x%x", name, (d->first - IMG) * 4u);
	if (level0)
		P(" (texel %u,%u)", pattern_x(w), pattern_y(w));
	P(": 0x%08x, want 0x%08x\n", g, w);
}

/* ---- A ------------------------------------------------------------------- */

static void a_run(const struct tile_ops *ops, const struct tile_mem *m, const struct shape *s,
		  const struct v3d_tex_layout *l, const char *name, uint32_t ttype, struct outcome *o)
{
	struct v3d_tfu71_job j;
	struct tile_done done;
	struct diff d = { 0 };

	if (!pack(m, s, l, ttype, &j)) {
		o->fail = "job refused";
		return;
	}
	fill(m->dst, WORDS, FILL_A);
	o->fail = run_job(ops, m, name, &j, &done);
	if (o->fail)
		return;
	o->ns = done.ns;
	compare_level(m, l, 0, FILL_A, &d);
	d.outside = compare_outside(m, l, FILL_A);
	P("%s: %u of %u texels wrong (%u NaN, %u denormal as R32F), %u padding words written, %u words outside the "
	  "slice changed\n",
	  name, d.bad, d.texels, d.bad_nan, d.bad_denormal, d.padding, d.outside);
	print_first(m, name, &d, true);
	o->fail = d.bad ? "texels wrong" : d.outside ? "wrote outside" : NULL;
}

/* The bytes to expect from Mesa's tiler, timed, and the driver's walker,
 * timed too: both must agree. NULL, or what went wrong. */
static const char *a_expect(const struct tile_ops *ops, const struct tile_mem *m, const struct shape *s,
			    const struct v3d_tex_layout *l, uint32_t *mesa_ns, uint32_t *walker_ns)
{
	fill(m->want, WORDS, FILL_A);
	fill(m->dst, WORDS, FILL_A);
	if (ops->clean(m->src, TILE_SRC_BYTES) || ops->clean(m->want, TILE_DST_BYTES) ||
	    ops->clean(m->dst, TILE_DST_BYTES))
		return "cache clean";
	const uint32_t t0 = ops->now_ns();
	mesa_tile(m->nc_want + IMG, l, m->nc_src + s->src_off, s->pitch);
	const uint32_t t1 = ops->now_ns();
	v3d_tex_store_level((uint8_t *)(m->nc_dst + IMG), l, 0, (const uint8_t *)(m->nc_src + s->src_off),
			    s->pitch * TILE_CPP);
	const uint32_t t2 = ops->now_ns();
	*mesa_ns = t1 - t0;
	*walker_ns = t2 - t1;
	if (ops->inval(m->want, TILE_DST_BYTES) || ops->inval(m->dst, TILE_DST_BYTES))
		return "cache invalidate";
	if (memcmp(m->want, m->dst, TILE_DST_BYTES) != 0)
		return "the CPU tilers differ";
	return NULL;
}

static void put_result(const char *what, const struct outcome *o)
{
	if (o->fail)
		P("%s FAIL (%s)", what, o->fail);
	else
		P("%s PASS %u.%03u us", what, o->ns / 1000u, o->ns % 1000u);
}

static void a_case(const struct tile_ops *ops, const struct tile_mem *m, uint32_t c, bool pass[TILE_RUNS])
{
	const struct shape *s = &a_shape[c];
	static struct v3d_tex_layout l;
	struct outcome o[TILE_RUNS] = { { 0 } };
	uint32_t mesa_ns = 0, walker_ns = 0;
	const char *bad = "layout";
	bool laid = prepare(m, s, 1, &l);

	if (laid)
		bad = a_expect(ops, m, s, &l, &mesa_ns, &walker_ns);
	for (uint32_t i = 0; i < TILE_RUNS; i++) {
		char name[12];

		SP(name, sizeof(name), "A%u/%s", c + 1u, type_name[i]);
		if (bad)
			o[i].fail = bad;
		else
			a_run(ops, m, s, &l, name, i ? V3D_TFU71_TTYPE_RGBA8 : TTYPE_R32F, &o[i]);
		pass[i] = !o[i].fail;
	}
	P("v3d_tfu: A%u %ux%u pitch %u source +%u %s: ", c + 1u, s->w, s->h, s->pitch, s->src_off * 4u,
	  laid ? tiling_name(l.slices[0].tiling) : "?");
	put_result(type_name[0], &o[0]);
	P(", ");
	put_result(type_name[1], &o[1]);
	P("; CPU %u.%03u us (Mesa's tiler %u.%03u us)\n", walker_ns / 1000u, walker_ns % 1000u, mesa_ns / 1000u,
	  mesa_ns % 1000u);
}

/* ---- B1 ------------------------------------------------------------------ */

static void b_run(const struct tile_ops *ops, const struct tile_mem *m, const struct shape *s, const char *name,
		  struct outcome *o)
{
	static struct v3d_tex_layout l;
	struct v3d_tfu71_job j;
	struct tile_done done;
	struct diff base = { 0 }, mips = { 0 };
	uint32_t levels = 1, two_step_ns;

	for (uint32_t side = s->w > s->h ? s->w : s->h; side > 1u; side >>= 1)
		levels++;
	if (!prepare(m, s, levels, &l)) {
		o->fail = "layout";
		return;
	}
	if (!pack(m, s, &l, V3D_TFU71_TTYPE_RGBA8, &j)) {
		o->fail = "job refused";
		return;
	}

	/* the reference: the form the driver uses today, level 0 from the CPU
	 * and the levels after it from a DIMTW job */
	fill(m->dst, WORDS, FILL_A);
	mesa_tile(m->dst + IMG, &l, m->src, s->pitch);
	o->fail = run_job(ops, m, "B1 reference", &j, &done);
	if (o->fail) {
		o->fail = "no reference chain";
		return;
	}
	two_step_ns = done.ns;
	memcpy(m->want, m->dst, TILE_DST_BYTES);
	mesa_tile(m->want + IMG, &l, m->src, s->pitch); /* whatever that job did to it */

	/* one job: the base level written too */
	j.ioc &= ~V3D_TFU71_IOC_DIMTW;
	fill(m->dst, WORDS, FILL_B);
	o->fail = run_job(ops, m, name, &j, &done);
	if (o->fail)
		return;
	o->ns = done.ns;
	compare_level(m, &l, 0, FILL_B, &base);
	for (uint32_t lv = 1; lv < l.levels; lv++)
		compare_level(m, &l, lv, FILL_B, &mips);
	const uint32_t outside = compare_outside(m, &l, FILL_B);
	P("%s: level 0 %u of %u texels wrong, levels 1-%u %u of %u unlike the reference's, %u padding words written, "
	  "%u words outside the levels changed; reference job %u.%03u us\n",
	  name, base.bad, base.texels, l.levels - 1u, mips.bad, mips.texels, base.padding + mips.padding, outside,
	  two_step_ns / 1000u, two_step_ns % 1000u);
	print_first(m, name, &base, true);
	print_first(m, name, &mips, false);
	o->fail = base.bad ? "level 0 wrong" : mips.bad ? "mips differ" : outside ? "wrote outside" : NULL;
}

static void b_case(const struct tile_ops *ops, const struct tile_mem *m, bool pass[TILE_RUNS])
{
	static const char *const size[TILE_RUNS] = { "64x64", "800x600" };
	static const char *const name[TILE_RUNS] = { "B1/64x64", "B1/800x600" };
	struct outcome o[TILE_RUNS] = { { 0 } };

	for (uint32_t i = 0; i < TILE_RUNS; i++) {
		b_run(ops, m, &b_shape[i], name[i], &o[i]);
		pass[i] = !o[i].fail;
	}
	P("v3d_tfu: B1 RGBA8 level 0 and mips in one job: ");
	put_result(size[0], &o[0]);
	P(", ");
	put_result(size[1], &o[1]);
	P("\n");
}

/* ---- all ----------------------------------------------------------------- */

void tile_run_all(const struct tile_ops *ops, const struct tile_mem *m, struct tile_report *rep)
{
	memset(rep, 0, sizeof(*rep));
	for (uint32_t c = 0; c < TILE_A_CASES; c++)
		a_case(ops, m, c, rep->pass[c]);
	b_case(ops, m, rep->pass[TILE_A_CASES]);
}

void tile_not_run(const char *why)
{
	for (uint32_t c = 0; c < TILE_A_CASES; c++)
		P("v3d_tfu: A%u FAIL (not run: %s)\n", c + 1u, why);
	P("v3d_tfu: B1 FAIL (not run: %s)\n", why);
}

bool tile_summary(const struct tile_report *rep, char *out, size_t bytes)
{
	uint32_t n[TILE_RUNS] = { 0 }, type = TILE_RUNS;
	/* a type is usable when A1 to A3 pass in it; R32F also has to do every
	 * shape RGBA8 does */
	bool usable[TILE_RUNS] = { true, true };
	char cpu[4u * TILE_A_CASES + 1u] = "";

	for (uint32_t c = 0; c < TILE_A_CASES; c++) {
		for (uint32_t i = 0; i < TILE_RUNS; i++) {
			n[i] += rep->pass[c][i];
			if (c < 3u && !rep->pass[c][i])
				usable[i] = false;
		}
		if (rep->pass[c][1] && !rep->pass[c][0])
			usable[0] = false;
	}
	if (usable[0])
		type = 0;
	else if (usable[1])
		type = 1;
	for (uint32_t c = 0; type < TILE_RUNS && c < TILE_A_CASES; c++) {
		if (!rep->pass[c][type]) {
			const size_t at = strlen(cpu);
			SP(cpu + at, sizeof(cpu) - at, " A%u", c + 1u);
		}
	}
	const uint32_t b = (uint32_t)rep->pass[TILE_A_CASES][0] + rep->pass[TILE_A_CASES][1];
	SP(out, bytes, "A as R32F %u of %u, as RGBA8 %u of %u; B1 %u of %u; level 0 copy: %s%s%s", n[0], TILE_A_CASES,
	   n[1], TILE_A_CASES, b, TILE_RUNS, type < TILE_RUNS ? type_name[type] : "not usable",
	   cpu[0] ? ", on the CPU:" : "", cpu);
	return n[0] == TILE_A_CASES && n[1] == TILE_A_CASES && b == TILE_RUNS;
}
