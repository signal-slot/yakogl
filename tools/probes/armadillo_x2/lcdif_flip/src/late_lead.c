/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
#include <stdlib.h>

#include "late_lead.h"

uint64_t late_write_at(uint64_t vsync, uint32_t period, uint32_t lead)
{
	return vsync + period - (lead < period ? lead : period);
}

uint32_t late_lead(uint64_t written, uint64_t seen, uint32_t period, bool *split)
{
	uint64_t lead = seen > written ? seen - written : 0u;

	*split = lead > period / 2u;
	if (*split) {
		lead = lead > period ? lead - period : 0u;
	}
	return (uint32_t)lead;
}

static int by_size(const void *a, const void *b)
{
	const uint32_t x = *(const uint32_t *)a, y = *(const uint32_t *)b;

	return (x > y) - (x < y);
}

struct late_summary late_summarise(uint32_t *leads, size_t n)
{
	struct late_summary s = {0u, 0u, 0u};

	if (n != 0u) {
		qsort(leads, n, sizeof(leads[0]), by_size);
		s.smallest = leads[0];
		s.middle = leads[(n - 1u) / 2u];
		s.largest = leads[n - 1u];
	}
	return s;
}

uint32_t late_pairs(uint32_t seconds, uint32_t period, uint32_t max)
{
	const uint64_t n = period != 0u ? seconds * 1000000000ull / period : 0u;

	return n < max ? (uint32_t)n : max;
}
