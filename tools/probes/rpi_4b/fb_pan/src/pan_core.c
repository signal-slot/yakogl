/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * fb_pan's measurement (pan_core.h).
 *
 * The HVS facts are Linux v6.17's (cited, not transcribed),
 * drivers/gpu/drm/vc4/vc4_regs.h for the BCM2711 (its SCALER5_ names): the
 * active list's first word per channel (DISPLACTx, 0x30), the channel's mode
 * and line (DISPSTATx, 0x48 + 0x10 x), the 6-bit frame counters (in DISPSTAT1
 * and DISPSTAT2), the list memory (0x4000, to the end of the 0x8000 block),
 * and a list entry's END bit and length (CTL0). vc4_plane.c writes an entry's
 * pixel pointer and after it a context word "written by the HVS". Which word
 * of the firmware's entry is which is not assumed: it is found by panning.
 */
#include "pan_core.h"

#ifdef __ZEPHYR__
#include <zephyr/sys/printk.h>
#define P printk
#else
#include <stdio.h>
#define P printf
#endif
#include <string.h>

#define CHANNELS   3u
#define DISPLACT(c) (0x30u + 4u * (c))
#define DISPSTAT(c) (0x48u + 0x10u * (c))
#define DLIST      0x4000u
#define DLIST_WORDS 4096u
#define CTL0_END   0x80000000u
#define CTL0_LEN(w) (((w) >> 24) & 0x3fu)
#define BUS_MASK   0x3fffffffu /* the VC's alias bits off: the ARM address */

#define WORDS      128u /* words of an active list looked at */
#define SETTLE_US  200000u
#define STEP_TIMEOUT_US 100000u
#define TIMED_PANS 24u
#define BURSTS     8u
#define RATE_PANS  48u

/* Green, magenta, white, grey: the same picture in either pixel order. */
static const struct {
	uint32_t px;
	const char *name;
} colour[PAN_SCREENS] = {
	{ 0xff00ff00u, "green" }, { 0xffff00ffu, "magenta" }, { 0xffffffffu, "white" }, { 0xff606060u, "grey" },
};

static struct {
	const struct pan_ops *o;
	struct pan_result *r;
	uint32_t screen_bytes;
	uint32_t ch, ptr, fetch; /* words from the active list's first one */
	bool have_ptr, have_fetch;
	uint32_t cur; /* the screen panned to last */
} s;

static uint32_t head(uint32_t ch)
{
	return s.o->rd(DISPLACT(ch)) & (DLIST_WORDS - 1u);
}

static uint32_t list_word(uint32_t at)
{
	return s.o->rd(DLIST + 4u * (at & (DLIST_WORDS - 1u)));
}

static uint32_t frames(uint32_t ch)
{
	switch (ch) {
	case 0:
		return (s.o->rd(DISPSTAT(1)) >> 20) & 0x3fu;
	case 1:
		return (s.o->rd(DISPSTAT(1)) >> 14) & 0x3fu;
	default:
		return (s.o->rd(DISPSTAT(2)) >> 14) & 0x3fu;
	}
}

/* The screen whose first pixel `word` points at, or -1. */
static int screen_at(uint32_t word)
{
	uint32_t d = (word & BUS_MASK) - s.r->fb.phys;

	return d % s.screen_bytes == 0u && d / s.screen_bytes < s.r->screens ? (int)(d / s.screen_bytes) : -1;
}

/* The screen `word` points into, past its first and before its last pixel, or -1. */
static int screen_in(uint32_t word)
{
	uint32_t d = (word & BUS_MASK) - s.r->fb.phys;

	return d % s.screen_bytes != 0u && d / s.screen_bytes < s.r->screens ? (int)(d / s.screen_bytes) : -1;
}

/* A word of the active list; the list may change between the two reads. */
static uint32_t active_word(uint32_t off, uint32_t *list)
{
	uint32_t h = head(s.ch), w;

	for (int i = 0; i < 4; i++) {
		uint32_t again;

		w = list_word(h + off);
		again = head(s.ch);
		if (again == h) {
			break;
		}
		h = again;
	}
	if (list) {
		*list = h;
	}
	return w;
}

/* The screen being scanned as far as the HVS shows it, or -1. */
static int scanned(void)
{
	return s.have_fetch ? screen_in(active_word(s.fetch, NULL)) : screen_at(active_word(s.ptr, NULL));
}

static bool wait_step(uint64_t *at)
{
	uint32_t c = frames(s.ch);
	uint64_t t0 = s.o->now_us(), t;

	do {
		t = s.o->now_us();
		if (frames(s.ch) != c) {
			if (at) {
				*at = t;
			}
			return true;
		}
	} while (t - t0 < STEP_TIMEOUT_US);
	return false;
}

/* Pan to screen k. The call's length goes into the result. */
static bool pan_to(uint32_t k)
{
	uint64_t t0 = s.o->now_us();
	int rc = s.o->pan(k * s.r->h);
	uint32_t us = (uint32_t)(s.o->now_us() - t0);

	if (us > s.r->call_max_us) {
		s.r->call_max_us = us;
	}
	if (rc != 0) {
		s.r->failed++;
		P("fb_pan: pan to row %u failed (%d)\n", k * s.r->h, rc);
		return false;
	}
	s.cur = k;
	return true;
}

/* The active list's words up to its END entry, WORDS at most. */
static uint32_t list_len(uint32_t ch)
{
	uint32_t h = head(ch), n = 0;

	while (n < WORDS) {
		uint32_t w = list_word(h + n);

		if ((w & CTL0_END) || CTL0_LEN(w) == 0u) {
			break;
		}
		n += CTL0_LEN(w);
	}
	return n < WORDS ? n : WORDS;
}

static void dump(uint32_t k)
{
	for (uint32_t ch = 0; ch < CHANNELS; ch++) {
		uint32_t h = head(ch), n = list_len(ch);

		P("fb_pan: screen %u ch%u stat 0x%08x frames %u list %u words %u:", k, ch, s.o->rd(DISPSTAT(ch)),
		  frames(ch), h, n);
		for (uint32_t i = 0; i < n && i < 24u; i++) {
			P(" %08x", list_word(h + i));
		}
		P("\n");
	}
}

/*
 * Each colour held for the capture; meanwhile, with the display settled on a
 * known screen, find the list word that is that screen's address on every
 * screen (the pointer), and one that moves inside that screen on every screen
 * (the HVS's own fetch address).
 */
static bool hold_and_find(uint32_t hold_ms)
{
	static bool ptr[CHANNELS][WORDS], in[CHANNELS][WORDS], moves[CHANNELS][WORDS];
	static uint32_t lo[WORDS], hi[WORDS];

	memset(ptr, 1, sizeof(ptr));
	memset(in, 1, sizeof(in));
	memset(moves, 1, sizeof(moves));
	for (uint32_t k = 0; k < s.r->screens; k++) {
		if (!pan_to(k)) {
			return false;
		}
		s.o->wait_us(SETTLE_US);
		P("fb_pan: holding screen %u (row %u): %s, %u ms\n", k, k * s.r->h, colour[k].name, hold_ms);
		dump(k);
		for (uint32_t ch = 0; ch < CHANNELS; ch++) {
			uint32_t h = head(ch), n = list_len(ch);

			for (uint32_t i = 0; i < WORDS; i++) {
				lo[i] = UINT32_MAX;
				hi[i] = 0;
				ptr[ch][i] = ptr[ch][i] && i < n && screen_at(list_word(h + i)) == (int)k;
			}
			/* 64 looks over about two frames */
			for (uint32_t look = 0; look < 64u; look++) {
				for (uint32_t i = 0; i < n; i++) {
					uint32_t d = (list_word(h + i) & BUS_MASK) - s.r->fb.phys;

					/* the last address may be the next screen's first */
					if (d < k * s.screen_bytes || d > (k + 1u) * s.screen_bytes) {
						in[ch][i] = false;
					}
					lo[i] = d < lo[i] ? d : lo[i];
					hi[i] = d > hi[i] ? d : hi[i];
				}
				s.o->wait_us(500);
			}
			for (uint32_t i = 0; i < WORDS; i++) {
				moves[ch][i] = moves[ch][i] && i < n && hi[i] - lo[i] >= s.screen_bytes / 4u;
			}
		}
		s.o->wait_us(hold_ms * 1000u);
	}
	for (uint32_t ch = 0; ch < CHANNELS && !s.have_ptr; ch++) {
		for (uint32_t i = 0; i < WORDS; i++) {
			if (ptr[ch][i] && !s.have_ptr) {
				s.have_ptr = true;
				s.ch = ch;
				s.ptr = i;
			}
		}
		for (uint32_t i = 0; i < WORDS && s.have_ptr; i++) {
			if (in[ch][i] && moves[ch][i] && !s.have_fetch) {
				s.have_fetch = true;
				s.fetch = i;
			}
		}
	}
	if (!s.have_ptr) {
		P("fb_pan: no word of an active list follows the pan\n");
		return true;
	}
	s.r->channel = s.ch;
	P("fb_pan: channel %u, pointer at list word %u, ", s.ch, s.ptr);
	if (s.have_fetch) {
		P("fetch address at list word %u\n", s.fetch);
	} else {
		P("no moving fetch address\n");
	}
	return true;
}

static void measure_period(void)
{
	uint64_t a, b = 0;

	if (!wait_step(&a)) {
		P("fb_pan: channel %u's frame counter does not move\n", s.ch);
		return;
	}
	for (int i = 0; i < 32; i++) {
		if (!wait_step(&b)) {
			return;
		}
	}
	s.r->period_us = (uint32_t)((b - a) / 32u);
	P("fb_pan: frame period %u us\n", s.r->period_us);
}

/* One pan at eight phases of a frame: what changes, and when. */
static void timed_pans(void)
{
	const uint32_t period = s.r->period_us;
	uint32_t lists = 0, rows = 0, done = 0, fetched = 0, near = 0;

	for (uint32_t i = 0; i < TIMED_PANS; i++) {
		const uint32_t k = (s.cur + 1u) % s.r->screens, phase = (i % 8u) * period / 8u;
		uint64_t t0, step = 0, before = 0, after = 0, t_list = 0, t_ptr = 0, t_fetch = 0, taken = 0;
		uint32_t l0, l, c, stat = 0;

		if (!wait_step(&step)) {
			return;
		}
		s.o->wait_us(phase);
		active_word(s.ptr, &l0);
		c = frames(s.ch);
		t0 = s.o->now_us();
		if (!pan_to(k)) {
			continue;
		}
		done++;
		for (uint64_t t = t0; t - t0 < 8u * (uint64_t)period && after == 0u;) {
			uint32_t w = active_word(s.ptr, &l), n;

			t = s.o->now_us();
			n = frames(s.ch);
			if (t_list == 0u && l != l0) {
				t_list = t;
			}
			if (t_ptr == 0u && screen_at(w) == (int)k) {
				t_ptr = t;
			}
			if (t_fetch == 0u && s.have_fetch && screen_in(active_word(s.fetch, NULL)) == (int)k) {
				t_fetch = t;
			}
			if (n != c) {
				c = n;
				if (taken != 0u) {
					after = t;
				} else {
					step = t;
				}
			}
			if (taken == 0u) {
				taken = s.have_fetch ? t_fetch : t_ptr;
				if (taken != 0u) {
					before = step;
					stat = s.o->rd(DISPSTAT(s.ch));
				}
			}
		}
		lists += t_list != 0u;
		rows += t_ptr != 0u;
		fetched += t_fetch != 0u;
		if (taken != 0u && after != 0u) {
			uint32_t since = (uint32_t)(taken - before), until = (uint32_t)(after - taken);
			uint32_t us = (uint32_t)(taken - t0);

			near += since <= period / 8u || until <= period / 8u;
			s.r->taken_max_us = us > s.r->taken_max_us ? us : s.r->taken_max_us;
			P("fb_pan: pan %u to screen %u at phase %u us: list %d pointer %d fetch %d us after the call, "
			  "%u us after a frame step, %u before the next, stat 0x%08x\n",
			  i, k, phase, t_list ? (int)(t_list - t0) : -1, t_ptr ? (int)(t_ptr - t0) : -1,
			  t_fetch ? (int)(t_fetch - t0) : -1, since, until, stat);
		} else {
			P("fb_pan: pan %u to screen %u at phase %u us: not seen taken in 8 frames\n", i, k, phase);
		}
	}
	P("fb_pan: %u pans: list changed %u, pointer %u, fetch %u, near a frame step %u\n", done, lists, rows,
	  fetched, near);
	if (done != TIMED_PANS) {
		return;
	}
	s.r->at_frame = near == done;
	if (fetched == done) {
		s.r->row = PAN_ROW_FETCH;
	} else if (rows == done && lists == done) {
		s.r->row = PAN_ROW_LIST;
		s.have_fetch = false; /* it did not follow every pan */
	} else {
		s.r->row = rows != 0u ? PAN_ROW_UNPROVED : PAN_ROW_NO;
		s.have_fetch = false;
	}
}

/* A pan a frame, every second, every fourth frame: is each one on the screen
 * a quarter period after the next frame step? */
static void rates(void)
{
	for (uint32_t every = 1; every <= 4u; every *= 2u) {
		uint32_t late = 0;

		wait_step(NULL);
		s.o->wait_us(s.r->period_us / 4u);
		for (uint32_t i = 0; i < RATE_PANS; i++) {
			if (!pan_to((s.cur + 1u) % s.r->screens)) {
				return;
			}
			for (uint32_t f = 0; f < every; f++) {
				wait_step(NULL);
				if (f == 0u) {
					s.o->wait_us(s.r->period_us / 4u);
					late += scanned() != (int)s.cur;
				}
			}
			if (every > 1u) {
				s.o->wait_us(s.r->period_us / 4u);
			}
		}
		P("fb_pan: a pan every %u frame(s): %u of %u not on the screen in the next frame\n", every, late,
		  RATE_PANS);
	}
}

/* Two, then three pans inside one frame: which screens are shown after them? */
static void bursts(void)
{
	uint32_t replaced = 0, queued = 0, lost = 0, spanned = 0;

	for (uint32_t n = 2; n <= 3u && n < s.r->screens; n++) {
		for (uint32_t i = 0; i < BURSTS; i++) {
			uint32_t earlier = 0, c;
			bool queue = false;
			uint64_t t0;

			s.o->wait_us(4u * s.r->period_us);
			if (!wait_step(NULL)) {
				return;
			}
			s.o->wait_us((i & 1u) * s.r->period_us / 2u);
			c = frames(s.ch);
			for (uint32_t j = 0; j < n; j++) {
				if (!pan_to((s.cur + 1u) % s.r->screens)) {
					return;
				}
				if (j + 1u < n) {
					earlier |= 1u << s.cur;
				}
			}
			if (frames(s.ch) != c) {
				spanned++;
				continue;
			}
			t0 = s.o->now_us();
			while (s.o->now_us() - t0 < 6u * (uint64_t)s.r->period_us) {
				int k = scanned();

				queue |= k >= 0 && (earlier & (1u << k));
			}
			/* the fetch address is between screens for a moment each frame */
			int last = scanned();
			for (int again = 0; last < 0 && again < 16; again++) {
				s.o->wait_us(s.r->period_us / 8u);
				last = scanned();
			}
			if (last != (int)s.cur) {
				lost++;
			} else if (queue) {
				queued++;
			} else {
				replaced++;
			}
		}
	}
	P("fb_pan: pans within one frame: %u replaced, %u queued, %u lost, %u spanned a frame step\n", replaced,
	  queued, lost, spanned);
	if (lost != 0u) {
		s.r->later = PAN_LATER_LOST;
	} else if (queued != 0u) {
		s.r->later = PAN_LATER_QUEUES;
	} else if (replaced != 0u) {
		s.r->later = PAN_LATER_REPLACES;
	} else if (spanned != 0u) {
		s.r->later = PAN_LATER_BLOCKS;
	}
}

void pan_measure(const struct pan_ops *ops, uint32_t w, uint32_t h, uint32_t hold_ms, struct pan_result *r)
{
	memset(&s, 0, sizeof(s));
	memset(r, 0, sizeof(*r));
	s.o = ops;
	s.r = r;
	r->w = w;
	r->h = h;
	for (uint32_t n = PAN_SCREENS; n != 0u && r->screens == 0u; n--) {
		uint32_t got[4] = { 0 };
		int rc = ops->alloc(w, h, n * h, &r->fb, got);

		if (rc == 0) {
			r->screens = n;
			P("fb_pan: granted %ux%u shown, %ux%u in memory (%u screens): size %u pitch %u phys 0x%08x\n",
			  w, h, w, n * h, n, r->fb.size, r->fb.pitch, r->fb.phys);
		} else {
			P("fb_pan: refused %ux%u in memory (%d): the firmware says %ux%u shown, %ux%u in memory\n", w,
			  n * h, rc, got[0], got[1], got[2], got[3]);
		}
	}
	if (r->screens == 0u) {
		return;
	}
	s.screen_bytes = r->fb.pitch * h;
	for (uint32_t k = 0; k < r->screens; k++) {
		ops->fill(k * h, h, w, colour[k].px);
	}
	if (r->screens < 2u) {
		ops->wait_us(hold_ms * 1000u);
		return;
	}
	if (!hold_and_find(hold_ms)) {
		return;
	}
	r->row = PAN_ROW_NO;
	if (s.have_ptr) {
		r->row = PAN_ROW_UNPROVED;
		measure_period();
		if (r->period_us != 0u) {
			timed_pans();
			rates();
			bursts();
		}
	}
	pan_to(0);
}

bool pan_answered(const struct pan_result *r)
{
	return r->screens == 1u || (r->screens > 1u && r->row != PAN_ROW_UNTESTED && r->failed == 0u);
}

void pan_verdict(const struct pan_result *r, uint32_t n)
{
	static const char *const row[] = { "untested", "not-readable", "unproved", "readable-by-active-list",
					   "readable-by-fetch-address" };
	static const char *const later[] = { "untested", "replaces", "queues", "lost", "call-waits" };

	P("fb_pan: VERDICT");
	for (uint32_t i = 0; i < n; i++) {
		P("%s %ux%u screens=%u/%u row=%s taken=%s later-pan=%s channel=%u period=%uus taken-max=%uus "
		  "call-max=%uus failed-pans=%u",
		  i ? " |" : "", r[i].w, r[i].h, r[i].screens, PAN_SCREENS, row[r[i].row],
		  r[i].row < PAN_ROW_LIST ? "unknown" : r[i].at_frame ? "at-frame-step" : "off-frame-step",
		  later[r[i].later], r[i].channel, r[i].period_us, r[i].taken_max_us, r[i].call_max_us, r[i].failed);
	}
	P("\n");
}
