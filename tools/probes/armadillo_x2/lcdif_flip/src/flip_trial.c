/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
#include <string.h>

#include "flip_trial.h"

#define LOAD_TIMEOUT_NS 200000000ull
#define PERIOD_FRAMES   16u
#define READBACK_ROUNDS 16u
/* A second write this close before the boundary may set SHADOW_LOAD_EN again
 * just after it: a load one frame later is then the race, not a finding. */
#define EDGE_NS         10000u
#define PHASE_ROUNDS    16u
/* flip_late locks this long before its write and until this long after the
 * expected VSYNC, so that no interrupt moves the write or the time it reads. */
#define LATE_GUARD_NS   50000u
#define LATE_AFTER_NS   20000u

const uint32_t flip_late_arm_us[FLIP_LATE_ARMS] = {200u, 60u, 20u, 5u};

static uint32_t rd(const struct flip_io *io, uint32_t off)
{
	return io->rd(io->ctx, off);
}

static uint64_t now(const struct flip_io *io)
{
	return io->now_ns(io->ctx);
}

static bool pending(const struct flip_io *io)
{
	return (rd(io, FLIP_REG_CTRL5) & FLIP_SHADOW_LOAD) != 0u;
}

static void write_addr(const struct flip_io *io, uint32_t phys)
{
	io->wr(io->ctx, FLIP_REG_ADDR_LOW, phys);
}

static void ask_load(const struct flip_io *io)
{
	io->wr(io->ctx, FLIP_REG_CTRL5, rd(io, FLIP_REG_CTRL5) | FLIP_SHADOW_LOAD);
}

static void until(const struct flip_io *io, uint64_t t)
{
	while (now(io) < t) {
	}
}

static int wait_load(const struct flip_io *io, uint64_t *at)
{
	uint64_t start = now(io), t = start;

	while (pending(io)) {
		t = now(io);
		if (t - start > LOAD_TIMEOUT_NS) {
			return -1;
		}
	}
	if (at != NULL) {
		*at = now(io);
	}
	return 0;
}

int flip_single(const struct flip_io *io, uint32_t phys, uint64_t *boundary_ns)
{
	if (wait_load(io, NULL) != 0) {
		return -1;
	}
	io->lock(io->ctx);
	write_addr(io, phys);
	ask_load(io);
	io->unlock(io->ctx);
	return wait_load(io, boundary_ns);
}

int flip_period(const struct flip_io *io, uint32_t phys, uint32_t *period_ns)
{
	uint64_t t0, t1 = 0;

	if (flip_single(io, phys, &t0) != 0) {
		return -1;
	}
	for (unsigned int i = 0; i < PERIOD_FRAMES; i++) {
		if (flip_single(io, phys, &t1) != 0) {
			return -1;
		}
	}
	*period_ns = (uint32_t)((t1 - t0) / PERIOD_FRAMES);
	return 0;
}

int flip_readback(const struct flip_io *io, uint32_t base, uint32_t first,
		  enum flip_readback *out)
{
	unsigned int active = 0, written = 0;

	for (unsigned int i = 0; i < READBACK_ROUNDS; i++) {
		uint32_t before, after;
		bool still;

		/* right after a boundary: a whole frame before the next one */
		if (flip_single(io, base, NULL) != 0) {
			return -1;
		}
		io->lock(io->ctx);
		write_addr(io, first);
		ask_load(io);
		before = rd(io, FLIP_REG_ADDR_LOW);
		still = pending(io);
		io->unlock(io->ctx);
		if (wait_load(io, NULL) != 0) {
			return -1;
		}
		after = rd(io, FLIP_REG_ADDR_LOW);
		if (still && before == base && after == first) {
			active++;
		} else if (still && before == first && after == first) {
			written++;
		}
	}
	*out = active == READBACK_ROUNDS    ? FLIP_READS_ACTIVE
	       : written == READBACK_ROUNDS ? FLIP_READS_WRITTEN
					    : FLIP_READS_UNCLEAR;
	return 0;
}

/* When to write the second address, for a first one written at t1 and a
 * boundary expected at `end`: at once, halfway, or a fixed time before it. */
static uint64_t second_time(uint64_t t1, uint64_t end, unsigned int pos)
{
	static const uint32_t before_end_ns[] = {1000000u, 200000u, 60000u, 20000u, 5000u};

	if (pos == 0u || t1 >= end) {
		return t1;
	}
	if (pos == 1u) {
		return t1 + (end - t1) / 2u;
	}
	return end - before_end_ns[pos - 2u];
}

int flip_pair(const struct flip_io *io, struct flip_result *r, uint32_t base, uint32_t first,
	      uint32_t second, unsigned int first_pos, unsigned int second_pos,
	      enum flip_outcome *out, unsigned int *tenth)
{
	const uint32_t period = r->period_ns;
	uint64_t t0, t1, t2, end;
	uint32_t next, last;
	bool raced, late;

	if (flip_single(io, base, &t0) != 0) {
		return -1;
	}
	end = t0 + period;
	until(io, t0 + (uint64_t)period * first_pos / FLIP_FIRST_POSITIONS);
	io->lock(io->ctx);
	write_addr(io, first);
	ask_load(io);
	io->unlock(io->ctx);
	t1 = now(io);
	until(io, second_time(t1, end, second_pos));

	/* The steps of docs/notes/window-show-without-copy.md, "The X2's flip
	 * and busy answer": look, write, look again, ask. */
	io->lock(io->ctx);
	if (!pending(io)) {
		io->unlock(io->ctx);
		*tenth = FLIP_TENTHS - 1u;
		*out = FLIP_O_SKIPPED;
		return 0;
	}
	t2 = now(io);
	write_addr(io, second);
	raced = !pending(io);
	ask_load(io);
	io->unlock(io->ctx);
	*tenth = (unsigned int)((t2 - t0) * FLIP_TENTHS / period);
	if (*tenth >= FLIP_TENTHS) {
		*tenth = FLIP_TENTHS - 1u;
	}

	/* a quarter into the next frame: what does it scan? */
	until(io, end + period / 4u);
	late = pending(io);
	next = rd(io, FLIP_REG_ADDR_LOW);
	/* and two frames on: did it stay? */
	if (wait_load(io, NULL) != 0) {
		return -1;
	}
	until(io, now(io) + 2ull * period);
	last = rd(io, FLIP_REG_ADDR_LOW);

	if (raced || (late && t2 + EDGE_NS >= end)) {
		if (last != second) {
			r->raced_lost++;
		}
		*out = FLIP_O_RACED;
		return 0;
	}
	if (late) {
		r->late++;
	}
	if (next == second && last == second) {
		*out = FLIP_O_REPLACED;
	} else if (next == first && (last == first || last == second)) {
		if (last == second) {
			r->queued++;
		}
		*out = FLIP_O_KEPT;
	} else {
		*out = FLIP_O_OTHER;
	}
	return 0;
}

static enum flip_verdict judge(const struct flip_result *r)
{
	const uint32_t replaced = r->n[FLIP_O_REPLACED], kept = r->n[FLIP_O_KEPT];
	const uint32_t other = r->n[FLIP_O_OTHER];

	if (replaced + kept + other == 0u) {
		return FLIP_UNKNOWN;
	}
	/* a raced pair that lost its second address breaks "replaces" too */
	if (kept == 0u && other == 0u && r->raced_lost == 0u) {
		return FLIP_REPLACES;
	}
	if (replaced == 0u && other == 0u) {
		return FLIP_KEEPS_FIRST;
	}
	return FLIP_MIXED;
}

int flip_run(const struct flip_io *io, uint32_t base, uint32_t first, uint32_t second,
	     unsigned int repeats, struct flip_result *r)
{
	memset(r, 0, sizeof(*r));
	r->readback = FLIP_READS_UNCLEAR;
	r->verdict = FLIP_UNKNOWN;
	if (flip_period(io, base, &r->period_ns) != 0 || r->period_ns == 0u ||
	    flip_readback(io, base, first, &r->readback) != 0) {
		return -1;
	}
	if (r->readback != FLIP_READS_ACTIVE) {
		return 0; /* counts read off such a register would be made up */
	}
	for (unsigned int i = 0; i < repeats; i++) {
		for (unsigned int p = 0; p < FLIP_FIRST_POSITIONS * FLIP_SECOND_POSITIONS; p++) {
			enum flip_outcome o;
			unsigned int tenth;

			if (flip_pair(io, r, base, first, second, p / FLIP_SECOND_POSITIONS,
				      p % FLIP_SECOND_POSITIONS, &o, &tenth) != 0) {
				return -1;
			}
			r->n[o]++;
			r->at[tenth][o]++;
		}
	}
	r->verdict = judge(r);
	return 0;
}

int flip_phase(const struct flip_io *io, uint32_t phys, uint32_t period_ns,
	       struct flip_phase *p)
{
	p->seen = true;
	p->smallest_ns = INT32_MAX;
	p->largest_ns = INT32_MIN;
	for (unsigned int i = 0; i < PHASE_ROUNDS; i++) {
		uint64_t start, load = 0, vsync = 0;
		int32_t after;

		if (flip_single(io, phys, &start) != 0) {
			return -1;
		}
		/* from the middle of a frame to the middle of the next */
		until(io, start + period_ns / 2u);
		io->lock(io->ctx);
		write_addr(io, phys);
		ask_load(io);
		io->wr(io->ctx, FLIP_REG_INT_STATUS, FLIP_INT_VSYNC);
		io->unlock(io->ctx);
		while ((load == 0u || vsync == 0u) && now(io) < start + period_ns * 3ull / 2u) {
			if (vsync == 0u && (rd(io, FLIP_REG_INT_STATUS) & FLIP_INT_VSYNC) != 0u) {
				vsync = now(io);
			}
			if (load == 0u && !pending(io)) {
				load = now(io);
			}
		}
		if (load == 0u || vsync == 0u) {
			p->seen = false;
			return 0;
		}
		after = (int32_t)((int64_t)vsync - (int64_t)load);
		if (after < p->smallest_ns) {
			p->smallest_ns = after;
		}
		if (after > p->largest_ns) {
			p->largest_ns = after;
		}
	}
	return 0;
}

/* Wait for the load until `deadline`; true, and when, once it is done. */
static bool load_by(const struct flip_io *io, uint64_t deadline, uint64_t *seen)
{
	do {
		if (!pending(io)) {
			*seen = now(io);
			return true;
		}
	} while (now(io) < deadline);
	return false;
}

int flip_late(const struct flip_io *io, uint32_t period_ns, enum flip_readback readback,
	      uint32_t first, uint32_t second, uint32_t lead_ns, uint32_t pairs, uint32_t *leads,
	      struct flip_late *l)
{
	uint64_t vsync;

	memset(l, 0, sizeof(*l));
	if (flip_single(io, second, &vsync) != 0) {
		return -1;
	}
	for (; l->pairs < pairs; l->pairs++) {
		const uint64_t at = late_write_at(vsync, period_ns, lead_ns);
		const uint64_t end = vsync + period_ns;
		uint64_t written;
		bool raced, done, split;

		until(io, vsync + period_ns / 4u);
		io->lock(io->ctx);
		write_addr(io, first);
		ask_load(io);
		io->unlock(io->ctx);

		until(io, at - LATE_GUARD_NS);
		io->lock(io->ctx);
		until(io, at);
		/* the same steps as in flip_pair */
		if (!pending(io)) {
			io->unlock(io->ctx);
			l->skipped++;
			if (flip_single(io, second, &vsync) != 0) {
				return -1;
			}
			continue;
		}
		write_addr(io, second);
		raced = !pending(io);
		written = now(io); /* the look brought the write in */
		ask_load(io);
		if (raced) {
			io->unlock(io->ctx);
			l->raced++;
			if (wait_load(io, &vsync) != 0) {
				return -1;
			}
			continue;
		}
		done = load_by(io, end + LATE_AFTER_NS, &vsync);
		io->unlock(io->ctx);
		if (!done) {
			done = load_by(io, end + period_ns / 4u, &vsync);
		}
		if (readback == FLIP_READS_ACTIVE && rd(io, FLIP_REG_ADDR_LOW) == first) {
			l->first_scanned++;
		}
		if (!done && wait_load(io, &vsync) != 0) {
			return -1;
		}
		leads[l->timed++] = late_lead(written, vsync, period_ns, &split);
		l->split += split ? 1u : 0u;
	}
	l->lead = late_summarise(leads, l->timed);
	return flip_single(io, second, NULL);
}

const char *flip_verdict_text(enum flip_verdict v)
{
	switch (v) {
	case FLIP_REPLACES:
		return "replaces";
	case FLIP_KEEPS_FIRST:
		return "keeps the first";
	case FLIP_MIXED:
		return "mixed";
	default:
		return "unknown";
	}
}

const char *flip_readback_text(enum flip_readback r)
{
	switch (r) {
	case FLIP_READS_ACTIVE:
		return "the scanned address";
	case FLIP_READS_WRITTEN:
		return "the last write";
	default:
		return "unclear";
	}
}
