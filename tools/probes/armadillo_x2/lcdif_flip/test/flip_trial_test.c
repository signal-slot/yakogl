/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * src/flip_trial.c on a model of the LCDIFv3's shadow load, one behaviour per
 * case: the probe must name each hardware for what it is.
 */
#include <stdio.h>

#include "flip_trial.h"

#define PERIOD 16666667ull
#define BASE   0x80000000u
#define FIRST  0x80800000u
#define SECOND 0x81000000u

enum hw {
	HW_REPLACES,
	HW_KEEPS,      /* an address written while a load is pending is dropped */
	HW_QUEUES,     /* it is loaded one frame after the pending one */
	HW_SOMETIMES,  /* it is dropped in the last third of the frame */
	HW_LOSES,      /* it cancels the load: neither address comes */
	HW_STOPPED,    /* no pixel clock */
};

struct model {
	enum hw hw;
	bool reads_written;
	uint64_t t, frame;
	uint32_t ctrl5, written, pend, queued, active;
	bool has_queued;
};

static void step(struct model *m)
{
	m->t += 250u; /* one access */
	if (m->hw == HW_STOPPED || m->t / PERIOD == m->frame) {
		return;
	}
	m->frame = m->t / PERIOD;
	if ((m->ctrl5 & FLIP_SHADOW_LOAD) == 0u) {
		return;
	}
	m->active = m->pend;
	m->ctrl5 &= ~FLIP_SHADOW_LOAD;
	if (m->has_queued) {
		m->pend = m->queued;
		m->has_queued = false;
		m->ctrl5 |= FLIP_SHADOW_LOAD;
	}
}

static uint32_t m_rd(void *ctx, uint32_t off)
{
	struct model *m = ctx;

	step(m);
	return off == FLIP_REG_CTRL5 ? m->ctrl5 : m->reads_written ? m->written : m->active;
}

static void m_wr(void *ctx, uint32_t off, uint32_t v)
{
	struct model *m = ctx;

	step(m);
	if (off == FLIP_REG_CTRL5) {
		m->ctrl5 = v;
		return;
	}
	m->written = v;
	if ((m->ctrl5 & FLIP_SHADOW_LOAD) != 0u) {
		switch (m->hw) {
		case HW_KEEPS:
			return;
		case HW_QUEUES:
			m->queued = v;
			m->has_queued = true;
			return;
		case HW_SOMETIMES:
			if (m->t % PERIOD > PERIOD * 2u / 3u) {
				return;
			}
			break;
		case HW_LOSES:
			m->pend = m->active;
			return;
		default:
			break;
		}
	}
	m->pend = v;
}

static uint64_t m_now(void *ctx)
{
	struct model *m = ctx;

	step(m);
	return m->t;
}

static void m_nop(void *ctx)
{
	(void)ctx;
}

static int failed;

static void check(const char *name, enum hw hw, bool reads_written, int want_rc,
		  enum flip_verdict want)
{
	struct model m = {.hw = hw, .reads_written = reads_written, .ctrl5 = 0x89000000u,
			  .written = BASE, .pend = BASE, .active = BASE};
	const struct flip_io io = {m_rd, m_wr, m_now, m_nop, m_nop, &m};
	struct flip_result r;
	const int rc = flip_run(&io, BASE, FIRST, SECOND, 2, &r);
	uint32_t n = 0, at = 0;
	bool ok = rc == want_rc && r.verdict == want;

	for (unsigned int o = 0; o < FLIP_O_COUNT; o++) {
		n += r.n[o];
		for (unsigned int i = 0; i < FLIP_TENTHS; i++) {
			at += r.at[i][o];
		}
	}
	if (reads_written) {
		ok = ok && n == 0u && r.readback == FLIP_READS_WRITTEN;
	} else if (rc == 0) {
		ok = ok && n == 2u * FLIP_FIRST_POSITIONS * FLIP_SECOND_POSITIONS && at == n;
		/* the period is the model's, and most pairs are judged */
		ok = ok && r.period_ns / 1000u == PERIOD / 1000u;
		ok = ok && r.n[FLIP_O_RACED] + r.n[FLIP_O_SKIPPED] < n / 2u;
		ok = ok && (hw != HW_QUEUES || r.queued == r.n[FLIP_O_KEPT]);
	}
	printf("%s %s: rc %d, %s; replaced %u kept %u other %u raced %u skipped %u, queued %u late "
	       "%u lost %u\n",
	       ok ? "ok  " : "FAIL", name, rc, flip_verdict_text(r.verdict), r.n[FLIP_O_REPLACED],
	       r.n[FLIP_O_KEPT], r.n[FLIP_O_OTHER], r.n[FLIP_O_RACED], r.n[FLIP_O_SKIPPED], r.queued,
	       r.late, r.raced_lost);
	failed += ok ? 0 : 1;
}

int main(void)
{
	check("replaces", HW_REPLACES, false, 0, FLIP_REPLACES);
	check("keeps the first", HW_KEEPS, false, 0, FLIP_KEEPS_FIRST);
	check("queues the second", HW_QUEUES, false, 0, FLIP_KEEPS_FIRST);
	check("depends on the time", HW_SOMETIMES, false, 0, FLIP_MIXED);
	check("loses both", HW_LOSES, false, 0, FLIP_MIXED);
	/* a register that reads the last write must never give a verdict */
	check("replaces, blind registers", HW_REPLACES, true, 0, FLIP_UNKNOWN);
	check("keeps, blind registers", HW_KEEPS, true, 0, FLIP_UNKNOWN);
	check("no frames", HW_STOPPED, false, -1, FLIP_UNKNOWN);
	return failed != 0;
}
