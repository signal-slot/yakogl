/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * gm_fb_row.h: one row of the glmark2 image's frame dump as text
 * (driver/docs/glmark2.md, "The frame dump"). Pure C, no Zephyr: main.cpp
 * prints "glmark2-fb: <y> <crc16> <text>" with the text made here;
 * host/fb_row_test.c makes the same text on the host and
 * tools/cts/glmark2-fb.py decodes it (host/fb_row_test.sh).
 *
 * The text is the shorter of two lossless forms of the row's RGB888:
 *   raw     base64 of the w * 3 bytes;
 *   packed  "r:" and base64 of the row's pixels in runs: a control byte c,
 *           then for c < 128 the c + 1 pixels as they are, and for c >= 128
 *           one pixel that stands c - 126 times (2..129).
 * ':' is not a base64 character, so the forms cannot be taken for each other.
 * Nothing refers to another row: a lost line costs its own row only.
 */
#ifndef GM_FB_ROW_H
#define GM_FB_ROW_H

#include <stddef.h>
#include <stdint.h>

/* The room gm_fb_row_text needs for a row of w pixels: the raw form is 4 * w
 * characters, the packed form is taken only when shorter, and a NUL. */
#define GM_FB_ROW_TEXT_MAX(w) ((size_t)(w) * 4u + 1u)

/* base64 of a byte stream. With out NULL it only counts. */
struct gm_fb_b64 {
	char *out;
	size_t len; /* characters written or counted */
	uint32_t bits;
	unsigned int held; /* bytes in bits, 0..2 */
};

static inline void gm_fb_b64_emit(struct gm_fb_b64 *s, unsigned int chars, unsigned int pad)
{
	static const char abc[] =
		"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
	unsigned int i;

	if (s->out != NULL) {
		for (i = 0; i < chars; i++) {
			s->out[s->len + i] = abc[(s->bits >> (18u - 6u * i)) & 63u];
		}
		for (i = 0; i < pad; i++) {
			s->out[s->len + chars + i] = '=';
		}
	}
	s->len += chars + pad;
}

static inline void gm_fb_b64_put(struct gm_fb_b64 *s, uint8_t b)
{
	s->bits |= (uint32_t)b << (16u - 8u * s->held);
	if (++s->held == 3u) {
		gm_fb_b64_emit(s, 4u, 0u);
		s->bits = 0u;
		s->held = 0u;
	}
}

static inline void gm_fb_b64_end(struct gm_fb_b64 *s)
{
	if (s->held != 0u) {
		gm_fb_b64_emit(s, s->held + 1u, 3u - s->held);
		s->held = 0u;
		s->bits = 0u;
	}
}

static inline int gm_fb_same_pixel(const uint8_t *a, const uint8_t *b)
{
	return a[0] == b[0] && a[1] == b[1] && a[2] == b[2];
}

/* The packed form's bytes of the w pixels at rgb, into s. */
static inline void gm_fb_pack(struct gm_fb_b64 *s, const uint8_t *rgb, size_t w)
{
	size_t x = 0;

	while (x < w) {
		size_t n = 1, i;

		while (x + n < w && n < 129u && gm_fb_same_pixel(rgb + 3u * x, rgb + 3u * (x + n))) {
			n++;
		}
		if (n >= 2u) {
			gm_fb_b64_put(s, (uint8_t)(n + 126u));
			for (i = 0; i < 3u; i++) {
				gm_fb_b64_put(s, rgb[3u * x + i]);
			}
		} else {
			/* pixels as they are, up to the next two equal ones */
			while (x + n < w && n < 128u &&
			       !(x + n + 1u < w &&
				 gm_fb_same_pixel(rgb + 3u * (x + n), rgb + 3u * (x + n + 1u)))) {
				n++;
			}
			gm_fb_b64_put(s, (uint8_t)(n - 1u));
			for (i = 0; i < 3u * n; i++) {
				gm_fb_b64_put(s, rgb[3u * x + i]);
			}
		}
		x += n;
	}
	gm_fb_b64_end(s);
}

/* The text of one row of w pixels (rgb: w * 3 bytes) into out, which holds
 * GM_FB_ROW_TEXT_MAX(w) bytes; returns its length without the NUL. */
static inline size_t gm_fb_row_text(const uint8_t *rgb, size_t w, char *out)
{
	struct gm_fb_b64 count = {NULL, 0, 0, 0}, text = {out, 0, 0, 0};
	size_t i;

	gm_fb_pack(&count, rgb, w);
	if (2u + count.len < 4u * w) {
		out[0] = 'r';
		out[1] = ':';
		text.len = 2u;
		gm_fb_pack(&text, rgb, w);
	} else {
		for (i = 0; i < 3u * w; i++) {
			gm_fb_b64_put(&text, rgb[i]);
		}
		gm_fb_b64_end(&text);
	}
	out[text.len] = '\0';
	return text.len;
}

#endif /* GM_FB_ROW_H */
