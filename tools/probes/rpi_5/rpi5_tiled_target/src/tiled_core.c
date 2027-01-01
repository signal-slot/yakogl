/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* rpi5_tiled_target's cases (tiled_core.h, README.md). */
#include "tiled_core.h"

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

/* No pixel of any job has one of these values: the alphas differ. */
#define UNTOUCHED  0xa5a5a5a5u
#define CLEAR      0x5ad23c96u
#define TAG_FIRST  0xffu
#define TAG_SECOND 0x77u

#define IMG   (TILED_GUARD / 4u) /* the image's first word */
#define WORDS (TILED_BUF_BYTES / 4u)

/* rows untiled at once: a UIF block of 4-byte pixels is 8 high */
#define STRIP     8u
#define MAX_WIDTH 1600u

const struct tiled_case tiled_cases[TILED_CASES] = {
	{ "R1", 800, 600, 800, 600, TILED_RASTER },
	{ "U1", 800, 600, 800, 600, V3D_TEX_TILING_UIF_NO_XOR },
	{ "U2", 1600, 1200, 1600, 1200, V3D_TEX_TILING_UIF_NO_XOR },
	{ "X1", 256, 256, 256, 256, V3D_TEX_TILING_UIF_XOR },
	{ "B2", 16, 16, 16, 16, V3D_TEX_TILING_UBLINEAR_2_COLUMN },
	{ "B1", 8, 8, 8, 8, V3D_TEX_TILING_UBLINEAR_1_COLUMN },
	/* one utile: the same bytes as raster with a stride of 16 */
	{ "L1", 4, 4, 4, 4, V3D_TEX_TILING_LINEARTILE },
	{ "L2", 16, 4, 16, 4, V3D_TEX_TILING_LINEARTILE },
	/* a frame that ends inside a tile, a UIF block and a utile */
	{ "F1", 320, 200, 203, 133, V3D_TEX_TILING_UIF_NO_XOR },
};

static const char *format_name(uint32_t f)
{
	switch (f) {
	case TILED_RASTER:
		return "raster";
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

static bool is_uif(uint32_t f)
{
	return f == V3D_TEX_TILING_UIF_NO_XOR || f == V3D_TEX_TILING_UIF_XOR;
}

uint32_t tiled_pattern(uint32_t x, uint32_t y, uint32_t tag)
{
	return (x & 0xffu) | (y & 0xffu) << 8 | (x >> 8) << 16 | (y >> 8) << 20 | tag << 24;
}

bool tiled_layout(const struct tiled_case *c, struct tiled_image *im)
{
	memset(im, 0, sizeof(*im));
	if (c->memory_format == TILED_RASTER) {
		im->memory_format = TILED_RASTER;
		im->size_field = c->width * TILED_CPP;
		im->bytes = im->size_field * c->height;
	} else {
		if (!v3d_tex_layout(c->width, c->height, 1, TILED_CPP, &im->l))
			return false;
		const struct v3d_tex_slice *s = &im->l.slices[0];
		im->memory_format = (uint32_t)s->tiling;
		/* Mesa's v3d_surface_get_height_in_ub_or_stride
		 * (v3dx_rcl.c:50-70): a UIF block is two utiles of 4 rows high */
		im->size_field = is_uif(im->memory_format) ? s->padded_height / 8u : 0u;
		im->bytes = im->l.size;
	}
	return im->bytes <= TILED_BUF_BYTES - 2u * TILED_GUARD && c->width <= MAX_WIDTH;
}

/* What the first job leaves clear: a rectangle inside the frame. */
static struct tiled_rect hole(const struct tiled_case *c)
{
	const uint32_t w = c->frame_width, h = c->frame_height;

	return (struct tiled_rect){ w / 4u, h / 4u, w / 2u, h / 2u };
}

/* What the second job draws: beside the hole, not over it, so that both the
 * loaded clear colour and the loaded pattern stay to be seen. */
static struct tiled_rect second(const struct tiled_case *c)
{
	const uint32_t w = c->frame_width, h = c->frame_height;

	return (struct tiled_rect){ w / 2u, h / 4u, w - w / 4u, h - h / 4u };
}

static bool inside(const struct tiled_rect *r, uint32_t x, uint32_t y)
{
	return x >= r->x0 && x < r->x1 && y >= r->y0 && y < r->y1;
}

void tiled_make_job(const struct tiled_case *c, const struct tiled_image *im, bool load, struct tiled_job *j)
{
	const uint32_t w = c->frame_width, h = c->frame_height;
	const struct tiled_rect o = hole(c);

	*j = (struct tiled_job){
		.width = w,
		.height = h,
		.offset = TILED_GUARD,
		.memory_format = im->memory_format,
		.size_field = im->size_field,
		.load = load,
		.clear = CLEAR,
		.tag = load ? TAG_SECOND : TAG_FIRST,
	};
	if (load) {
		j->rects = 1;
		j->rect[0] = second(c);
		return;
	}
	/* the frame without the hole */
	j->rects = 4;
	j->rect[0] = (struct tiled_rect){ 0, 0, w, o.y0 };
	j->rect[1] = (struct tiled_rect){ 0, o.y0, o.x0, o.y1 };
	j->rect[2] = (struct tiled_rect){ o.x1, o.y0, w, o.y1 };
	j->rect[3] = (struct tiled_rect){ 0, o.y1, w, h };
}

uint32_t tiled_expected(const struct tiled_case *c, bool after_load, uint32_t x, uint32_t y)
{
	const struct tiled_rect o = hole(c), s = second(c);

	if (after_load && inside(&s, x, y))
		return tiled_pattern(x, y, TAG_SECOND);
	return inside(&o, x, y) ? CLEAR : tiled_pattern(x, y, TAG_FIRST);
}

static uint32_t changed(const uint32_t *p, uint32_t from, uint32_t to)
{
	uint32_t n = 0;

	for (uint32_t i = from; i < to; i++)
		n += p[i] != UNTOUCHED;
	return n;
}

static void compare_row(const struct tiled_case *c, bool after_load, const uint32_t *row, uint32_t y,
			struct tiled_diff *d)
{
	for (uint32_t x = 0; x < c->width; x++) {
		if (x >= c->frame_width || y >= c->frame_height) {
			if (row[x] != UNTOUCHED) {
				d->past++;
				d->past_x = x > d->past_x ? x : d->past_x;
				d->past_y = y > d->past_y ? y : d->past_y;
			}
			continue;
		}
		const uint32_t want = tiled_expected(c, after_load, x, y);
		d->pixels++;
		if (row[x] == want)
			continue;
		if (d->bad++ == 0) {
			d->x = x;
			d->y = y;
			d->got = row[x];
			d->want = want;
		}
	}
}

void tiled_compare(const struct tiled_case *c, const struct tiled_image *im, bool after_load,
		   const uint32_t *buf, struct tiled_diff *d)
{
	static uint32_t strip[STRIP * MAX_WIDTH];
	const uint32_t *img = buf + IMG;

	memset(d, 0, sizeof(*d));
	d->outside = changed(buf, 0, IMG) + changed(buf, IMG + im->bytes / 4u, WORDS);
	for (uint32_t y = 0; y < c->height; y += STRIP) {
		const uint32_t n = c->height - y < STRIP ? c->height - y : STRIP;
		const uint32_t *row = strip;

		if (im->memory_format == TILED_RASTER) {
			row = img + y * c->width;
		} else if (!v3d_tex_load_box((const uint8_t *)img, &im->l, 0, 0, y, c->width, n, (uint8_t *)strip,
					     c->width * TILED_CPP)) {
			/* never for a box inside the image; not a pass if it is */
			memset(strip, 0, sizeof(strip));
		}
		for (uint32_t i = 0; i < n; i++)
			compare_row(c, after_load, row + i * c->width, y + i, d);
	}
}

/* A UIF image read with the other XOR setting: says whether that is all that
 * is wrong with it. */
static void try_other_xor(const struct tiled_case *c, const struct tiled_image *im, bool after_load,
			  const uint32_t *buf, const char *step)
{
	static struct tiled_image other;
	struct tiled_diff d;

	if (!is_uif(im->memory_format))
		return;
	other = *im;
	other.memory_format = im->memory_format == V3D_TEX_TILING_UIF_XOR ? V3D_TEX_TILING_UIF_NO_XOR
									 : V3D_TEX_TILING_UIF_XOR;
	other.l.slices[0].tiling = (enum v3d_tex_tiling)other.memory_format;
	tiled_compare(c, &other, after_load, buf, &d);
	P("%s %s: read as %s, %u of %u px are wrong\n", c->name, step, format_name(other.memory_format), d.bad,
	  d.pixels);
}

/* One job and its comparison, with the verdict line. */
static bool step(const struct tiled_ops *ops, uint32_t *buf, const struct tiled_case *c,
		 const struct tiled_image *im, bool load)
{
	const char *name = load ? "load" : "store", *why;
	struct tiled_job j;
	struct tiled_diff d = { 0 };

	tiled_make_job(c, im, load, &j);
	why = ops->clean(buf, TILED_BUF_BYTES) ? "cache clean" : ops->run(&j);
	if (!why && ops->inval(buf, TILED_BUF_BYTES))
		why = "cache invalidate";
	if (why) {
		P("rpi5_tiled: %s %s FAIL (%s)\n", c->name, name, why);
		return false;
	}
	tiled_compare(c, im, load, buf, &d);
	const bool ok = !d.bad && !d.past && !d.outside;
	P("rpi5_tiled: %s %s %s (%u of %u px wrong", c->name, name, ok ? "PASS" : "FAIL", d.bad, d.pixels);
	if (d.bad)
		P(", first at %u,%u: 0x%08x, want 0x%08x", d.x, d.y, d.got, d.want);
	if (d.past)
		P("; %u px past the frame written, up to x %u, y %u", d.past, d.past_x, d.past_y);
	P("; %u words outside the image changed)\n", d.outside);
	if (d.bad)
		try_other_xor(c, im, load, buf, name);
	return ok;
}

void tiled_run_all(const struct tiled_ops *ops, uint32_t *buf, struct tiled_report *rep)
{
	static struct tiled_image im;

	memset(rep, 0, sizeof(*rep));
	for (uint32_t i = 0; i < TILED_CASES; i++) {
		const struct tiled_case *c = &tiled_cases[i];

		if (!tiled_layout(c, &im)) {
			P("rpi5_tiled: %s store FAIL (layout)\n", c->name);
			P("rpi5_tiled: %s load FAIL (not run: no image)\n", c->name);
			continue;
		}
		P("%s: %ux%u RGBA8 %s, size field %u, %u bytes, frame %ux%u\n", c->name, c->width, c->height,
		  format_name(im.memory_format), im.size_field, im.bytes, c->frame_width, c->frame_height);
		if (im.memory_format != c->memory_format)
			P("%s: the layout code gives %s, the case is for %s\n", c->name, format_name(im.memory_format),
			  format_name(c->memory_format));
		for (uint32_t w = 0; w < WORDS; w++)
			buf[w] = UNTOUCHED;
		rep->store[i] = step(ops, buf, c, &im, false);
		/* also after a wrong store: what the load keeps of it is seen */
		rep->load[i] = step(ops, buf, c, &im, true);
	}
}

void tiled_not_run(const char *why)
{
	for (uint32_t i = 0; i < TILED_CASES; i++) {
		P("rpi5_tiled: %s store FAIL (not run: %s)\n", tiled_cases[i].name, why);
		P("rpi5_tiled: %s load FAIL (not run: %s)\n", tiled_cases[i].name, why);
	}
}

bool tiled_summary(const struct tiled_report *rep, char *out, size_t bytes)
{
	char failed[TILED_CASES * 2u * 9u + 1u] = ""; /* " U1 store" a step */
	uint32_t pass = 0;

	for (uint32_t i = 0; i < TILED_CASES * 2u; i++) {
		const bool load = i & 1u;
		const size_t at = strlen(failed);

		if (load ? rep->load[i / 2u] : rep->store[i / 2u])
			pass++;
		else
			SP(failed + at, sizeof(failed) - at, " %s %s", tiled_cases[i / 2u].name, load ? "load" : "store");
	}
	SP(out, bytes, "%u of %u steps pass%s%s", pass, TILED_CASES * 2u, failed[0] ? "; failed:" : "", failed);
	return pass == TILED_CASES * 2u;
}
