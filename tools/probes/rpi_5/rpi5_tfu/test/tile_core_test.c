/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * tile_core.c against a model TFU that reads the job's words, one run for
 * each way the board may answer: each must give its own verdict, and every
 * case must print its line in each. The model is not evidence of what the
 * TFU does.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "tile_core.h"
#include "v3d_tex.h"

#define VA_SRC 0x00100000u
#define VA_DST 0x00400000u

enum how {
	GOOD,
	PADS,            /* writes the slice's padding too */
	QUIETS_NANS,     /* R32F: a signalling NaN becomes a quiet one */
	FLUSHES,         /* R32F: denormals become 0 */
	NO_PITCH,        /* the source's rows are taken as `width` long */
	PAGE_SOURCE,     /* the source address loses its low bits */
	WRITES_NOTHING,
	NO_BASE,         /* never writes level 0 when it makes mips */
	NO_MIPS,         /* DIMTW clear: writes level 0 only */
	OUTSIDE,         /* one word before the image */
	AFTER,           /* one word past the slice */
	HANGS_A4,
	FAULTS_A4,
	DIES_A4,         /* the reset after it fails */
	LAST_ROW,        /* the last row is left out when the height is odd */
	HOWS,
};

static struct {
	enum how how;
	struct tile_mem mem;
	uint32_t ns;
	bool dead;
	unsigned int jobs, bad_jobs;
} t;

static int cache_ok(void *p, size_t n)
{
	(void)p;
	(void)n;
	return 0;
}

static uint32_t now_ns(void)
{
	return t.ns += 1000u;
}

static uint32_t avg(const uint32_t *p, uint32_t pw, uint32_t ph, uint32_t x, uint32_t y)
{
	const uint32_t x1 = 2u * x + 1u < pw ? 2u * x + 1u : pw - 1u, x0 = 2u * x < pw ? 2u * x : 0u;
	const uint32_t y1 = 2u * y + 1u < ph ? 2u * y + 1u : ph - 1u, y0 = 2u * y < ph ? 2u * y : 0u;
	uint32_t out = 0;

	for (unsigned int c = 0; c < 32u; c += 8u)
		out |= ((((p[y0 * pw + x0] >> c) & 0xffu) + ((p[y0 * pw + x1] >> c) & 0xffu) +
			 ((p[y1 * pw + x0] >> c) & 0xffu) + ((p[y1 * pw + x1] >> c) & 0xffu) + 2u) /
			4u)
		       << c;
	return out;
}

static uint32_t as_type(uint32_t v, uint32_t ttype)
{
	const uint32_t e = v & 0x7f800000u, f = v & 0x007fffffu;

	if (ttype != 29u)
		return v;
	if (t.how == QUIETS_NANS && e == 0x7f800000u && f)
		return v | 0x00400000u;
	if (t.how == FLUSHES && e == 0)
		return v & 0x80000000u;
	return v;
}

static void run(const struct v3d_tfu71_job *j, struct tile_done *d)
{
	const uint32_t w = j->ios & 0xffffu, h = j->ios >> 16, mips = (j->ioc >> 4) & 0xfu;
	const bool dimtw = j->ioc & 1u;
	const uint32_t ttype = (j->icfg >> 16) & 0x7fu;
	const bool a4 = w == 95u;
	struct v3d_tex_layout l;

	t.jobs++;
	d->ns = 5000;
	if (t.dead) {
		d->end = TILE_END_DEAD;
		return;
	}
	if (a4 && (t.how == HANGS_A4 || t.how == DIES_A4)) {
		d->end = TILE_END_TIMEOUT;
		t.dead = t.how == DIES_A4;
		return;
	}
	if (a4 && t.how == FAULTS_A4) {
		d->end = TILE_END_FAULT;
		return;
	}
	if (!v3d_tex_layout(w, h, mips + 1u, 4, &l) || (j->ioc >> 12 & 0xfu) != 2u + (uint32_t)l.slices[0].tiling ||
	    j->icfg >> 23 != 0u || (mips && ttype != V3D_TFU71_TTYPE_RGBA8) || (dimtw && !mips) ||
	    j->ioa != VA_DST + TILE_GUARD + l.slices[0].offset) {
		t.bad_jobs++;
		return;
	}
	if (t.how == WRITES_NOTHING)
		return;

	uint8_t *img = (uint8_t *)t.mem.dst + (j->ioa - VA_DST) - l.slices[0].offset;
	const uint32_t iia = t.how == PAGE_SOURCE ? j->iia & ~0xfffu : j->iia;
	const uint32_t *in = t.mem.src + (iia - VA_SRC) / 4u;
	const uint32_t pitch = t.how == NO_PITCH ? w : j->iis;
	const uint32_t rows = t.how == LAST_ROW && (h & 1u) ? h - 1u : h;
	uint32_t *up = malloc(w * h * 4u), *lv = malloc(w * h * 4u);
	if (!up || !lv)
		abort();
	for (uint32_t y = 0; y < h; y++)
		for (uint32_t x = 0; x < w; x++)
			up[y * w + x] = as_type(in[y * pitch + x], ttype);
	if (!dimtw && !(t.how == NO_BASE && mips)) {
		if (t.how == PADS)
			memset(img + l.slices[0].offset, 0x33, l.slices[0].size);
		if (!v3d_tex_store_box(img, &l, 0, 0, 0, w, rows, (const uint8_t *)up, w * 4u))
			t.bad_jobs++;
	}
	uint32_t pw = w, ph = h;
	for (uint32_t i = 1; i <= mips && !(t.how == NO_MIPS && !dimtw); i++) {
		const uint32_t lw = w >> i ? w >> i : 1u, lh = h >> i ? h >> i : 1u;
		for (uint32_t y = 0; y < lh; y++)
			for (uint32_t x = 0; x < lw; x++)
				lv[y * lw + x] = avg(up, pw, ph, x, y);
		v3d_tex_store_level(img, &l, i, (const uint8_t *)lv, lw * 4u);
		memcpy(up, lv, lw * lh * 4u);
		pw = lw;
		ph = lh;
	}
	if (t.how == OUTSIDE)
		memset(img - 4, 0, 4);
	if (t.how == AFTER)
		memset(img + l.size, 0, 4);
	free(up);
	free(lv);
}

#define ALL_A 0x7fu
/* the cases that must pass: bit c is case A(c+1) */
static const struct expect {
	const char *name;
	uint32_t r32f, rgba8, b1;
	const char *says;
} expect[HOWS] = {
	[GOOD] = { "good", ALL_A, ALL_A, 3, "level 0 copy: R32F" },
	[PADS] = { "pads", ALL_A, ALL_A, 3, "level 0 copy: R32F" },
	[QUIETS_NANS] = { "quiets NaNs", 0, ALL_A, 3, "level 0 copy: RGBA8" },
	[FLUSHES] = { "flushes denormals", 0, ALL_A, 3, "level 0 copy: RGBA8" },
	[NO_PITCH] = { "ignores the pitch", ALL_A & ~0x10u, ALL_A & ~0x10u, 3, "level 0 copy: R32F, on the CPU: A5" },
	[PAGE_SOURCE] = { "source by page", ALL_A & ~0x40u, ALL_A & ~0x40u, 3, "level 0 copy: R32F, on the CPU: A7" },
	[WRITES_NOTHING] = { "writes nothing", 0, 0, 0, "level 0 copy: not usable" },
	[NO_BASE] = { "no base with mips", ALL_A, ALL_A, 0, "B1 0 of 2; level 0 copy: R32F" },
	[NO_MIPS] = { "no mips with the base", ALL_A, ALL_A, 0, "B1 0 of 2; level 0 copy: R32F" },
	[OUTSIDE] = { "a word before", 0, 0, 0, "level 0 copy: not usable" },
	[AFTER] = { "a word after", 0, 0, 0, "level 0 copy: not usable" },
	[HANGS_A4] = { "A4 hangs", ALL_A & ~8u, ALL_A & ~8u, 3, "level 0 copy: R32F, on the CPU: A4" },
	[FAULTS_A4] = { "A4 faults", ALL_A & ~8u, ALL_A & ~8u, 3, "level 0 copy: R32F, on the CPU: A4" },
	[DIES_A4] = { "A4 kills the GPU", 7, 7, 0, "level 0 copy: R32F, on the CPU: A4 A5 A6 A7" },
	[LAST_ROW] = { "odd last row", ALL_A & ~8u, ALL_A & ~8u, 3, "level 0 copy: R32F, on the CPU: A4" },
};

/* One verdict line a case in what `log` holds from `from` on. */
static bool lines_ok(FILE *log, long from)
{
	unsigned int seen[TILE_CASES] = { 0 }, other = 0;
	char line[512];

	fflush(log);
	fseek(log, from, SEEK_SET);
	while (fgets(line, sizeof(line), log)) {
		if (strncmp(line, "v3d_tfu: ", 9) != 0)
			continue;
		if (line[9] == 'A' && line[10] >= '1' && line[10] <= '7')
			seen[line[10] - '1']++;
		else if (strncmp(line + 9, "B1 ", 3) == 0)
			seen[TILE_A_CASES]++;
		else
			other++;
	}
	fseek(log, 0, SEEK_END);
	for (unsigned int c = 0; c < TILE_CASES; c++)
		if (seen[c] != 1u)
			return false;
	return other == 0;
}

static bool pattern_ok(void)
{
	unsigned int snan = 0, qnan = 0, denormal = 0, opaque_blue = 0;

	for (uint32_t y = 0; y < 4u; y++) { /* the smallest case, A6 */
		for (uint32_t x = 0; x < 16u; x++) {
			const uint32_t v = tile_pattern(x, y), f = v & 0x7fffffu;
			const bool ones = (v & 0x7f800000u) == 0x7f800000u;
			snan += ones && f && !(f & 0x400000u);
			qnan += ones && (f & 0x400000u);
			denormal += !(v & 0x7f800000u) && f;
			opaque_blue += v >> 24 == 0xffu && ((v >> 16) & 0xffu) >= 128u;
		}
	}
	return snan && qnan && denormal && opaque_blue;
}

/* argv[1]: the file stdout goes to, read back for the lines */
int main(int argc, char **argv)
{
	const struct tile_ops ops = { cache_ok, cache_ok, now_ns, run };
	unsigned int failed = 0;
	struct tile_mem *m = &t.mem;

	if (argc != 2 || !freopen(argv[1], "w+", stdout))
		return 2;
	/* each its own allocation: ASan sees a step past any of them */
	m->src = m->nc_src = malloc(TILE_SRC_BYTES);
	m->dst = m->nc_dst = malloc(TILE_DST_BYTES);
	m->want = m->nc_want = malloc(TILE_DST_BYTES);
	m->mask = malloc(TILE_DST_BYTES);
	if (!m->src || !m->dst || !m->want || !m->mask)
		return 2;
	m->va_src = VA_SRC;
	m->va_dst = VA_DST;

	if (!pattern_ok()) {
		fprintf(stderr, "the pattern lacks one of R32F's classes\n");
		failed++;
	}
	for (unsigned int h = 0; h < HOWS; h++) {
		const struct expect *e = &expect[h];
		struct tile_report rep;
		uint32_t r32f = 0, rgba8 = 0;
		char says[256];
		const long from = ftell(stdout);

		t.how = (enum how)h;
		t.dead = false;
		t.bad_jobs = 0;
		memset(m->src, 0, TILE_SRC_BYTES);
		tile_run_all(&ops, m, &rep);
		for (unsigned int c = 0; c < TILE_A_CASES; c++) {
			r32f |= (uint32_t)rep.pass[c][0] << c;
			rgba8 |= (uint32_t)rep.pass[c][1] << c;
		}
		const uint32_t b1 = (uint32_t)rep.pass[TILE_A_CASES][0] | (uint32_t)rep.pass[TILE_A_CASES][1] << 1;
		const bool all = tile_summary(&rep, says, sizeof(says));
		const size_t n = strlen(says), k = strlen(e->says);
		const bool lines = lines_ok(stdout, from);
		if (r32f != e->r32f || rgba8 != e->rgba8 || b1 != e->b1 || t.bad_jobs || !lines ||
		    all != (e->r32f == ALL_A && e->rgba8 == ALL_A && e->b1 == 3u) || n < k ||
		    strcmp(says + n - k, e->says) != 0) {
			fprintf(stderr, "%s: R32F 0x%x RGBA8 0x%x B1 %u, bad jobs %u, lines %s: %s\n", e->name, r32f,
				rgba8, b1, t.bad_jobs, lines ? "right" : "wrong", says);
			failed++;
		}
	}
	const long from = ftell(stdout);
	tile_not_run("no GPU");
	if (!lines_ok(stdout, from)) {
		fprintf(stderr, "not run: a case has no line\n");
		failed++;
	}
	free(m->src);
	free(m->dst);
	free(m->want);
	free(m->mask);
	fprintf(stderr, failed ? "tile_core: %u failed\n" : "tile_core: ok\n", failed);
	return failed != 0;
}
