/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * frame_series_test.c: the per-frame series (src/gm_frame_series.h) on the
 * host: an empty scene, a few frames, a full store, more frames than the
 * store holds, the saturation and short buffers. Exit 1 on a difference.
 */
#include <stdio.h>
#include <string.h>

#include "gm_frame_series.h"

static int s_failed;
static struct gm_frame_series s;

static void expect(const char *what, int ok)
{
	if (!ok) {
		printf("FAIL %s\n", what);
		s_failed = 1;
	}
}

static void expect_text(const char *what, const char *got, const char *want)
{
	if (strcmp(got, want) != 0) {
		printf("FAIL %s: got '%s', want '%s'\n", what, got, want);
		s_failed = 1;
	}
}

/* Every line of the store in turn: each starts where the one before ended and
 * its values are those of frame_of(). Returns the lines; *frames the entries. */
static uint32_t walk(uint32_t *frames)
{
	char line[GM_FRAME_SERIES_LINE], want[GM_FRAME_SERIES_LINE];
	uint32_t at = 0u, k, lines = 0u;

	while ((k = gm_frame_series_line(line, sizeof(line), "x", &s, at)) != 0u) {
		int n = snprintf(want, sizeof(want), "glmark2-series: x: @%u:", (unsigned)at);

		for (uint32_t i = at; i < at + k; i++) {
			n += snprintf(want + n, sizeof(want) - (size_t)n, " %u/%u/%u",
				      (unsigned)(10000u + i), (unsigned)i, (unsigned)(2u * i));
		}
		expect_text("a line of the walk", line, want);
		at += k;
		lines++;
	}
	*frames = at;
	return lines;
}

static void frame_of(uint32_t i)
{
	gm_frame_series_add(&s, 10000u + i, i, 2u * i);
}

int main(void)
{
	char line[GM_FRAME_SERIES_LINE];
	uint32_t frames = 0u;

	/* an empty scene: the first line only */
	gm_frame_series_reset(&s);
	expect("empty: head", gm_frame_series_head(line, sizeof(line), "[clear] <default>", &s) == 0);
	expect_text("empty: head", line,
		    "glmark2-series: [clear] <default>: intervals 0 stored 0 left out 0 "
		    "(us: interval/wait/busy)");
	expect("empty: no values line",
	       gm_frame_series_line(line, sizeof(line), "x", &s, 0u) == 0u);

	/* ten frames: a line of eight, then one of two; an arm's name */
	for (uint32_t i = 0; i < 10u; i++) {
		frame_of(i);
	}
	expect("ten: first line",
	       gm_frame_series_line(line, sizeof(line), "arm=on [terrain] <default>", &s, 0u) == 8u);
	expect_text("ten: first line", line,
		    "glmark2-series: arm=on [terrain] <default>: @0: 10000/0/0 10001/1/2 10002/2/4 "
		    "10003/3/6 10004/4/8 10005/5/10 10006/6/12 10007/7/14");
	expect("ten: second line", gm_frame_series_line(line, sizeof(line), "x", &s, 8u) == 2u);
	expect_text("ten: second line", line, "glmark2-series: x: @8: 10008/8/16 10009/9/18");
	expect("ten: past the end", gm_frame_series_line(line, sizeof(line), "x", &s, 10u) == 0u);

	/* a full store: all stored, none left out */
	gm_frame_series_reset(&s);
	for (uint32_t i = 0; i < GM_FRAME_SERIES_FRAMES; i++) {
		frame_of(i);
	}
	expect("full: counts", s.stored == GM_FRAME_SERIES_FRAMES && s.left_out == 0u);
	expect("full: lines",
	       walk(&frames) == GM_FRAME_SERIES_FRAMES / GM_FRAME_SERIES_PER_LINE &&
		       frames == GM_FRAME_SERIES_FRAMES);

	/* more frames than the store holds: the first ones stay, the rest are
	 * counted */
	for (uint32_t i = 0; i < 5u; i++) {
		frame_of(GM_FRAME_SERIES_FRAMES + i);
	}
	expect("over: counts", s.stored == GM_FRAME_SERIES_FRAMES && s.left_out == 5u);
	walk(&frames);
	expect("over: entries", frames == GM_FRAME_SERIES_FRAMES);
	expect("over: head", gm_frame_series_head(line, sizeof(line), "x", &s) == 0);
	char want[GM_FRAME_SERIES_LINE];
	snprintf(want, sizeof(want),
		 "glmark2-series: x: intervals %u stored %u left out 5 (us: interval/wait/busy)",
		 (unsigned)(GM_FRAME_SERIES_FRAMES + 5u), (unsigned)GM_FRAME_SERIES_FRAMES);
	expect_text("over: head", line, want);

	/* a reset empties it; values past 32 bits saturate, and eight of the
	 * widest fit a line under a long name */
	gm_frame_series_reset(&s);
	expect("reset", s.stored == 0u && s.left_out == 0u);
	for (uint32_t i = 0; i < GM_FRAME_SERIES_PER_LINE; i++) {
		gm_frame_series_add(&s, 1ull << 32, UINT32_MAX, UINT64_MAX);
	}
	char name[301];
	memset(name, 'n', sizeof(name) - 1u);
	name[sizeof(name) - 1u] = '\0';
	expect("widest: a whole line",
	       gm_frame_series_line(line, sizeof(line), name, &s, 0u) == GM_FRAME_SERIES_PER_LINE);
	expect("widest: saturated", s.f[0].interval == UINT32_MAX && s.f[0].wait == UINT32_MAX &&
					    s.f[0].busy == UINT32_MAX);

	/* short buffers: whole entries only; none; no head */
	gm_frame_series_reset(&s);
	frame_of(0u);
	frame_of(1u);
	expect("short: one entry", gm_frame_series_line(line, 35u, "x", &s, 0u) == 1u);
	expect_text("short: one entry", line, "glmark2-series: x: @0: 10000/0/0");
	expect("short: no entry", gm_frame_series_line(line, 25u, "x", &s, 0u) == 0u);
	expect("short: no prefix", gm_frame_series_line(line, 10u, "x", &s, 0u) == 0u);
	expect("short: no head", gm_frame_series_head(line, 10u, "x", &s) == -1);

	printf("frame_series_test: %s\n", s_failed ? "FAILED" : "ok");
	return s_failed;
}
