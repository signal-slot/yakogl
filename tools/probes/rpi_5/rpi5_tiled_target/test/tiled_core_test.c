/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * tiled_core.c on the host: the layout of every case, the comparison with one
 * pixel changed, and the verdicts against a model GPU that reads the jobs and
 * goes wrong in one way at a time. The model is not evidence of what the
 * V3D does.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "tiled_core.h"

enum how {
	GOOD,
	NO_LOAD,      /* the load leaves the tile buffer at 0 */
	NO_STORE,     /* nothing reaches memory */
	NO_SECOND,    /* the second job's store does nothing */
	RASTER_ONLY,  /* the memory format is ignored */
	XOR_AS_NO_XOR,
	NO_PADDING,   /* the size field is ignored: the height is taken one UIF block too small */
	WHOLE_BLOCKS, /* a store writes whole 8x8 blocks past the frame */
	BEFORE,       /* one word before the image */
	AFTER,        /* one word after it */
	HANGS_U1,     /* the store of U1 does not end */
	HOWS,
};

/* the cases by their place in tiled_cases */
enum { R1, U1, U2, X1, B2, B1, L1, L2, F1 };

/* the steps that must pass: bit 2i case i's store, bit 2i + 1 its load */
#define ALL     ((1u << (2u * TILED_CASES)) - 1u)
#define STORES  (ALL / 3u)
#define STEP(i, load) (1u << (2u * (i) + (load)))
#define BOTH(i) (3u << (2u * (i)))

static const struct {
	const char *name;
	uint32_t pass;
} expect[HOWS] = {
	[GOOD] = { "good", ALL },
	[NO_LOAD] = { "no load", STORES },
	[NO_STORE] = { "no store", 0 },
	[NO_SECOND] = { "no second store", STORES },
	[RASTER_ONLY] = { "raster only", BOTH(R1) | BOTH(L1) },
	[XOR_AS_NO_XOR] = { "XOR as no XOR", ALL & ~BOTH(X1) },
	[NO_PADDING] = { "wrong height", ALL & ~(BOTH(U1) | BOTH(U2) | BOTH(X1) | BOTH(F1)) },
	[WHOLE_BLOCKS] = { "whole blocks", ALL & ~BOTH(F1) },
	[BEFORE] = { "a word before", 0 },
	[AFTER] = { "a word after", 0 },
	[HANGS_U1] = { "U1 hangs", ALL & ~BOTH(U1) },
};

static struct {
	enum how how;
	uint32_t *buf;
	unsigned int jobs;
} t;

static int cache_ok(void *p, size_t n)
{
	(void)p;
	return n != TILED_BUF_BYTES;
}

/* The image the job's packets describe: the format, the size field and the
 * frame are all a V3D is given. 1600 wide is enough for every case. */
static void model_image(const struct tiled_job *j, struct v3d_tex_layout *l)
{
	uint32_t f = j->memory_format, h = j->size_field * 8u, w = 1600;

	if (t.how == XOR_AS_NO_XOR && f == V3D_TEX_TILING_UIF_XOR)
		f = V3D_TEX_TILING_UIF_NO_XOR;
	if (t.how == NO_PADDING && h)
		h -= 8u;
	if (f < V3D_TEX_TILING_UIF_NO_XOR) {
		w = (j->width + 7u) & ~7u;
		h = (j->height + 7u) & ~7u;
	}
	memset(l, 0, sizeof(*l));
	l->width = w;
	l->height = h;
	l->levels = 1;
	l->cpp = 4;
	l->slices[0].stride = w * 4u;
	l->slices[0].padded_height = h;
	l->slices[0].tiling = (enum v3d_tex_tiling)f;
}

/* n pixels from (x, y) on of the image in the buffer, through Mesa's tiler */
static void access_px(const struct tiled_job *j, const struct v3d_tex_layout *l, uint32_t x, uint32_t y, uint32_t n,
		      uint32_t *v, bool store)
{
	uint8_t *img = (uint8_t *)t.buf + j->offset;

	if (j->memory_format == TILED_RASTER || t.how == RASTER_ONLY) {
		const uint32_t pitch = j->memory_format == TILED_RASTER ? j->size_field : j->width * 4u;
		uint32_t *p = (uint32_t *)(img + y * pitch) + x;

		memcpy(store ? p : v, store ? v : p, n * 4u);
		return;
	}
	if (y >= l->height)
		return; /* NO_PADDING's missing rows */
	if (store ? !v3d_tex_store_box(img, l, 0, x, y, n, 1, (const uint8_t *)v, n * 4u)
		  : !v3d_tex_load_box(img, l, 0, x, y, n, 1, (uint8_t *)v, n * 4u))
		abort();
}

static const char *run(const struct tiled_job *j)
{
	struct v3d_tex_layout l;
	uint32_t w = j->width, h = j->height;

	t.jobs++;
	if (t.how == HANGS_U1 && j->width == 800u && j->memory_format != TILED_RASTER)
		return "render: timeout; GPU reset: 0";
	if (t.how == NO_STORE || (t.how == NO_SECOND && j->load))
		return NULL;
	model_image(j, &l);
	if (t.how == WHOLE_BLOCKS && j->size_field && j->memory_format != TILED_RASTER) {
		w = (w + 7u) & ~7u;
		h = (h + 7u) & ~7u;
	}
	for (uint32_t y = 0; y < h; y++) {
		static uint32_t row[1600];

		for (uint32_t x = 0; x < w; x++)
			row[x] = j->load ? 0 : j->clear;
		if (j->load && t.how != NO_LOAD)
			access_px(j, &l, 0, y, w, row, false);
		for (uint32_t x = 0; x < w; x++) {
			for (uint32_t i = 0; i < j->rects; i++) {
				const struct tiled_rect *q = &j->rect[i];
				if (x >= q->x0 && x < q->x1 && y >= q->y0 && y < q->y1)
					row[x] = tiled_pattern(x, y, j->tag);
			}
		}
		access_px(j, &l, 0, y, w, row, true);
	}
	if (t.how == BEFORE)
		t.buf[j->offset / 4u - 1u] = 0;
	if (t.how == AFTER)
		t.buf[TILED_BUF_BYTES / 4u - 1u] = 0;
	return NULL;
}

static unsigned int failed;

static void check(bool ok, const char *what, const char *name)
{
	if (!ok) {
		fprintf(stderr, "FAIL %s: %s\n", name, what);
		failed++;
	}
}

/* The layout each case is for, and the size field of its packets. */
static void layouts(void)
{
	static const uint32_t size_field[TILED_CASES] = { 3200, 75, 150, 32, 0, 0, 0, 0, 25 };

	for (uint32_t i = 0; i < TILED_CASES; i++) {
		const struct tiled_case *c = &tiled_cases[i];
		struct tiled_image im;

		check(tiled_layout(c, &im), "no layout", c->name);
		check(im.memory_format == c->memory_format, "another layout", c->name);
		check(im.size_field == size_field[i], "size field", c->name);
		/* every word of the image is a pixel: nothing in it goes unchecked */
		check(im.bytes == c->width * c->height * 4u, "padding in the image", c->name);
	}
}

/* A right image passes; one changed pixel, in either place, is found, counted
 * and named. */
static void one_pixel(uint32_t i, bool after_load)
{
	const struct tiled_case *c = &tiled_cases[i];
	const uint32_t at[3][2] = {
		{ 0, 0 },
		{ c->frame_width / 2u, c->frame_height / 2u },
		{ c->frame_width - 1u, c->frame_height - 1u },
	};
	struct tiled_image im;
	struct tiled_job j;
	struct tiled_diff d;
	struct v3d_tex_layout l;

	t.how = GOOD;
	tiled_layout(c, &im);
	memset(t.buf, 0xa5, TILED_BUF_BYTES);
	for (int s = 0; s <= (int)after_load; s++) {
		tiled_make_job(c, &im, s, &j);
		run(&j);
	}
	tiled_compare(c, &im, after_load, t.buf, &d);
	check(!d.bad && !d.past && !d.outside && d.pixels == c->frame_width * c->frame_height, "the right image", c->name);
	model_image(&j, &l);
	for (uint32_t k = 0; k < 3; k++) {
		const uint32_t x = at[k][0], y = at[k][1];
		uint32_t v = 0, w;

		access_px(&j, &l, x, y, 1, &v, false);
		w = v ^ 1u; /* the smallest change */
		access_px(&j, &l, x, y, 1, &w, true);
		tiled_compare(c, &im, after_load, t.buf, &d);
		check(d.bad == 1u && d.x == x && d.y == y && d.got == w && d.want == v && !d.past && !d.outside,
		      "one changed pixel", c->name);
		access_px(&j, &l, x, y, 1, &v, true);
	}
}

/* One verdict line for each step in what `log` holds from `from` on, and it
 * says what the report says. */
static bool lines_ok(FILE *log, long from, uint32_t pass)
{
	uint32_t seen = 0, n = 0;
	char line[512];

	fflush(log);
	fseek(log, from, SEEK_SET);
	while (fgets(line, sizeof(line), log)) {
		char name[8], step[8], verdict[8];

		if (sscanf(line, "rpi5_tiled: %7s %7s %7s", name, step, verdict) != 3)
			continue;
		for (uint32_t i = 0; i < TILED_CASES; i++) {
			if (strcmp(name, tiled_cases[i].name) != 0)
				continue;
			const uint32_t bit = STEP(i, strcmp(step, "load") == 0);
			if (strcmp(verdict, pass & bit ? "PASS" : "FAIL") == 0)
				seen |= bit;
		}
		n++;
	}
	fseek(log, 0, SEEK_END);
	return seen == ALL && n == 2u * TILED_CASES;
}

/* argv[1]: the file stdout goes to, read back for the lines */
int main(int argc, char **argv)
{
	const struct tiled_ops ops = { cache_ok, cache_ok, run };

	if (argc != 2 || !freopen(argv[1], "w+", stdout))
		return 2;
	t.buf = malloc(TILED_BUF_BYTES);
	if (!t.buf)
		return 2;
	layouts();
	for (uint32_t i = 0; i < TILED_CASES; i++) {
		one_pixel(i, false);
		one_pixel(i, true);
	}
	for (unsigned int h = 0; h < HOWS; h++) {
		struct tiled_report rep;
		uint32_t pass = 0;
		char said[240];
		const long from = ftell(stdout);

		t.how = (enum how)h;
		t.jobs = 0;
		tiled_run_all(&ops, t.buf, &rep);
		for (uint32_t i = 0; i < TILED_CASES; i++)
			pass |= (rep.store[i] ? STEP(i, 0) : 0u) | (rep.load[i] ? STEP(i, 1) : 0u);
		const bool all = tiled_summary(&rep, said, sizeof(said));
		if (pass != expect[h].pass)
			fprintf(stderr, "%s: 0x%04x, want 0x%04x: %s\n", expect[h].name, pass, expect[h].pass, said);
		check(pass == expect[h].pass, "the steps that pass", expect[h].name);
		check(all == (expect[h].pass == ALL), "the summary", expect[h].name);
		check(pass & STEP(F1, 1) || strstr(said, "F1 load"), "the summary's last step", expect[h].name);
		check(t.jobs == 2u * TILED_CASES, "a job was left out", expect[h].name);
		check(lines_ok(stdout, from, pass), "the verdict lines", expect[h].name);
	}
	const long from = ftell(stdout);
	tiled_not_run("no GPU");
	check(lines_ok(stdout, from, 0), "the verdict lines", "not run");
	free(t.buf);
	fprintf(stderr, failed ? "tiled_core: %u failed\n" : "tiled_core: ok\n", failed);
	return failed != 0;
}
