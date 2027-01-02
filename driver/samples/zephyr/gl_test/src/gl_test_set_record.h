/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The words of a gl_test set's record (kind CASE, status CASE_SET;
 * driver/rust/src/board/record.rs, SetSummary::words) from the runner's
 * counters. Pure, so a host test compiles it (tests/mp2_gltest_set_record.rs).
 */
#ifndef GL_TEST_SET_RECORD_H
#define GL_TEST_SET_RECORD_H

#include <stdint.h>

#include <yakogl_record.h>

/* a case number in a set summary's field, CASE_SET_NONE when there is none */
static inline uint32_t gl_test_set_case(int c)
{
	if (c < 0) {
		return YK_RECORD_CASE_SET_NONE;
	}
	return (uint32_t)c < YK_RECORD_CASE_SET_NONE ? (uint32_t)c : YK_RECORD_CASE_SET_NONE - 1u;
}

/*
 * w1..w3 into w[0..2]. `total` is gl_test_total, the cases run: the runner has
 * already taken the skipped ones out of it (driver/tools/pvrlab/runner,
 * Tally::case), so `skipped` is not subtracted from it again.
 */
static inline void gl_test_set_words(int first_fail, int second_fail, int first_skip,
				     unsigned int skipped, unsigned int passed, unsigned int total,
				     uint32_t w[3])
{
	w[0] = gl_test_set_case(first_fail) << 16 | (skipped < 0xffu ? skipped : 0xffu) << 8 |
	       YK_RECORD_CASE_SET;
	w[1] = gl_test_set_case(second_fail) << 16 | (passed < 0xffffu ? passed : 0xffffu);
	w[2] = gl_test_set_case(first_skip) << 16 | (total < 0xffffu ? total : 0xffffu);
}

#endif /* GL_TEST_SET_RECORD_H */
