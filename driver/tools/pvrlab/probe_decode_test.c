// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
/* Host selftest of gl_test_probe_decode.inc (case 246's outcome
 * classification). Build and run:
 *
 *   gcc -std=c99 -Wall -Werror -O2 driver/tools/pvrlab/probe_decode_test.c -o $TMPDIR/pdt && $TMPDIR/pdt
 *
 * Prints "probe_decode_test: N ok, 0 failed" and exits 0 when all pass.
 */
#include <stdio.h>
#include <string.h>

#include "gl_test_probe_decode.inc"

static int ok, failed;

#define CHECK(cond)                                                          \
	do {                                                                 \
		if (cond) {                                                  \
			ok++;                                                \
		} else {                                                     \
			failed++;                                            \
			printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond); \
		}                                                            \
	} while (0)

/* one synthetic readback per outcome code */
static struct tsp_readback base(void)
{
	struct tsp_readback r;

	memset(&r, 0, sizeof r);
	r.arm = 1;
	r.steps_done = 3;
	r.k0_ok = 1;
	r.t_first_bad = TSP_NOT_FOUND;
	r.first_idx = TSP_NOT_FOUND;
	return r;
}

static void test_case243(void)
{
	struct tsp_readback r;
	uint32_t w[3], x;

	r = base();
	r.timeouts = 1;
	r.guard_changed = 2; /* HANG wins over every line below */
	CHECK(tsp_classify(&r) == TSP_HANG);

	r = base();
	r.guard_changed = 1;
	r.k0_ok = 0; /* GUARD wins over NO_CONTROL */
	CHECK(tsp_classify(&r) == TSP_GUARD);
	r = base();
	r.s_changed = 1;
	CHECK(tsp_classify(&r) == TSP_GUARD);

	r = base();
	r.k0_ok = 0;
	r.t_first_bad = 0;
	CHECK(tsp_classify(&r) == TSP_NO_CONTROL);

	r = base();
	r.t_first_bad = 17;
	r.n_clear = TSP_N;
	CHECK(tsp_classify(&r) == TSP_FILL_MISS);

	r = base();
	r.n_clear = TSP_N;
	CHECK(tsp_classify(&r) == TSP_YES);

	r = base();
	r.n_detile = TSP_N;
	CHECK(tsp_classify(&r) == TSP_IGNORED);

	r = base();
	r.n_dead = TSP_N;
	CHECK(tsp_classify(&r) == TSP_NO_WRITE);

	r = base();
	r.n_clear = 2048;
	r.n_detile = 2048;
	CHECK(tsp_classify(&r) == TSP_MIXED);
	r = base();
	CHECK(tsp_classify(&r) == TSP_MIXED);

	/* page words */
	r = base();
	r.n_clear = TSP_N;
	r.crc = 0x12345678u;
	r.guard_changed = 0;
	r.t_first_bad = TSP_NOT_FOUND;
	tsp_pack_p(&r, w);
	CHECK(w[0] == (TSP_YES | 1u << 4 | 3u << 8));
	CHECK(w[1] == 0x12345678u);
	CHECK(w[2] == (TSP_N << 16));
	tsp_pack_x(&r, w);
	CHECK(w[0] == 0xffffffffu);
	CHECK(w[1] == TSP_C);
	CHECK(w[2] == 0xffff0000u);
	r = base();
	r.n_clear = 100;
	r.n_detile = 200;
	r.timeouts = 2;
	r.first_idx = 33;
	r.first_val = 0xa5000021u;
	r.t_first_bad = 5;
	r.guard_changed = 9;
	tsp_pack_p(&r, w);
	CHECK(w[0] == (TSP_HANG | 1u << 4 | 3u << 8 | 2u << 16));
	CHECK(w[2] == (100u << 16 | 200u));
	tsp_pack_x(&r, w);
	CHECK(w[0] == (33u << 16 | 0x0021u));
	CHECK(w[2] == (5u << 16 | 9u));
	r.k3_map = 0x55;
	r.k3_nibble_order = 1;
	r.k3_crc = 0xdeadc0deu;
	r.k3_n_clear = 2048;
	r.k3_n_detile = 2048;
	tsp_pack_k3(&r, w);
	CHECK(w[0] == (0x55u | 1u << 8));
	CHECK(w[1] == 0xdeadc0deu);
	CHECK(w[2] == (2048u << 16 | 2048u));

	/* detile(B) and K3's expected map (gc-ts-probe.md, "What K3 expects") */
	CHECK(tsp_detile_expect(PD_TILED4, 0) == 0xa5000000u);
	CHECK(tsp_detile_expect(PD_TILED4, 4) == 0xa5000010u);
	CHECK(tsp_detile_expect(PD_TILED4, 64) == 0xa5000004u);
	CHECK(tsp_k3_expected_map(PD_TILED4, 128, 1) == 0x55u);
	CHECK(tsp_k3_expected_map(PD_TILED4, 128, 0) == 0xaau);
	CHECK(tsp_k3_expected_map(PD_TILED4, 256, 1) == 0x33u);
	CHECK(tsp_k3_expected_map(PD_TILED4, 256, 0) == 0xccu);
	x = tsp_k3_expected_map(PD_SUPER_DRM, 128, 1);
	CHECK(x == 0xffu); /* each (8k, 0) starts a 128-dword group: always an even granule */
}

int main(void)
{
	test_case243();
	printf("probe_decode_test: %d ok, %d failed\n", ok, failed);
	return failed ? 1 : 0;
}
