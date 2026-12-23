/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The verdict record (vi95_record.h): only 32-bit aligned stores to the
 * area, which the board maps as device memory.
 */
#include "vi95_record.h"

static uint32_t crc32_step(uint32_t c, uint8_t b)
{
	c ^= b;
	for (int k = 0; k < 8; k++) {
		c = (c >> 1) ^ (0xedb88320u & (0u - (c & 1u)));
	}
	return c;
}

static void put_header(struct vi95_rec *r)
{
	uint32_t h[6] = {
		VI95_REC_MAGIC, VI95_REC_VERSION | r->flags << 16, r->len, r->lines, r->stamp,
		~r->crc,
	};
	uint32_t c = 0xffffffffu;

	for (int i = 0; i < 6; i++) {
		for (int k = 0; k < 4; k++) {
			c = crc32_step(c, (uint8_t)(h[i] >> (8 * k)));
		}
	}
	r->w[2] = h[2];
	r->w[3] = h[3];
	r->w[5] = h[5];
	r->w[1] = h[1];
	r->w[6] = ~c;
}

void vi95_rec_init(struct vi95_rec *r, volatile uint32_t *area, uint32_t stamp)
{
	r->w = area;
	r->len = 0;
	r->lines = 0;
	r->flags = 0;
	r->stamp = stamp;
	r->crc = 0xffffffffu;
	r->tail = 0;
	/* an old magic never stands over the new words */
	r->w[0] = 0;
	r->w[4] = stamp;
	r->w[7] = 0;
	put_header(r);
	r->w[0] = VI95_REC_MAGIC;
}

void vi95_rec_append(struct vi95_rec *r, const char *line, size_t n)
{
	if (n > VI95_REC_SIZE - VI95_REC_HEADER - r->len) {
		r->flags |= VI95_REC_DROPPED;
		put_header(r);
		return;
	}
	for (size_t i = 0; i < n; i++) {
		uint32_t at = r->len + (uint32_t)i;
		uint8_t b = (uint8_t)line[i];

		r->tail |= (uint32_t)b << (8 * (at & 3u));
		r->crc = crc32_step(r->crc, b);
		r->w[(VI95_REC_HEADER + at) / 4] = r->tail;
		if ((at & 3u) == 3u) {
			r->tail = 0;
		}
	}
	r->len += (uint32_t)n;
	r->lines++;
	put_header(r);
}

void vi95_rec_end(struct vi95_rec *r)
{
	r->flags |= VI95_REC_ENDED;
	put_header(r);
}
