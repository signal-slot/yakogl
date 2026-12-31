/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * fb_plane's measurement (plane_core.h).
 *
 * The SET_PLANE facts are those of Raspberry Pi's Linux 6.12.123 (branch
 * rpi-6.12.y; cited, not transcribed), drivers/gpu/drm/vc4/vc4_firmware_kms.c
 * (last changed by f385221f4cb5): the field order and widths (`struct
 * set_plane`), what a linear RGB plane puts in them (vc4_plane_to_mb: vpitch
 * stays 0, the source rectangle is 16.16), the removal (vc4_plane_set_blank:
 * the display and the plane ID, all else 0) and the plane IDs and layers
 * (vc4_fkms_plane_init, vc4_fkms_create_screen: eight a display, the
 * framebuffer on layer -127, overlays from 1). The format numbers are
 * vc_image_types.h's.
 *
 * The HVS facts are vc4_regs.h's for the BCM2711 (its SCALER5_ names), as in
 * ../fb_pan/src/pan_core.c: the active list's first word per channel, the
 * frame counters, the list memory, an entry's CTL0. vc4_plane.c
 * (vc4_plane_mode_set) gives an entry's order: CTL0, position, CTL2, the
 * scaled size unless CTL0 says unity, the source size, a context word, the
 * pointer, the pointer's context (written by the HVS), the pitch. Where the
 * plane's pointer stands is not assumed: it is found by switching buffers.
 */
#include "plane_core.h"

#include <errno.h>

#ifdef __ZEPHYR__
#include <zephyr/sys/printk.h>
#define P printk
#else
#include <stdio.h>
#define P printf
#endif
#include <string.h>

#define CHANNELS    3u
#define DISPLACT(c) (0x30u + 4u * (c))
#define DISPSTAT(c) (0x48u + 0x10u * (c))
#define DLIST       0x4000u
#define DLIST_WORDS 4096u
#define CTL0_END    0x80000000u
#define CTL0_UNITY  0x00008000u
#define CTL0_LEN(w) (((w) >> 24) & 0x3fu)
#define BUS_ALIAS   0xc0000000u /* bcm2711.dtsi, soc's dma-ranges */
#define BUS_MASK    0x3fffffffu

#define PLANE_ID    1u /* the first overlay of the first display */
#define PLANE_LAYER 1u

#define WORDS       128u /* words of an active list looked at */
#define SETTLE_US   200000u
#define STEP_TIMEOUT_US 100000u
#define TIMED_CALLS 24u
#define BURSTS      8u
#define RATE_CALLS  48u
#define REMOVE_TRIES 3u
#define HOLDS       (PLANE_BUFS + 2u)
#define MEASURE_US  40000000u /* all but the holds; about 10 s when a call is quick */

/* The same picture in either order of red and blue. */
static const struct {
	uint32_t px;
	const char *name;
} colour[PLANE_BUFS + 1u] = {
	{ 0xff00ff00u, "green" },  { 0xffff00ffu, "magenta" }, { 0xffffffffu, "white" },
	{ 0xff600060u, "purple" }, { 0xff808080u, "grey" },
};

/* 32 bits, alpha ignored: the two formats a window of the board can have. */
static const struct {
	uint32_t vc;
	const char *name;
} format[] = { { 49u, "RGBX32" }, { 44u, "XRGB8888" } };
#define FORMATS (sizeof(format) / sizeof(format[0]))

static struct {
	const struct plane_ops *o;
	const struct plane_cfg *c;
	struct plane_result *r;
	uint32_t bytes;          /* of one buffer */
	uint32_t ch, ptr, fetch; /* words from the active list's first one */
	bool have_ptr, have_fetch;
	uint32_t cur;      /* the buffer asked for last */
	uint64_t deadline; /* no call after it but the removal */
} s;

void plane_message(const struct plane_cfg *c, uint32_t f, uint32_t k, uint32_t msg[PLANE_WORDS])
{
	memset(msg, 0, PLANE_WORDS * sizeof(msg[0]));
	msg[0] = c->display | PLANE_ID << 8 | format[f].vc << 16 | PLANE_LAYER << 24;
	msg[1] = c->w | c->h << 16;
	msg[2] = c->pitch;
	msg[5] = c->w << 16;
	msg[6] = c->h << 16;
	msg[7] = c->x | c->y << 16;
	msg[8] = c->w | c->h << 16;
	msg[9] = 0xffu | 1u << 8; /* opaque, one memory plane */
	msg[10] = BUS_ALIAS | (c->phys + k * c->pitch * c->h);
}

void plane_message_remove(const struct plane_cfg *c, uint32_t msg[PLANE_WORDS])
{
	memset(msg, 0, PLANE_WORDS * sizeof(msg[0]));
	msg[0] = c->display | PLANE_ID << 8;
}

/* ---- reading the HVS ---------------------------------------------------- */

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

/* The buffer whose first pixel `word` points at, or -1. */
static int buf_at(uint32_t word)
{
	uint32_t d = (word & BUS_MASK) - s.c->phys;

	return d % s.bytes == 0u && d / s.bytes < PLANE_BUFS ? (int)(d / s.bytes) : -1;
}

/* The buffer `word` points into, past its first and before its last pixel, or -1. */
static int buf_in(uint32_t word)
{
	uint32_t d = (word & BUS_MASK) - s.c->phys;

	return d % s.bytes != 0u && d / s.bytes < PLANE_BUFS ? (int)(d / s.bytes) : -1;
}

/* A word of the active list; the list may change between the two reads. */
static uint32_t active_word(uint32_t off, uint32_t *list)
{
	uint32_t h = head(s.ch), w = 0;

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

/* Is there a plane of ours, and the firmware's framebuffer, in an active list? */
static void look(bool *plane, bool *console)
{
	*plane = *console = false;
	for (uint32_t ch = 0; ch < CHANNELS; ch++) {
		uint32_t h = head(ch), n = list_len(ch);

		for (uint32_t i = 0; i < n; i++) {
			uint32_t w = list_word(h + i);

			*plane |= buf_at(w) >= 0;
			*console |= (w & BUS_MASK) == s.c->console_phys;
		}
	}
}

static void dump(const char *what)
{
	for (uint32_t ch = 0; ch < CHANNELS; ch++) {
		uint32_t h = head(ch), n = list_len(ch);

		P("fb_plane: %s ch%u stat 0x%08x frames %u list %u words %u:", what, ch, s.o->rd(DISPSTAT(ch)),
		  frames(ch), h, n);
		for (uint32_t i = 0; i < n && i < 40u; i++) {
			P(" %08x", list_word(h + i));
		}
		P("\n");
	}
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

/* ---- the calls ---------------------------------------------------------- */

static int call(const uint32_t msg[PLANE_WORDS])
{
	uint64_t t0 = s.o->now_us();
	int rc = s.o->set(msg);
	uint32_t us = (uint32_t)(s.o->now_us() - t0);

	s.r->calls++;
	s.r->call_sum_us += us;
	s.r->call_max_us = us > s.r->call_max_us ? us : s.r->call_max_us;
	return rc;
}

static bool show(uint32_t k)
{
	uint32_t msg[PLANE_WORDS];
	int rc;

	if (s.o->now_us() > s.deadline) {
		s.r->failed++;
		P("fb_plane: out of time: the measurement stops here\n");
		return false;
	}
	plane_message(s.c, s.r->format, k, msg);
	rc = call(msg);
	if (rc != 0) {
		s.r->failed++;
		P("fb_plane: the call for buffer %u failed (%d)\n", k, rc);
		return false;
	}
	s.cur = k;
	return true;
}

/*
 * The first call, in each format until the active list holds the address. A
 * format accepted but not seen is kept for the holds, where the captures show
 * whether anything is on the screen. False: nothing was accepted.
 */
static bool first_call(void)
{
	bool accepted = false;
	uint32_t keep = 0;

	for (uint32_t f = 0; f < FORMATS; f++) {
		uint32_t msg[PLANE_WORDS];
		bool plane, console;
		int rc;

		plane_message(s.c, f, 0, msg);
		rc = call(msg);
		P("fb_plane: SET_PLANE %s %ux%u pitch %u at %u,%u bus 0x%08x on display %u: %s (%d)\n",
		  format[f].name, s.c->w, s.c->h, s.c->pitch, s.c->x, s.c->y, msg[10], s.c->display,
		  rc == 0 ? "answered" : rc == -EIO ? "refused" : "no answer", rc);
		if (rc != 0 && rc != -EIO) {
			s.r->asked = PLANE_NO_ANSWER;
			return false;
		}
		if (rc != 0) {
			continue;
		}
		s.o->wait_us(SETTLE_US);
		look(&plane, &console);
		if (plane || !accepted) {
			keep = f;
		}
		accepted = true;
		if (plane) {
			break;
		}
		P("fb_plane: no active list holds the buffer's address\n");
	}
	s.r->format = keep;
	s.r->asked = accepted ? PLANE_ACCEPTED : PLANE_REFUSED;
	return accepted;
}

/* ---- what is measured --------------------------------------------------- */

/* The entry that holds the pointer: where the HVS puts the plane, and its pitch. */
static void read_entry(void)
{
	const uint32_t h = head(s.ch), n = list_len(s.ch);
	struct plane_result *r = s.r;

	for (uint32_t at = 0, len; at < n; at += len) {
		uint32_t ctl0 = list_word(h + at), size;
		/* CTL0, position, CTL2, [scaled size], size, context, pointer, context, pitch */
		uint32_t p = at + (ctl0 & CTL0_UNITY ? 5u : 6u);

		len = CTL0_LEN(ctl0);
		if (len == 0u) {
			return;
		}
		if (s.ptr < at || s.ptr >= at + len) {
			continue;
		}
		if (p != s.ptr || p + 2u >= at + len) {
			P("fb_plane: the entry is not in Linux's order: place and pitch not read\n");
			return;
		}
		r->x = list_word(h + at + 1u) & 0x3fffu;
		r->y = (list_word(h + at + 1u) >> 16) & 0xfffu;
		size = list_word(h + at + 3u);
		r->w = size & 0x1fffu;
		r->h = (size >> 16) & 0x1fffu;
		r->pitch = list_word(h + p + 2u) & 0xffffu;
		r->placed = true;
		r->as_asked = r->x == s.c->x && r->y == s.c->y && r->w == s.c->w && r->h == s.c->h &&
			      r->pitch == s.c->pitch;
		P("fb_plane: the list's entry: %ux%u at %u,%u pitch %u\n", r->w, r->h, r->x, r->y, r->pitch);
		return;
	}
}

/*
 * Each buffer held for the captures; meanwhile, with the display settled on a
 * known buffer, find the list word that is that buffer's address for every
 * buffer (the pointer), and one that moves inside it for every buffer (the
 * HVS's own fetch address).
 */
static bool hold_and_find(bool console_seen)
{
	static bool ptr[CHANNELS][WORDS], moves[CHANNELS][WORDS];
	static uint32_t lo[WORDS], hi[WORDS], inside[WORDS];

	memset(ptr, 1, sizeof(ptr));
	memset(moves, 1, sizeof(moves));
	s.r->around = console_seen ? PLANE_AROUND_KEPT : PLANE_AROUND_UNKNOWN;
	for (uint32_t k = 0; k < PLANE_BUFS; k++) {
		bool plane, console;

		if (!show(k)) {
			return false;
		}
		s.o->wait_us(SETTLE_US);
		P("fb_plane: holding buffer %u: a %s window on grey, %u ms\n", k, colour[k].name, s.c->hold_ms);
		dump(colour[k].name);
		look(&plane, &console);
		if (console_seen && !console) {
			s.r->around = PLANE_AROUND_DROPPED;
		}
		for (uint32_t ch = 0; ch < CHANNELS; ch++) {
			uint32_t h = head(ch), n = list_len(ch);

			for (uint32_t i = 0; i < WORDS; i++) {
				lo[i] = UINT32_MAX;
				hi[i] = 0;
				inside[i] = 0;
				ptr[ch][i] = ptr[ch][i] && i < n && buf_at(list_word(h + i)) == (int)k;
			}
			/* 64 looks over about two frames */
			for (uint32_t n_look = 0; n_look < 64u; n_look++) {
				for (uint32_t i = 0; i < n; i++) {
					uint32_t d = (list_word(h + i) & BUS_MASK) - s.c->phys;

					/* the last address may be the next buffer's first */
					if (d < k * s.bytes || d > (k + 1u) * s.bytes) {
						continue;
					}
					inside[i]++;
					lo[i] = d < lo[i] ? d : lo[i];
					hi[i] = d > hi[i] ? d : hi[i];
				}
				s.o->wait_us(500);
			}
			for (uint32_t i = 0; i < WORDS; i++) {
				moves[ch][i] = moves[ch][i] && inside[i] >= 48u && hi[i] - lo[i] >= s.bytes / 4u;
			}
		}
		s.o->wait_us(s.c->hold_ms * 1000u);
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
			if (moves[ch][i] && !s.have_fetch) {
				s.have_fetch = true;
				s.fetch = i;
			}
		}
	}
	if (!s.have_ptr) {
		P("fb_plane: no word of an active list follows the buffers\n");
		return true;
	}
	s.r->channel = s.ch;
	s.r->scan = s.have_fetch ? PLANE_SCAN_FETCHED : PLANE_SCAN_LISTED;
	P("fb_plane: channel %u, pointer at list word %u, ", s.ch, s.ptr);
	if (s.have_fetch) {
		P("fetch address at list word %u\n", s.fetch);
	} else {
		P("no moving fetch address\n");
	}
	read_entry();
	return true;
}

static void measure_period(void)
{
	uint64_t a, b = 0;

	if (!wait_step(&a)) {
		P("fb_plane: channel %u's frame counter does not move\n", s.ch);
		return;
	}
	for (int i = 0; i < 32; i++) {
		if (!wait_step(&b)) {
			return;
		}
	}
	s.r->period_us = (uint32_t)((b - a) / 32u);
	P("fb_plane: frame period %u us\n", s.r->period_us);
}

static bool readable(void)
{
	return s.r->row == PLANE_ROW_LIST || s.r->row == PLANE_ROW_FETCH;
}

/* The buffer being scanned, for a readable row, or -1. */
static int scanned(void)
{
	return s.r->row == PLANE_ROW_FETCH ? buf_in(active_word(s.fetch, NULL)) :
					     buf_at(active_word(s.ptr, NULL));
}

/* The two signs that a new address was taken, timed side by side. */
enum { BY_LIST, BY_FETCH, SIGNS };

struct sign {
	uint32_t seen, near, hidden, max;
};

static void timed_calls(void)
{
	const uint32_t period = s.r->period_us;
	struct sign sum[SIGNS] = { 0 };
	uint32_t done = 0, pointers = 0, in_place = 0;

	for (uint32_t i = 0; i < TIMED_CALLS; i++) {
		const uint32_t k = (s.cur + 1u) % PLANE_BUFS, phase = (i % 8u) * period / 8u;
		uint64_t t0, back, step = 0, at[SIGNS] = { 0 }, before[SIGNS] = { 0 }, after[SIGNS] = { 0 };
		bool slow, placed = true, timed[SIGNS] = { false }, old_list = false, pointer = false;
		uint32_t l0, l, c;

		if (!wait_step(&step)) {
			return;
		}
		s.o->wait_us(phase);
		active_word(s.ptr, &l0);
		c = frames(s.ch);
		t0 = s.o->now_us();
		if (!show(k)) {
			return;
		}
		done++;
		/* What a long call hides (a step, the address taken) has no time. */
		back = s.o->now_us();
		slow = back - t0 > period / 8u;
		for (uint64_t t = back; t - back < 8u * (uint64_t)period &&
				      (after[BY_LIST] == 0u || (s.have_fetch && after[BY_FETCH] == 0u));
		     slow = false) {
			const bool points = buf_at(active_word(s.ptr, &l)) == (int)k;
			const bool hit[SIGNS] = {
				points && l != l0,
				s.have_fetch && buf_in(active_word(s.fetch, NULL)) == (int)k,
			};
			uint32_t n;

			t = s.o->now_us();
			n = frames(s.ch);
			if (n != c) {
				c = n;
				step = t;
				placed = !slow;
				for (int g = 0; g < SIGNS; g++) {
					after[g] = at[g] != 0u && after[g] == 0u ? t : after[g];
				}
			}
			pointer |= points;
			old_list |= points && l == l0;
			for (int g = 0; g < SIGNS; g++) {
				if (at[g] == 0u && hit[g]) {
					at[g] = t;
					before[g] = step;
					timed[g] = placed && !slow;
				}
			}
		}
		pointers += pointer;
		in_place += old_list;
		P("fb_plane: call %u for buffer %u at phase %u us:", i, k, phase);
		for (int g = 0; g < SIGNS; g++) {
			uint32_t us, since, until;

			if (at[g] == 0u || after[g] == 0u) {
				P(" %s not seen", g == BY_LIST ? "list" : "fetch");
				continue;
			}
			us = (uint32_t)(at[g] - t0);
			since = (uint32_t)(at[g] - before[g]);
			until = (uint32_t)(after[g] - at[g]);
			sum[g].seen++;
			sum[g].hidden += !timed[g];
			sum[g].near += timed[g] && (since <= period / 8u || until <= period / 8u);
			sum[g].max = us > sum[g].max ? us : sum[g].max;
			P(" %s %u us after the call's start (%u after a frame step, %u before the next%s)",
			  g == BY_LIST ? "list" : "fetch", us, since, until, timed[g] ? "" : ", hidden in the call");
		}
		P("\n");
	}
	P("fb_plane: %u calls: pointer followed %u (%u in the old list), new list %u (%u near a frame step), "
	  "fetch %u (%u near)\n",
	  done, pointers, in_place, sum[BY_LIST].seen, sum[BY_LIST].near, sum[BY_FETCH].seen, sum[BY_FETCH].near);
	/*
	 * The new list first: when every call makes one the active list and
	 * never touches the old one, that is the switch itself. The fetch
	 * address moves only once the window's first line is read, and a new
	 * list may still hold the one of its last use.
	 */
	if (sum[BY_LIST].seen == done && in_place == 0u) {
		s.r->row = PLANE_ROW_LIST;
	} else if (sum[BY_FETCH].seen == done) {
		s.r->row = PLANE_ROW_FETCH;
	} else {
		s.r->row = pointers != 0u ? PLANE_ROW_UNPROVED : PLANE_ROW_NO;
	}
	if (readable()) {
		const struct sign *g = &sum[s.r->row == PLANE_ROW_LIST ? BY_LIST : BY_FETCH];

		s.r->taken = g->hidden != 0u  ? PLANE_TAKEN_UNKNOWN :
			     g->near == done ? PLANE_TAKEN_AT_STEP :
					       PLANE_TAKEN_OFF_STEP;
		s.r->taken_max_us = g->max;
	}
}

/* A call a frame, every second, every fourth frame: is each buffer on the
 * screen a quarter period after the next frame step? */
static void rates(void)
{
	for (uint32_t every = 1; every <= 4u; every *= 2u) {
		uint32_t late = 0;

		if (!wait_step(NULL)) {
			return;
		}
		s.o->wait_us(s.r->period_us / 4u);
		for (uint32_t i = 0; i < RATE_CALLS; i++) {
			if (!show((s.cur + 1u) % PLANE_BUFS)) {
				return;
			}
			for (uint32_t f = 0; f < every; f++) {
				if (!wait_step(NULL)) {
					return;
				}
				if (f == 0u) {
					s.o->wait_us(s.r->period_us / 4u);
					late += scanned() != (int)s.cur;
				}
			}
			if (every > 1u) {
				s.o->wait_us(s.r->period_us / 4u);
			}
		}
		P("fb_plane: a call every %u frame(s): %u of %u not on the screen in the next frame\n", every, late,
		  RATE_CALLS);
	}
}

/* scanned(), again while it cannot tell (the fetch address between frames) */
static int settled(void)
{
	int k = scanned();

	for (int again = 0; k < 0 && again < 16; again++) {
		s.o->wait_us(s.r->period_us / 8u);
		k = scanned();
	}
	return k;
}

/* Two, then three calls inside one frame: which buffers are shown after them? */
static void bursts(void)
{
	uint32_t replaced = 0, queued = 0, lost = 0, spanned = 0, at_once = 0, unread = 0, tries = 0;

	for (uint32_t n = 2; n < PLANE_BUFS; n++) {
		for (uint32_t i = 0; i < BURSTS; i++) {
			uint32_t earlier = 0, c;
			bool queue = false, taken = false;
			uint64_t t0;
			int from, last;

			tries++;
			s.o->wait_us(4u * s.r->period_us);
			/* from the buffer on show, which a lost call leaves
			 * behind, so that it is none of the burst's */
			from = settled();
			if (from < 0) {
				unread++;
				continue;
			}
			s.cur = (uint32_t)from;
			if (!wait_step(NULL)) {
				return;
			}
			s.o->wait_us((i & 1u) * s.r->period_us / 2u);
			c = frames(s.ch);
			for (uint32_t j = 0; j < n; j++) {
				int k;

				if (!show((s.cur + 1u) % PLANE_BUFS)) {
					return;
				}
				if (j + 1u < n) {
					earlier |= 1u << s.cur;
				}
				/* on the screen already: not a pending one */
				k = scanned();
				taken |= k >= 0 && (earlier & (1u << k));
			}
			if (frames(s.ch) != c) {
				spanned++;
				continue;
			}
			if (taken) {
				at_once++;
				continue;
			}
			t0 = s.o->now_us();
			while (s.o->now_us() - t0 < 6u * (uint64_t)s.r->period_us) {
				int k = scanned();

				queue |= k >= 0 && (earlier & (1u << k));
			}
			last = settled();
			if (last < 0) {
				unread++;
			} else if (last != (int)s.cur) {
				lost++;
			} else if (queue) {
				queued++;
			} else {
				replaced++;
			}
		}
	}
	P("fb_plane: calls within one frame: %u replaced, %u queued, %u lost, %u taken at once, %u spanned a frame "
	  "step, %u not read\n",
	  replaced, queued, lost, at_once, spanned, unread);
	if (lost != 0u) {
		s.r->later = PLANE_LATER_LOST;
	} else if (queued != 0u) {
		s.r->later = PLANE_LATER_QUEUES;
	} else if (replaced != 0u) {
		s.r->later = PLANE_LATER_REPLACES;
	} else if (at_once != 0u) {
		s.r->later = PLANE_LATER_AT_ONCE;
	} else if (tries != 0u && spanned == tries) {
		s.r->later = PLANE_LATER_BLOCKS;
	}
}

/* Take the plane off, also after a call that failed: it may have been taken. */
static void remove_plane(bool console_seen)
{
	uint32_t msg[PLANE_WORDS];
	bool plane = false, console = false;

	plane_message_remove(s.c, msg);
	s.o->wait_us(SETTLE_US); /* no call is pending */
	for (uint32_t i = 0; i < REMOVE_TRIES && (!s.r->removed || plane); i++) {
		int rc = s.o->set(msg);

		s.r->removed |= rc == 0;
		s.o->wait_us(SETTLE_US);
		look(&plane, &console);
		P("fb_plane: removal: %d, the plane is %s, the framebuffer is %s\n", rc,
		  plane ? "still in a list" : "in no list", console ? "in a list" : "in no list");
	}
	dump("removed");
	if (s.r->scan == PLANE_SCAN_NOT_SEEN || !s.r->removed) {
		return; /* the lists never showed the plane, or nothing answered */
	}
	if (plane) {
		s.r->console = PLANE_CONSOLE_COVERED;
	} else if (console) {
		s.r->console = PLANE_CONSOLE_BACK;
	} else if (console_seen) {
		s.r->console = PLANE_CONSOLE_LOST;
	}
}

void plane_measure(const struct plane_ops *ops, const struct plane_cfg *cfg, struct plane_result *r)
{
	bool plane, console_seen;

	memset(&s, 0, sizeof(s));
	memset(r, 0, sizeof(*r));
	s.o = ops;
	s.c = cfg;
	s.r = r;
	s.bytes = cfg->pitch * cfg->h;
	s.deadline = ops->now_us() + MEASURE_US + HOLDS * (uint64_t)cfg->hold_ms * 1000u;
	for (uint32_t k = 0; k <= PLANE_BUFS; k++) {
		ops->fill(k, colour[k].px);
	}
	ops->wait_us(SETTLE_US);
	P("fb_plane: holding the framebuffer alone, before the plane: grey, %u ms\n", cfg->hold_ms);
	dump("before");
	look(&plane, &console_seen);
	P("fb_plane: the framebuffer's address is in %s active list\n", console_seen ? "an" : "no");
	ops->wait_us(cfg->hold_ms * 1000u);

	if (first_call() && hold_and_find(console_seen) && s.have_ptr) {
		r->row = PLANE_ROW_UNPROVED;
		measure_period();
		if (r->period_us != 0u) {
			timed_calls();
			if (readable() && r->failed == 0u) {
				rates();
				if (r->failed == 0u) {
					bursts();
				}
			}
		}
	}
	remove_plane(console_seen);
	P("fb_plane: holding the framebuffer alone, after the removal: grey, %u ms\n", cfg->hold_ms);
	ops->wait_us(cfg->hold_ms * 1000u);
}

bool plane_answered(const struct plane_result *r)
{
	if (r->asked == PLANE_REFUSED) {
		return true;
	}
	if (r->asked != PLANE_ACCEPTED || r->failed != 0u || !r->removed) {
		return false;
	}
	if (r->scan == PLANE_SCAN_NOT_SEEN) {
		return true; /* no list word follows: an answer, the captures say the rest */
	}
	if ((r->row == PLANE_ROW_LIST || r->row == PLANE_ROW_FETCH) && r->later == PLANE_LATER_UNTESTED) {
		return false;
	}
	return r->console != PLANE_CONSOLE_UNKNOWN;
}

void plane_verdict(const struct plane_result *r)
{
	static const char *const asked[] = { "untested", "accepted", "refused", "no-answer" };
	static const char *const scan[] = { "not-seen", "listed", "fetched" };
	static const char *const row[] = { "untested", "not-readable", "unproved", "readable-by-active-list",
					   "readable-by-fetch-address" };
	static const char *const taken[] = { "unknown", "at-frame-step", "off-frame-step" };
	static const char *const later[] = { "untested", "replaces", "queues", "lost", "call-waits",
					     "taken-at-once" };
	static const char *const around[] = { "unknown", "kept", "dropped" };
	static const char *const console[] = { "unknown", "comes-back", "still-covered", "lost" };
	const bool ok = r->asked == PLANE_ACCEPTED;

	P("fb_plane: VERDICT plane=%s format=%s scanned=%s", asked[r->asked], ok ? format[r->format].name : "none",
	  ok ? scan[r->scan] : "untested");
	if (r->placed) {
		P(" placed=%s:%ux%u+%u+%u/%u", r->as_asked ? "as-asked" : "changed", r->w, r->h, r->x, r->y, r->pitch);
	} else {
		P(" placed=unknown");
	}
	P(" row=%s taken=%s later-call=%s around=%s console=%s", row[r->row], taken[r->taken], later[r->later],
	  around[r->around], console[r->console]);
	if (r->scan != PLANE_SCAN_NOT_SEEN) {
		P(" channel=%u", r->channel);
	} else {
		P(" channel=unknown");
	}
	P(" period=%uus taken-max=%uus call-avg=%uus call-max=%uus calls=%u failed-calls=%u removal=%s\n",
	  r->period_us, r->taken_max_us, r->calls ? (uint32_t)(r->call_sum_us / r->calls) : 0u, r->call_max_us,
	  r->calls, r->failed, r->removed ? "answered" : "not-answered");
}
