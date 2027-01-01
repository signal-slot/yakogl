/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * fb_row_test.c: the frame dump's row text (src/gm_fb_row.h) on the host.
 *
 *   fb_row_test <log> <rgb>
 *
 * Writes to <log> one "glmark2-fb:" dump per width, its rows flat, of long and
 * short runs, gradients and random, as the image prints them, and to <rgb> the
 * rows' own bytes in the same order. fb_row_test.sh decodes the log with
 * tools/cts/glmark2-fb.py and compares. Checked here: no text is longer than
 * the raw form, a random row is the raw form itself, and nothing is written
 * past GM_FB_ROW_TEXT_MAX. Exit 1 on a difference.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "gm_fb_row.h"

#define MAX_W 800
#define ROWS 9

static uint32_t s_seed = 1u;

static uint8_t noise(void)
{
	s_seed = s_seed * 1103515245u + 12345u;
	return (uint8_t)(s_seed >> 16);
}

/* Row kind k of w pixels. */
static void make_row(int k, size_t w, uint8_t *rgb)
{
	size_t x, c;

	for (x = 0; x < w; x++) {
		for (c = 0; c < 3; c++) {
			uint8_t v = 0;

			switch (k) {
			case 0: /* flat */
				v = (uint8_t)(40u + c);
				break;
			case 1: /* black */
				v = 0;
				break;
			case 2: /* a gradient, every pixel its own */
				v = (uint8_t)(x + 80u * c);
				break;
			case 3: /* a gradient in steps of four pixels */
				v = (uint8_t)(x / 4u + 80u * c);
				break;
			case 4: /* pairs */
				v = (uint8_t)(x / 2u * 7u + c);
				break;
			case 5: /* a flat background, a noisy middle */
				v = x > w / 3u && x < w / 2u ? noise() : 200u;
				break;
			case 6: /* runs of 129 and 130 */
				v = (uint8_t)((x < 129u ? 0u : x < 259u ? 1u : 2u) + c);
				break;
			case 7: /* one pixel differs at the end */
				v = x + 1u == w ? 255u : 5u;
				break;
			default: /* random */
				v = noise();
				break;
			}
			rgb[3u * x + c] = v;
		}
	}
}

/* CRC-16/CCITT-FALSE, as the image's crc16_byte. */
static uint16_t crc16(const uint8_t *p, size_t n)
{
	uint16_t crc = 0xffffu;
	int i;

	while (n--) {
		crc ^= (uint16_t)(*p++ << 8);
		for (i = 0; i < 8; i++) {
			crc = (crc & 0x8000u) ? (uint16_t)((crc << 1) ^ 0x1021u) : (uint16_t)(crc << 1);
		}
	}
	return crc;
}

int main(int argc, char **argv)
{
	static const size_t widths[] = {1, 2, 3, 4, 127, 128, 129, 130, 131, 257, 400, MAX_W};
	static uint8_t rgb[MAX_W * 3];
	static char text[GM_FB_ROW_TEXT_MAX(MAX_W) + 1];
	FILE *log, *raw;
	size_t i;
	int failed = 0;

	if (argc != 3 || (log = fopen(argv[1], "w")) == NULL || (raw = fopen(argv[2], "wb")) == NULL) {
		fprintf(stderr, "usage: fb_row_test <log> <rgb>\n");
		return 2;
	}
	for (i = 0; i < sizeof(widths) / sizeof(widths[0]); i++) {
		const size_t w = widths[i];
		int y;

		fprintf(log, "glmark2-fb: [w] w=%zu %zux%d begin\n", w, w, ROWS);
		for (y = 0; y < ROWS; y++) {
			size_t len;

			make_row(y, w, rgb);
			memset(text, '#', sizeof(text));
			len = gm_fb_row_text(rgb, w, text);
			if (len != strlen(text) || len > 4u * w || text[GM_FB_ROW_TEXT_MAX(w)] != '#') {
				printf("FAIL w=%zu row %d: %zu characters\n", w, y, len);
				failed = 1;
			}
			if (y == ROWS - 1 && (len != 4u * w || text[0] == 'r')) {
				printf("FAIL w=%zu: a random row is not the raw form\n", w);
				failed = 1;
			}
			if (w == MAX_W && y == 0 && (text[0] != 'r' || len > 80u)) {
				printf("FAIL: a flat row takes %zu characters\n", len);
				failed = 1;
			}
			fprintf(log, "glmark2-fb: %d %04x %s\n", y, (unsigned int)crc16(rgb, 3u * w), text);
			fwrite(rgb, 1, 3u * w, raw);
		}
		fprintf(log, "glmark2-fb: end crc32 00000000\n");
	}
	if (fclose(log) != 0 || fclose(raw) != 0) {
		failed = 1;
	}
	return failed;
}
