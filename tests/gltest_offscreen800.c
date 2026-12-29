/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* gl_test case 266 (offscreen800): the host check of its reference and its
 * compare. The case needs a GPU that renders, which no host build has, so the
 * GL half runs on a board; this runs the other half, the part that decides
 * pass or fail, on the real functions of gl_test_offscreen800.inc:
 *
 *  - a picture made pixel by pixel from the reference passes, bit exact,
 *    with the compared regions all present and the uncompared pixels a small
 *    part of the picture;
 *  - the same picture with every channel 3 off passes (the tolerance), with
 *    one channel of one pixel 4 off it fails with that one pixel counted;
 *  - known pixels of the scene read what the scene says (the corner is the
 *    mask, the centre the clear colour, a texel of the textured triangle, the
 *    colour triangle's red corner), and a swapped texture or a picture of
 *    zeros fails;
 *  - the pixels the reference leaves out are the ones within reach of an
 *    edge: a picture of the right pixels with garbage in them still passes.
 *
 * It includes gl_test.c itself, as the GC7000 arm and as the PowerVR arm
 * (OFFSCREEN800_ARM below); no GL entry point is called, so the link ignores
 * them. The rows that run it are in driver/tools/pvrlab/check.rows:
 *   mkdir -p build && cc -std=gnu11 -Wall -Wextra -Werror -DGL_TEST_USER=1 -DYAKOGL_GPU_VIVANTE=1 \
 *     -Iinclude -Isrc -Isrc/osal -Idriver/tools/pvrlab -Idriver/src -Idriver/src/vivante \
 *     tests/gltest_offscreen800.c -o build/gltest_offscreen800 -no-pie -Wl,--unresolved-symbols=ignore-all \
 *     && build/gltest_offscreen800
 */
#include "../driver/tools/pvrlab/gl_test.c"

static struct yakogl_backend fake;
const struct yakogl_backend *g_backend = &fake;

static unsigned run, failed;

static void expect(const char *what, uint32_t got, uint32_t want)
{
	run++;
	if (got != want)
		failed++;
	printf("%-58s got %u want %u %s\n", what, (unsigned)got, (unsigned)want, got == want ? "ok" : "FAIL");
}

static struct o8_scene sc;
static uint32_t pic[O8_W * O8_BAND];

/* compare the whole picture the reference makes, `edit` applied to each
 * compared pixel's word and `junk` put in the pixels the reference leaves out */
static struct o8_stat whole(uint32_t add, uint32_t only_x, uint32_t only_y, uint32_t junk, int zeros, int swap_tex)
{
	struct o8_stat st;

	memset(&st, 0, sizeof(st));
	for (uint32_t y0 = 0; y0 < O8_H; y0 += O8_BAND) {
		for (uint32_t y = 0; y < O8_BAND; y++)
			for (uint32_t x = 0; x < O8_W; x++) {
				uint32_t want = 0, w;
				const int reg = o8_ref(&sc, x, y0 + y, &want);

				if (!reg) {
					w = junk;
				} else {
					w = want;
					if (swap_tex && reg == O8_TEX)
						w = 0xff0000ffu; /* red where a texel colour is */
					if (add && (only_x == O8_W || (x == only_x && y0 + y == only_y)))
						w = (w & ~0xffu) | (((w & 0xffu) + add) > 255u ? (w & 0xffu) - add : (w & 0xffu) + add);
				}
				pic[y * O8_W + x] = zeros ? 0 : w;
			}
		o8_compare(&sc, y0, O8_BAND, pic, &st);
	}
	return st;
}

static uint32_t at(uint32_t x, uint32_t y, int *reg)
{
	uint32_t w = 0;

	*reg = o8_ref(&sc, x, y, &w);
	return w;
}

int main(void)
{
	struct o8_stat st;
	uint32_t total = O8_W * O8_H, sum;
	int reg;

	o8_scene_init(&sc);

	st = whole(0, 0, 0, 0, 0, 0);
	expect("exact picture: pixels off", st.bad, 0);
	expect("exact picture: worst difference", st.maxdiff, 0);
	expect("clear, texture, colour and mask all compared",
	       st.region[O8_CLEAR] && st.region[O8_TEX] && st.region[O8_COL] && st.region[O8_BLACK], 1);
	sum = st.region[0] + st.region[O8_CLEAR] + st.region[O8_TEX] + st.region[O8_COL] + st.region[O8_BLACK];
	expect("every pixel is in exactly one count", sum, total);
	expect("not compared: at most the case's share", st.region[0] * 100u <= total * O8_DC_MAX, 1);
	expect("not compared: some (the edges exist)", st.region[0] > 0, 1);
	expect("texture region is a real part of the picture", st.region[O8_TEX] > total / 50u, 1);
	expect("colour region is a real part of the picture", st.region[O8_COL] > total / 50u, 1);

	st = whole(3, O8_W, 0, 0, 0, 0);
	expect("every pixel 3 off in red: within tolerance", st.bad, 0);
	expect("every pixel 3 off in red: worst difference", st.maxdiff, 3);
	st = whole(4, 400, 400, 0, 0, 0);
	expect("one pixel 4 off: that pixel fails", st.bad, 1);
	st = whole(0, 0, 0, 0xdeadbeefu, 0, 0);
	expect("garbage in the not-compared pixels: still passes", st.bad, 0);
	st = whole(0, 0, 0, 0, 1, 0);
	expect("a picture of zeros fails", st.bad > total / 2u, 1);
	st = whole(0, 0, 0, 0, 0, 1);
	expect("a wrong texture fails", st.bad > 1000u, 1);

	expect("corner (0,0) is the mask", at(0, 0, &reg) == 0xff000000u ? (uint32_t)reg : 0u, O8_BLACK);
	expect("(799,799) is the mask", at(799, 799, &reg) == 0xff000000u ? (uint32_t)reg : 0u, O8_BLACK);
	expect("centre (400,400) is the clear colour", at(400, 400, &reg), 32u | 64u << 8 | 128u << 16 | 0xff000000u);
	expect("centre is in the clear region", (uint32_t)reg, O8_CLEAR);
	expect("(200,300) is a texel of the texture", (uint32_t)(at(200, 300, &reg) & 0xff000000u) == 0xff000000u ? (uint32_t)reg : 0u, O8_TEX);
	expect("(432,246) is the colour triangle, mostly red", (at(432, 246, &reg) & 0xffu) > 200u ? (uint32_t)reg : 0u, O8_COL);
	expect("a pixel on the triangle's edge is not compared", (at(250, 250, &reg), (uint32_t)reg), 0);
	expect("a pixel on the mask's edge is not compared", (at(400, 400 + 392, &reg), (uint32_t)reg), 0);
	expect("just inside the mask's edge is the clear colour", (at(400, 400 + 380, &reg), (uint32_t)reg), O8_CLEAR);
	expect("just outside the mask's edge is the mask", (at(400, 400 + 395, &reg), (uint32_t)reg), O8_BLACK);

	printf("gltest_offscreen800: %u checks run (planned %u), %u failed\n", run, run, failed);
	return failed != 0;
}
