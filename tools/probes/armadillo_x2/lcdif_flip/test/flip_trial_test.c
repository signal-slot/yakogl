/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * src/flip_trial.c on a model of the LCDIFv3's shadow load, one behaviour per
 * case: the probe must name each hardware for what it is.
 */
#include <stdio.h>

#include "lcdif_model.h"

static int failed;

static void check(const char *name, enum hw hw, bool reads_written, int want_rc,
		  enum flip_verdict want)
{
	struct model m = model(hw, reads_written);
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
