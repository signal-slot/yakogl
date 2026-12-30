/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * pan_core.c against a model of the firmware and the HVS, one run for each
 * way the board may answer: each must give its own verdict. The model is not
 * evidence of what the board does.
 */
#include <errno.h>
#include <stdio.h>
#include <string.h>

#include "pan_core.h"

#define PERIOD 16667u
#define BLANK  700u /* the counter steps, then the next frame starts */
#define PHYS   0x3c100000u

enum how {
	SWAP,
	SWAP_QUEUES,
	SWAP_DROPS,      /* a pan while one waits is ignored */
	SWAP_AT_ONCE,    /* no wait for the frame start */
	SWAP_LATE_FETCH, /* a fetch word that moves, but only long after a pan */
	SWAP_REWRITES,   /* the old list's pointer changes first */
	IN_PLACE,
	IN_PLACE_FETCH,
	WAITS,
	DEAF,
	DEAD_COUNTER,
	PAN_FAILS,
	NO_ANSWER,
};

static struct {
	enum how how;
	uint32_t grant; /* screens granted at most */
	uint32_t channel, pitch, h;
	uint64_t t, latched; /* frame starts taken over so far */
	uint64_t panned;
	uint32_t list, shown, wait[64], waiting;
	uint32_t ptr[2]; /* the two lists' pointer rows */
	uint32_t bad_reads;
} m;

static void run_to_now(void)
{
	while (m.latched * PERIOD + BLANK <= m.t) {
		m.latched++;
		if (m.waiting != 0u) {
			uint32_t take = m.how == SWAP_QUEUES ? 0u : m.waiting - 1u;

			m.shown = m.wait[take];
			m.waiting -= take + 1u;
			memmove(m.wait, m.wait + take + 1u, m.waiting * sizeof(m.wait[0]));
			if (m.how != IN_PLACE && m.how != IN_PLACE_FETCH) {
				m.list ^= 1u;
				m.ptr[m.list] = m.shown;
			}
		}
	}
}

static uint32_t m_rd(uint32_t off)
{
	m.t++;
	run_to_now();
	if (off >= 0x8000u || off % 4u) {
		m.bad_reads++;
		return 0;
	}
	if (off >= 0x30u && off < 0x3cu) {
		return (off - 0x30u) / 4u == m.channel ? 100u + 40u * m.list : 0u;
	}
	if (off == 0x58u || off == 0x68u) {
		uint32_t f = m.how == DEAD_COUNTER ? 5u : (uint32_t)(m.t / PERIOD) & 0x3fu;

		if ((off == 0x58u) != (m.channel < 2u)) {
			return 0;
		}
		return f << (m.channel == 0u ? 20 : 14);
	}
	if (off < 0x4000u) {
		return 0;
	}
	uint32_t at = (off - 0x4000u) / 4u, l = at >= 140u, w = at - (l ? 140u : 100u);

	if (at == 0u) {
		return 0x80000000u;
	}
	if (at < 100u || at >= 180u) {
		return 0xb0b0b0b0u;
	}
	switch (w) {
	case 0:
		return 0x48000007u; /* valid, eight words */
	case 5:
		return m.how == DEAF ? 0xc0000000u | PHYS : 0xc0000000u | (PHYS + m.ptr[l] * m.pitch);
	case 6: {
		uint64_t in = (m.t + PERIOD - BLANK) % PERIOD;

		if (m.how != IN_PLACE_FETCH &&
		    (m.how != SWAP_LATE_FETCH || m.t - m.panned < 9u * PERIOD)) {
			return 0xc0c0c0c0u;
		}
		in = in > PERIOD - BLANK ? PERIOD - BLANK : in;
		return PHYS + m.shown * m.pitch + (uint32_t)(in * m.pitch * m.h / (PERIOD - BLANK));
	}
	case 8:
		return 0x80000000u;
	default:
		return w;
	}
}

static int m_pan(uint32_t y)
{
	m.t += 90u;
	run_to_now();
	if (m.how == PAN_FAILS && y != 0u) {
		return -EIO;
	}
	m.panned = m.t;
	if (m.how == SWAP_AT_ONCE) {
		m.shown = y;
		m.list ^= 1u;
		m.ptr[m.list] = y;
		return 0;
	}
	if (m.how == SWAP_DROPS && m.waiting != 0u) {
		return 0;
	}
	m.wait[m.waiting++] = y;
	if (m.how == IN_PLACE || m.how == IN_PLACE_FETCH || m.how == SWAP_REWRITES) {
		m.ptr[m.list] = y;
	}
	if (m.how == WAITS) {
		m.t = m.latched * PERIOD + BLANK;
		run_to_now();
	}
	return 0;
}

static int m_alloc(uint32_t w, uint32_t h, uint32_t virt_h, struct pan_fb *fb, uint32_t got[4])
{
	got[0] = got[2] = w;
	got[1] = got[3] = h;
	if (m.how == NO_ANSWER && virt_h == 4u * h) {
		return -ETIMEDOUT;
	}
	if (virt_h > m.grant * h) {
		return -ERANGE;
	}
	m.pitch = w * 4u;
	m.h = h;
	*fb = (struct pan_fb){ .phys = PHYS, .pitch = m.pitch, .size = m.pitch * virt_h };
	return 0;
}

static uint32_t fills, seen_colours[4];

static void m_fill(uint32_t y, uint32_t rows, uint32_t w, uint32_t colour)
{
	(void)y, (void)rows, (void)w;
	seen_colours[fills++ % 4u] = colour;
}

static uint64_t m_now(void)
{
	return ++m.t;
}

static void m_wait(uint32_t us)
{
	m.t += us;
	run_to_now();
}

static const struct pan_ops model = { m_alloc, m_fill, m_pan, m_rd, m_now, m_wait };
static unsigned int checks, failed;

static void check(const char *what, bool ok)
{
	checks++;
	if (!ok) {
		failed++;
		fprintf(stderr, "FAIL: %s\n", what);
	}
}

static struct pan_result run(enum how how, uint32_t grant, uint32_t channel, uint32_t w, uint32_t h)
{
	struct pan_result r;

	memset(&m, 0, sizeof(m));
	fills = 0;
	m.how = how;
	m.grant = grant;
	m.channel = channel;
	pan_measure(&model, w, h, 100, &r);
	pan_verdict(&r, 1);
	check("reads stay inside the HVS block", m.bad_reads == 0u);
	return r;
}

int main(void)
{
	struct pan_result r = run(SWAP, 4, 1, 1280, 720);

	check("swap: four screens, one fill each", r.screens == 4u && fills == 4u);
	for (int i = 0; i < 6; i++) {
		static const int a[] = { 0, 0, 0, 1, 1, 2 }, b[] = { 1, 2, 3, 2, 3, 3 };

		check("the colours differ", seen_colours[a[i]] != seen_colours[b[i]]);
	}
	check("swap: read by the active list, on channel 1", r.row == PAN_ROW_LIST && r.channel == 1u);
	check("swap: taken at a frame step", r.taken == PAN_TAKEN_AT_STEP && r.taken_max_us <= PERIOD + BLANK + 200u);
	check("swap: the period", r.period_us > PERIOD - 20u && r.period_us < PERIOD + 20u);
	check("swap: a later pan replaces", r.later == PAN_LATER_REPLACES);
	check("swap: answered", pan_answered(&r));

	for (uint32_t ch = 0; ch < 3u; ch += 2u) {
		r = run(SWAP, 4, ch, 1920, 1080);
		check("another channel and size", r.row == PAN_ROW_LIST && r.channel == ch && r.screens == 4u);
		check("another channel: the period", r.period_us > PERIOD - 20u && r.period_us < PERIOD + 20u);
	}

	r = run(SWAP_QUEUES, 4, 1, 1280, 720);
	check("queue: said", r.row == PAN_ROW_LIST && r.later == PAN_LATER_QUEUES);

	r = run(IN_PLACE, 4, 1, 1280, 720);
	check("pointer in place, no fetch address: unproved", r.row == PAN_ROW_UNPROVED);
	check("pointer in place: no word on a later pan", r.later == PAN_LATER_UNTESTED);
	check("pointer in place: no word on when", r.taken == PAN_TAKEN_UNKNOWN && r.taken_max_us == 0u);
	check("pointer in place: not readable is an answer", pan_answered(&r));

	r = run(SWAP_REWRITES, 4, 1, 1280, 720);
	check("the old list rewritten before the swap: unproved",
	      r.row == PAN_ROW_UNPROVED && r.later == PAN_LATER_UNTESTED && r.taken_max_us == 0u);

	r = run(SWAP_LATE_FETCH, 4, 1, 1280, 720);
	check("a fetch word that lags: the list, with its own times",
	      r.row == PAN_ROW_LIST && r.taken == PAN_TAKEN_AT_STEP && r.taken_max_us <= PERIOD + BLANK + 200u);
	check("a fetch word that lags: a later pan replaces", r.later == PAN_LATER_REPLACES);

	r = run(SWAP_DROPS, 4, 1, 1280, 720);
	check("the last pan ignored: lost", r.row == PAN_ROW_LIST && r.later == PAN_LATER_LOST);

	r = run(SWAP_AT_ONCE, 4, 1, 1280, 720);
	check("taken in the call: off the frame step", r.row == PAN_ROW_LIST && r.taken == PAN_TAKEN_OFF_STEP);
	check("taken in the call: nothing left to replace", r.later == PAN_LATER_AT_ONCE && pan_answered(&r));

	r = run(IN_PLACE_FETCH, 4, 1, 1280, 720);
	check("fetch address: read by it", r.row == PAN_ROW_FETCH && r.taken == PAN_TAKEN_AT_STEP);
	check("fetch address: a later pan replaces", r.later == PAN_LATER_REPLACES);

	r = run(WAITS, 4, 1, 1280, 720);
	check("a call that waits is said", r.later == PAN_LATER_BLOCKS && r.call_max_us > PERIOD / 2u);
	check("a call that waits hides the step", r.taken == PAN_TAKEN_UNKNOWN);

	r = run(DEAF, 4, 1, 1280, 720);
	check("no word follows: not readable, which is an answer", r.row == PAN_ROW_NO && pan_answered(&r));

	r = run(DEAD_COUNTER, 4, 1, 1280, 720);
	check("no frame counter: unproved", r.row == PAN_ROW_UNPROVED && r.period_us == 0u);
	check("no frame counter: nothing timed", r.later == PAN_LATER_UNTESTED && r.taken == PAN_TAKEN_UNKNOWN);

	r = run(PAN_FAILS, 4, 1, 1280, 720);
	check("a pan the firmware refuses: no answer", r.failed != 0u && !pan_answered(&r));

	r = run(NO_ANSWER, 4, 1, 1280, 720);
	check("a request without an answer is no refusal", r.screens == 3u && r.no_answer == 1u && !pan_answered(&r));

	r = run(SWAP, 3, 1, 1280, 720);
	check("three screens granted: measured with three", r.screens == 3u && r.row == PAN_ROW_LIST);
	r = run(SWAP, 2, 1, 1280, 720);
	check("two screens: no third to tell a queue by", r.screens == 2u && r.later == PAN_LATER_UNTESTED);
	r = run(SWAP, 1, 1, 1280, 720);
	check("one screen: the grant is the answer", r.screens == 1u && r.row == PAN_ROW_UNTESTED && pan_answered(&r));
	r = run(SWAP, 0, 1, 1280, 720);
	check("no framebuffer: no answer", r.screens == 0u && !pan_answered(&r));

	fprintf(stderr, "pan_core: %u checks, %u failed\n", checks, failed);
	return failed != 0u;
}
