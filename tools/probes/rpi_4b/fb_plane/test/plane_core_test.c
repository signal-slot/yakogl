/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * plane_core.c against a model of the firmware and the HVS, one run for each
 * way the board may answer: each must give its own verdict, and each must
 * leave no plane behind. The model is not evidence of what the board does.
 */
#include <errno.h>
#include <stdio.h>
#include <string.h>

#include "plane_core.h"

#define PERIOD  16667u
#define BLANK   700u  /* the counter steps, then the next frame starts */
#define TOP     900u  /* from the frame's start to the window's first line */
#define LINES   8900u /* the window's lines */
#define FB_PHYS 0x3e13b000u
#define STALE   0xc0c0c0c0u

enum how {
	SWAP,
	SWAP_QUEUES,
	SWAP_DROPS,     /* a call while one waits is ignored */
	SWAP_AT_ONCE,   /* no wait for the frame start */
	SWAP_NO_FETCH,  /* no word the HVS moves */
	SWAP_REWRITES,  /* the old list's pointer changes first */
	IN_PLACE,       /* one list, no word the HVS moves */
	IN_PLACE_FETCH,
	WAITS,
	SLOW,           /* a second a call */
	NOT_LISTED,     /* accepted, never in a list */
	REFUSES,
	SECOND_FORMAT,  /* accepted, but shown in the second format only */
	NO_ANSWER,
	FAILS_LATER,
	DEAD_COUNTER,
	MOVED,          /* a border added to the place */
	OTHER_PITCH,
	STAYS,          /* the removal is answered and not done */
	REMOVED_LATE,   /* the first removal fails */
	REMOVAL_FAILS,
	FB_LOST,        /* gone after the removal */
	FB_DROPPED,     /* gone while the plane is shown */
	FB_HIDDEN,      /* never in a list */
};

static const struct plane_cfg cfg = {
	.display = 2, .w = 800, .h = 600, .pitch = 4096, .x = 240, .y = 60,
	.phys = 0x00300000u, .console_phys = FB_PHYS, .hold_ms = 100,
};

#define NONE (-1)

static struct {
	enum how how;
	uint64_t t, latched; /* frame starts taken over so far */
	uint32_t active;     /* the list, of two */
	struct {
		int ptr;        /* the buffer its pointer names, or NONE */
		uint32_t fetch; /* what the HVS wrote last; kept over a reuse */
	} list[2];
	int shown, wait[64];
	uint32_t waiting, channel, calls, removals, bad_reads, bad_msgs, fills;
	uint32_t filled[PLANE_BUFS + 1];
	bool was_shown;
} m;

static uint32_t address(int k)
{
	return 0xc0000000u | (cfg.phys + (uint32_t)k * cfg.pitch * cfg.h);
}

static bool one_list(void)
{
	return m.how == IN_PLACE || m.how == IN_PLACE_FETCH;
}

static void take(int k)
{
	m.shown = k;
	m.was_shown |= k != NONE;
	if (!one_list()) {
		m.active ^= 1u;
	}
	m.list[m.active].ptr = k;
}

static void run_to_now(void)
{
	while (m.latched * PERIOD + BLANK <= m.t) {
		if (m.shown != NONE) { /* the frame before was read to its end */
			m.list[m.active].fetch = address(m.shown) + cfg.pitch * cfg.h;
		}
		m.latched++;
		if (m.waiting != 0u) {
			uint32_t n = m.how == SWAP_QUEUES ? 1u : m.waiting;
			int k = m.wait[n - 1u];

			m.waiting -= n;
			memmove(m.wait, m.wait + n, m.waiting * sizeof(m.wait[0]));
			take(k);
		}
	}
}

static uint32_t fetch_word(void)
{
	uint64_t in = (m.t + PERIOD - BLANK) % PERIOD;

	if (m.how == IN_PLACE || m.how == SWAP_NO_FETCH) {
		return STALE;
	}
	if (m.shown != NONE && in > TOP) {
		uint64_t line = (in - TOP) * cfg.h / LINES;

		m.list[m.active].fetch = address(m.shown) + (uint32_t)(line > cfg.h ? cfg.h : line) * cfg.pitch;
	}
	return m.list[m.active].fetch;
}

/* The list at 100 or 160: the framebuffer's entry, the plane's, the end. */
static uint32_t entry_word(uint32_t l, uint32_t w)
{
	const bool plane = m.list[l].ptr != NONE && m.how != NOT_LISTED;
	const bool fb = m.how != FB_HIDDEN && !(m.how == FB_LOST && m.was_shown && !plane) &&
			!(m.how == FB_DROPPED && plane);
	const uint32_t border = m.how == MOVED ? 48u : 0u;

	if (fb && w < 15u) { /* scaled: 15 words, the pointer at 6 */
		return w == 0u ? 0x4f007807u : w == 6u ? 0xc0000000u | FB_PHYS : w == 7u ? FB_PHYS + 5120u : w;
	}
	w -= fb ? 15u : 0u;
	if (!plane || w >= 8u) {
		return 0x80000000u;
	}
	switch (w) {
	case 0:
		return 0x4800f807u; /* valid, eight words, not scaled */
	case 1:
		return (cfg.y + border) << 16 | (cfg.x + border);
	case 3:
		return cfg.h << 16 | cfg.w;
	case 5:
		return address(m.list[l].ptr);
	case 6:
		return l == m.active ? fetch_word() : m.list[l].fetch;
	case 7:
		return m.how == OTHER_PITCH ? cfg.w * 4u : cfg.pitch;
	default:
		return STALE;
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
		return (off - 0x30u) / 4u == m.channel ? 100u + 60u * m.active : 0u;
	}
	if (off == 0x58u || off == 0x68u) {
		uint32_t f = m.how == DEAD_COUNTER ? 5u : (uint32_t)(m.t / PERIOD) & 0x3fu;

		return (off == 0x58u) != (m.channel < 2u) ? 0u : f << (m.channel == 0u ? 20 : 14);
	}
	if (off < 0x4000u) {
		return 0;
	}
	uint32_t at = (off - 0x4000u) / 4u;

	if (at == 0u) {
		return 0x80000000u;
	}
	return at < 100u || at >= 220u ? 0xb0b0b0b0u : entry_word(at >= 160u, (at - 100u) % 60u);
}

static int m_set(const uint32_t msg[PLANE_WORDS])
{
	const bool removal = msg[1] == 0u;
	const uint32_t vc = (msg[0] >> 16) & 0xffu;
	int k = NONE;

	m.t += m.how == SLOW ? 1000000u : 90u;
	run_to_now();
	if ((msg[0] & 0xffffu) != 0x0102u) {
		m.bad_msgs++;
	}
	if (removal) {
		m.removals++;
		for (uint32_t i = 1; i < PLANE_WORDS; i++) {
			m.bad_msgs += msg[i] != 0u;
		}
		if (m.how == REMOVAL_FAILS || (m.how == REMOVED_LATE && m.removals == 1u)) {
			return -EIO;
		}
		if (m.how == STAYS) {
			return 0;
		}
	} else {
		m.calls++;
		k = (int)((msg[10] - address(0)) / (cfg.pitch * cfg.h));
		if (k < 0 || k >= (int)PLANE_BUFS || msg[10] != address(k)) {
			m.bad_msgs++;
			return -EIO;
		}
	}
	if (m.how == NO_ANSWER) { /* and yet it was taken */
		m.wait[m.waiting++] = k;
		return -ETIMEDOUT;
	}
	if (m.how == REFUSES || (m.how == FAILS_LATER && !removal && m.calls > 9u)) {
		return -EIO;
	}
	if (m.how == SECOND_FORMAT && !removal && vc != 44u) {
		return 0;
	}
	if (m.how == SWAP_AT_ONCE) {
		take(k);
		return 0;
	}
	if (m.how == SWAP_DROPS && m.waiting != 0u) {
		return 0;
	}
	m.wait[m.waiting++] = k;
	if (one_list() || m.how == SWAP_REWRITES) {
		m.list[m.active].ptr = k;
	}
	if (m.how == WAITS) {
		m.t = m.latched * PERIOD + BLANK;
		run_to_now();
	}
	return 0;
}

static void m_fill(uint32_t which, uint32_t colour)
{
	m.fills++;
	m.filled[which] = colour;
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

static const struct plane_ops model = { m_fill, m_set, m_rd, m_now, m_wait };
static unsigned int checks, failed;

static void check(const char *what, bool ok)
{
	checks++;
	if (!ok) {
		failed++;
		fprintf(stderr, "FAIL: %s\n", what);
	}
}

static struct plane_result run(const char *name, enum how how, uint32_t channel)
{
	struct plane_result r;
	char what[128];

	memset(&m, 0, sizeof(m));
	m.how = how;
	m.channel = channel;
	m.shown = m.list[0].ptr = m.list[1].ptr = NONE;
	m.list[0].fetch = m.list[1].fetch = STALE;
	plane_measure(&model, &cfg, &r);
	plane_verdict(&r);
	snprintf(what, sizeof(what), "%s: every read inside the block, every message whole", name);
	check(what, m.bad_reads == 0u && m.bad_msgs == 0u);
	snprintf(what, sizeof(what), "%s: a removal is sent", name);
	check(what, m.removals != 0u);
	snprintf(what, sizeof(what), "%s: no plane is left", name);
	check(what, how == STAYS || how == REMOVAL_FAILS || (m.shown == NONE && m.waiting == 0u));
	snprintf(what, sizeof(what), "%s: the run ends inside the watchdog's time", name);
	check(what, m.t < 60000000u);
	return r;
}

int main(void)
{
	/* the message, by hand from the layout README.md gives */
	static const uint32_t want[PLANE_WORDS] = {
		0x01310102u, 0x02580320u, 0x00001000u, 0, 0, 0x03200000u, 0x02580000u, 0x003c00f0u,
		0x02580320u, 0x000001ffu, 0xc07b0000u, 0, 0, 0, 0,
	};
	uint32_t msg[PLANE_WORDS];
	struct plane_result r;

	plane_message(&cfg, 0, 2, msg);
	check("the message for buffer 2", memcmp(msg, want, sizeof(want)) == 0);
	plane_message(&cfg, 1, 0, msg);
	check("the second format is XRGB8888", ((msg[0] >> 16) & 0xffu) == 44u);

	r = run("swap", SWAP, 1);
	check("swap: five fills, five colours", m.fills == 5u);
	for (int a = 0; a < 5; a++) {
		for (int b = a + 1; b < 5; b++) {
			check("the colours differ", m.filled[a] != m.filled[b]);
		}
	}
	check("swap: accepted in the first format", r.asked == PLANE_ACCEPTED && r.format == 0u);
	check("swap: fetched from the buffers", r.scan == PLANE_SCAN_FETCHED && r.channel == 1u);
	check("swap: placed as asked", r.placed && r.as_asked);
	check("swap: read by the active list", r.row == PLANE_ROW_LIST);
	check("swap: taken at a frame step",
	      r.taken == PLANE_TAKEN_AT_STEP && r.taken_max_us <= PERIOD + BLANK + 200u);
	check("swap: the period", r.period_us > PERIOD - 20u && r.period_us < PERIOD + 20u);
	check("swap: a later call replaces", r.later == PLANE_LATER_REPLACES);
	check("swap: the framebuffer stays and comes back",
	      r.around == PLANE_AROUND_KEPT && r.console == PLANE_CONSOLE_BACK);
	check("swap: the call's time", r.call_max_us >= 90u && r.call_max_us < 200u);
	check("swap: answered", plane_answered(&r));

	for (uint32_t ch = 0; ch < 3u; ch += 2u) {
		r = run("another channel", SWAP, ch);
		check("another channel", r.row == PLANE_ROW_LIST && r.channel == ch && r.later == PLANE_LATER_REPLACES);
	}

	r = run("queue", SWAP_QUEUES, 1);
	check("queue: said", r.row == PLANE_ROW_LIST && r.later == PLANE_LATER_QUEUES);
	r = run("drops", SWAP_DROPS, 1);
	check("the last call ignored: lost", r.row == PLANE_ROW_LIST && r.later == PLANE_LATER_LOST);
	r = run("at once", SWAP_AT_ONCE, 1);
	check("taken in the call: off the frame step", r.taken == PLANE_TAKEN_OFF_STEP);
	check("taken in the call: nothing left to replace", r.later == PLANE_LATER_AT_ONCE && plane_answered(&r));

	r = run("no fetch word", SWAP_NO_FETCH, 1);
	check("no fetch word: listed, not proved fetched", r.scan == PLANE_SCAN_LISTED);
	check("no fetch word: timed by the list", r.row == PLANE_ROW_LIST && r.later == PLANE_LATER_REPLACES);

	r = run("old list rewritten", SWAP_REWRITES, 1);
	check("the old list rewritten: read by the fetch address", r.row == PLANE_ROW_FETCH);
	r = run("in place", IN_PLACE, 1);
	check("pointer in place, no fetch word: unproved",
	      r.row == PLANE_ROW_UNPROVED && r.later == PLANE_LATER_UNTESTED && r.taken_max_us == 0u);
	check("pointer in place: not readable is an answer", plane_answered(&r));
	r = run("in place, fetch", IN_PLACE_FETCH, 1);
	check("in place with a fetch address: read by it",
	      r.row == PLANE_ROW_FETCH && r.taken == PLANE_TAKEN_AT_STEP && r.later == PLANE_LATER_REPLACES);

	r = run("waits", WAITS, 1);
	check("a call that waits is said", r.later == PLANE_LATER_BLOCKS && r.call_max_us > PERIOD / 2u);
	check("a call that waits hides the step", r.taken == PLANE_TAKEN_UNKNOWN);
	r = run("slow", SLOW, 1);
	check("a call of a second: read, but stopped in time, no answer",
	      r.row == PLANE_ROW_LIST && r.failed == 1u && !plane_answered(&r));

	r = run("not listed", NOT_LISTED, 1);
	check("accepted, in no list: not seen, both formats tried",
	      r.asked == PLANE_ACCEPTED && r.scan == PLANE_SCAN_NOT_SEEN && m.calls == 6u);
	check("accepted, in no list: an answer, and no word on the console",
	      plane_answered(&r) && r.console == PLANE_CONSOLE_UNKNOWN && r.row == PLANE_ROW_UNTESTED);
	r = run("refuses", REFUSES, 1);
	check("refused in both formats: an answer", r.asked == PLANE_REFUSED && m.calls == 2u && plane_answered(&r));
	r = run("second format", SECOND_FORMAT, 1);
	check("the second format is used when the first is not seen", r.format == 1u && r.scan == PLANE_SCAN_FETCHED);
	r = run("no answer", NO_ANSWER, 1);
	check("no answer is no refusal", r.asked == PLANE_NO_ANSWER && m.calls == 1u && !plane_answered(&r));
	r = run("fails later", FAILS_LATER, 1);
	check("a later call that fails: no answer", r.failed == 1u && !plane_answered(&r));
	r = run("dead counter", DEAD_COUNTER, 1);
	check("no frame counter: unproved, nothing timed",
	      r.row == PLANE_ROW_UNPROVED && r.period_us == 0u && r.taken == PLANE_TAKEN_UNKNOWN);

	r = run("moved", MOVED, 1);
	check("a border is added: changed", r.placed && !r.as_asked && r.x == 288u && r.y == 108u && r.pitch == 4096u);
	r = run("other pitch", OTHER_PITCH, 1);
	check("the pitch is not ours: changed", r.placed && !r.as_asked && r.pitch == 3200u);

	r = run("stays", STAYS, 1);
	check("the plane stays: covered, after three tries", r.console == PLANE_CONSOLE_COVERED && m.removals == 3u);
	r = run("removed late", REMOVED_LATE, 1);
	check("a removal that fails is tried again", r.console == PLANE_CONSOLE_BACK && m.removals == 2u);
	r = run("removal fails", REMOVAL_FAILS, 1);
	check("no removal answered: no answer", !r.removed && !plane_answered(&r));
	r = run("framebuffer lost", FB_LOST, 1);
	check("the framebuffer does not come back", r.console == PLANE_CONSOLE_LOST && plane_answered(&r));
	r = run("framebuffer dropped", FB_DROPPED, 1);
	check("the framebuffer goes under the plane and comes back",
	      r.around == PLANE_AROUND_DROPPED && r.console == PLANE_CONSOLE_BACK);
	r = run("framebuffer hidden", FB_HIDDEN, 1);
	check("a framebuffer in no list: no word on it",
	      r.around == PLANE_AROUND_UNKNOWN && r.console == PLANE_CONSOLE_UNKNOWN && !plane_answered(&r));

	fprintf(stderr, "plane_core: %u checks, %u failed\n", checks, failed);
	return failed != 0u;
}
