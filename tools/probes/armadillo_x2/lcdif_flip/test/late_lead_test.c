/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The late arms: src/late_lead.c with plain numbers, then flip_late and
 * flip_phase of src/flip_trial.c on the model controller.
 */
#include <stdio.h>

#include "lcdif_model.h"

#define PAIRS 120u

static int failed;

static void expect(bool ok, const char *what)
{
	printf("%s %s\n", ok ? "ok  " : "FAIL", what);
	failed += ok ? 0 : 1;
}

static void arithmetic(void)
{
	uint32_t odd[] = {30u, 10u, 20u}, even[] = {40u, 10u, 30u, 20u}, one[] = {7u};
	struct late_summary s;
	bool split;

	expect(late_write_at(1000000u, 16666667u, 5000u) == 17661667u, "write 5 us before the VSYNC");
	expect(late_write_at(100u, 1000u, 2000u) == 100u, "a lead longer than the frame");

	expect(late_lead(995000u, 1000000u, 16666667u, &split) == 5000u && !split, "lead");
	expect(late_lead(995000u, 17666667u, 16666667u, &split) == 5000u && split,
	       "lead of a load asked again after the VSYNC");
	/* the clear can be seen a little early against the measured frame */
	expect(late_lead(995000u, 995000u + 16666000u, 16666667u, &split) == 0u && split,
	       "a split lead never wraps");
	expect(late_lead(1000u, 1000u, 16666667u, &split) == 0u && !split, "no lead");

	s = late_summarise(odd, 3u);
	expect(s.smallest == 10u && s.middle == 20u && s.largest == 30u, "summary of three");
	s = late_summarise(even, 4u);
	expect(s.smallest == 10u && s.middle == 20u && s.largest == 40u, "summary of four");
	s = late_summarise(one, 1u);
	expect(s.smallest == 7u && s.middle == 7u && s.largest == 7u, "summary of one");
	s = late_summarise(one, 0u);
	expect(s.smallest == 0u && s.middle == 0u && s.largest == 0u, "summary of none");

	expect(late_pairs(10u, 16666667u, 1800u) == 599u, "pairs in 10 s");
	expect(late_pairs(15u, 1000000u, 1800u) == 1800u, "pairs stay in the array");
	expect(late_pairs(10u, 0u, 1800u) == 0u, "no frame, no pair");
}

/* One arm on a model: the counts, and the frames that showed FIRST. */
static void arm(const char *name, struct model m, uint32_t lead_us, bool late_load)
{
	const struct flip_io io = {m_rd, m_wr, m_now, m_nop, m_nop, &m};
	const enum flip_readback rb = m.reads_written ? FLIP_READS_WRITTEN : FLIP_READS_ACTIVE;
	uint32_t leads[PAIRS], period, scanned;
	struct flip_late l = {0};
	int rc = flip_period(&io, SECOND, &period);
	bool ok;

	m.first_frames = 0;
	if (rc == 0) {
		rc = flip_late(&io, period, rb, FIRST, SECOND, lead_us * 1000u, PAIRS, leads, &l);
	}
	ok = rc == 0 && l.pairs == PAIRS && l.timed + l.raced + l.skipped == PAIRS;
	ok = ok && l.lead.smallest <= l.lead.middle && l.lead.middle <= l.lead.largest;
	/* the steps of the write, and one poll of the load, move it a little */
	ok = ok && l.lead.largest <= lead_us * 1000u + 4u * m.access_ns;
	ok = ok && l.lead.smallest + 8u * m.access_ns >= (l.timed != 0u ? lead_us * 1000u : 0u);
	scanned = late_load ? l.timed : 0u;
	ok = ok && l.first_scanned == (m.reads_written ? 0u : scanned);
	/* what the README says about red: one frame for each late load, at most
	 * one for each raced or skipped pair */
	ok = ok && m.first_frames >= scanned && m.first_frames <= scanned + l.raced + l.skipped;
	/* nothing but slow accesses may race here */
	ok = ok && (m.access_ns > 250u || l.timed == PAIRS);
	ok = ok && (m.access_ns <= 250u || lead_us > 5u || l.raced + l.skipped + l.split != 0u);
	ok = ok && m.active == SECOND;
	printf("%s %s, %u us: rc %d, lead %u/%u/%u ns; timed %u split %u raced %u skipped %u; first "
	       "scanned %u, on the screen %u\n",
	       ok ? "ok  " : "FAIL", name, lead_us, rc, l.lead.smallest, l.lead.middle, l.lead.largest,
	       l.timed, l.split, l.raced, l.skipped, l.first_scanned, m.first_frames);
	failed += ok ? 0 : 1;
}

static void phase(const char *name, uint64_t after_ns, bool no_flag)
{
	struct model m = model(HW_REPLACES, true);
	const struct flip_io io = {m_rd, m_wr, m_now, m_nop, m_nop, &m};
	struct flip_phase p;
	bool ok;

	m.t = PERIOD; /* so that the flag's own time never goes below 0 */
	m.vsync_after_ns = after_ns;
	m.no_vsync_flag = no_flag;
	ok = flip_phase(&io, SECOND, (uint32_t)PERIOD, &p) == 0 && p.seen == !no_flag;
	if (ok && p.seen) {
		const int64_t want = after_ns > PERIOD / 2u ? (int64_t)after_ns - (int64_t)PERIOD
							    : (int64_t)after_ns;

		ok = p.smallest_ns <= p.largest_ns && p.smallest_ns >= want - 2000 &&
		     p.largest_ns <= want + 2000;
	}
	expect(ok, name);
}

int main(void)
{
	arithmetic();
	phase("the VSYNC flag 40 us after the load", 40000u, false);
	phase("the VSYNC flag 40 us before the load", PERIOD - 40000u, false);
	phase("no VSYNC flag", 0u, true);
	for (unsigned int i = 0; i < FLIP_LATE_ARMS; i++) {
		const uint32_t us = flip_late_arm_us[i];
		struct model m = model(HW_REPLACES, false);

		arm("replaces", m, us, false);
		m.reads_written = true;
		arm("replaces, blind registers", m, us, false);
		for (m.access_ns = 1000u; m.access_ns <= 2500u; m.access_ns += 500u) {
			arm("replaces, slow accesses", m, us, false);
		}
		m = model(HW_EARLY, false);
		m.early_ns = 30000u;
		arm("takes the address 30 us early", m, us, us < 30u);
		m.reads_written = true;
		arm("takes it early, blind registers", m, us, us < 30u);
	}
	return failed != 0;
}
