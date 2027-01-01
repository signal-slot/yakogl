// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
/* ---- case 246 tsprobe (docs/notes/gc-ts-probe.md) ------------------------
 * Included by gl_test.c after the other case files. The note designed it as
 * case 243; that number had gone to divmix, so it is 246 here. The page tags
 * are the note's.
 *
 * 246 tsprobe  the tile-status probe with the MMU off, "Part (iii)": one arm
 *              a boot (gl_test_tsprobe_arm, 0..3), run by the library's hook
 *              gc_debug_ts_probe (src/vivante/ts.rs): K0 the control resolve,
 *              K1 the TS fill, K2 the TS-sourced resolve, K3 the pattern
 *              resolve after a YES, each one kick of its own waited on with a
 *              2 s bound. No picture. The hook's readback (struct
 *              tsp_readback) is classified and packed here by
 *              gl_test_probe_decode.inc; the pages are tags 0xd0 + arm (the
 *              outcome), 0xd4 + arm (K3, only after YES) and 0xd8 + arm (the
 *              first difference).
 *
 * PASS means the arm ran to its end and the C twin read the hook's words
 * alike, whatever the outcome code says; FAIL means a step could not run (the
 * hook's negative code is the check's got) or the two decodes differ. The
 * answer is in the pages and in the console lines "gl_test: tsprobe: ...".
 *
 * It needs a Vivante GPU, the test knobs and the sample option that builds it
 * (CONFIG_GL_TEST_GC_TS_PROBE, or GL_TEST_TS_PROBE on a host build); without
 * them it SKIPs by name. The image's main sets gl_test_tsprobe_arm, on the
 * Armadillo-X2 from the selector (GC_RESULT_PERF_SEL | tag), on the
 * STM32MP257F-DK from CONFIG_GL_TEST_MP2_TS_PROBE_ARM, and the hook below (a
 * PROGRESS record before each kick). The words are right for both parts: their
 * database rows agree on every bit ts.rs is written from (FastClear,
 * CACHE128B256BPERLINE, CorrectAutoDisable1, no DEC400, no BLT engine, one
 * pixel pipe).
 */
#include "gl_test_probe_decode.inc"

/* The arm to run, 0..3. */
unsigned int gl_test_tsprobe_arm;
/* Optional: write a PROGRESS record (`where`) before a kick that may hang. */
void (*gl_test_probe_progress)(uint32_t where);

#define TSPROBE_PAGES 3u /* 0xd0 / 0xd4 / 0xd8 + arm */

static struct {
	uint32_t taken;                  /* bit p: page p of the case below exists */
	uint32_t base;                   /* 0xd0 */
	uint32_t arm;                    /* the arm the pages are of */
	uint32_t w[TSPROBE_PAGES][3];
} s_tsp_rec;

/* One page of the last run of case 246: tag 0xd0..0xdb, w[0..2] the record's
 * w1..w3. 0 if the page exists, -1 if not (the case did not run that arm, or
 * K3 did not run). */
int gl_test_tsprobe_page(unsigned int tag, uint32_t *w)
{
	unsigned int p;

	w[0] = w[1] = w[2] = 0;
	if (s_tsp_rec.taken == 0 || tag < s_tsp_rec.base || tag >= s_tsp_rec.base + 4u * TSPROBE_PAGES)
		return -1;
	p = (tag - s_tsp_rec.base) / 4u;
	if ((tag & 3u) != s_tsp_rec.arm || !(s_tsp_rec.taken & (1u << p)))
		return -1;
	memcpy(w, s_tsp_rec.w[p], sizeof(s_tsp_rec.w[p]));
	return 0;
}

#if defined(CONFIG_GL_TEST_GC_TS_PROBE) || defined(GL_TEST_TS_PROBE)
#define GL_TEST_TSPROBE 1
#endif

#if defined(GL_TEST_VIVANTE) && defined(GL_TEST_KNOBS) && defined(GL_TEST_TSPROBE)
/* src/vivante/ts.rs, the `test-knobs` hook */
extern int gc_debug_ts_probe(uint32_t arm, struct tsp_readback *out, uint32_t out_bytes,
			     void (*progress)(uint32_t step));

static void tsprobe_keep(uint32_t base, uint32_t arm, unsigned int p, const uint32_t w[3])
{
	if (s_tsp_rec.base != base || s_tsp_rec.arm != arm)
		s_tsp_rec.taken = 0;
	s_tsp_rec.base = base;
	s_tsp_rec.arm = arm;
	memcpy(s_tsp_rec.w[p], w, sizeof(s_tsp_rec.w[p]));
	s_tsp_rec.taken |= 1u << p;
	pr_info("gl_test: tsprobe: page 0x%02x %08x %08x %08x\n",
		(unsigned)(base + 4u * p + arm), (unsigned)w[0], (unsigned)w[1], (unsigned)w[2]);
}

static uint32_t s_tsp_where; /* 0x200 | arm << 4 */

static void tsprobe_progress(uint32_t step)
{
	if (gl_test_probe_progress)
		gl_test_probe_progress(s_tsp_where | step);
}

static const char *const tsp_code_name[16] = {
	[TSP_GUARD] = "GUARD", [TSP_NO_CONTROL] = "NO_CONTROL", [TSP_FILL_MISS] = "FILL_MISS",
	[TSP_YES] = "YES", [TSP_IGNORED] = "IGNORED", [TSP_NO_WRITE] = "NO_WRITE",
	[TSP_MIXED] = "MIXED", [TSP_HANG] = "HANG",
};

static const char *code_name(const char *const *t, uint32_t c)
{
	return c < 16u && t[c] ? t[c] : "?";
}
#endif

static int case_tsprobe(void)
{
#if defined(GL_TEST_VIVANTE) && defined(GL_TEST_KNOBS) && defined(GL_TEST_TSPROBE)
	static struct tsp_readback rb;
	const uint32_t arm = gl_test_tsprobe_arm & 3u;
	uint32_t w[3], code;
	int rc;
	bool ok;

	memset(&rb, 0, sizeof(rb));
	s_tsp_rec.taken = 0;
	s_tsp_where = 0x200u | arm << 4;
	/* the hook waits for the back end's kicks too; nothing is drawn here */
	glFinish();
	rc = gc_debug_ts_probe(arm, &rb, (uint32_t)sizeof(rb), tsprobe_progress);
	/* check 1: got = the hook's refusal (minus its code), 0 when it ran */
	if (!expect_u32("tsprobe: the hook ran every step it could", rc < 0 ? (uint32_t)-rc : 0u, 0u)) {
		pr_info("gl_test: tsprobe: arm %u: the hook could not run a step (%d)\n", (unsigned)arm, rc);
		return -1;
	}
	code = tsp_classify(&rb);
	tsp_pack_p(&rb, w);
	tsprobe_keep(TSP_TAG_P, arm, 0, w);
	if (rb.k3_present) {
		tsp_pack_k3(&rb, w);
		tsprobe_keep(TSP_TAG_P, arm, 1, w);
	}
	tsp_pack_x(&rb, w);
	tsprobe_keep(TSP_TAG_P, arm, 2, w);
	pr_info("gl_test: tsprobe: arm %u: %s (code %u), %u steps, %u fence timeouts, %u guard dwords changed, "
		"K2 C %u B %u dead %u of 4096\n", (unsigned)arm, code_name(tsp_code_name, code), (unsigned)code,
		(unsigned)rb.steps_done, (unsigned)rb.timeouts, (unsigned)rb.guard_changed, (unsigned)rb.n_clear,
		(unsigned)rb.n_detile, (unsigned)rb.n_dead);
	if (rb.k3_present)
		pr_info("gl_test: tsprobe: arm %u: K3 row-0 map 0x%02x (expected 0x%02x low nibble first), "
			"nibble order 0x%02x\n", (unsigned)arm, (unsigned)rb.k3_map,
			(unsigned)tsp_k3_expected_map(arm == 3u ? PD_SUPER_DRM : PD_TILED4, arm == 2u ? 256u : 128u, 1),
			(unsigned)rb.k3_nibble_order);
	/* check 2: the C twin classifies the record as the library did */
	ok = expect_u32("tsprobe: the C twin's code is the hook's", code, (uint32_t)rc);
	return ok ? 0 : -1;
#elif defined(GL_TEST_VIVANTE)
	pr_info("gl_test: case 246 tsprobe: SKIP (needs CONFIG_YAKOGL_TEST_KNOBS and CONFIG_GL_TEST_GC_TS_PROBE)\n");
	return -3;
#else
	pr_info("gl_test: case 246 tsprobe: SKIP (the GC7000's tile status)\n");
	return -3;
#endif
}
