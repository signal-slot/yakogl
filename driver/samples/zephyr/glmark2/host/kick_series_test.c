/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * kick_series_test.c: the per-kick log (src/gm_kick_series.h) on the host:
 * the signal sets against the register header, an empty scene, the address
 * sets, the join by fence, a shared interrupt, kicks with no retire record, counter and fence
 * wraps, full stores and short buffers. Exit 1 on a difference.
 */
#include <stdio.h>
#include <string.h>

#define GM_KICK_SERIES_KICKS 8u
#include "gm_kick_series.h"
#include "state_hi.xml.h"

static int s_failed;
static struct gm_kick_series s;
static char line[GM_KICK_SERIES_LINE];

static void expect(const char *what, int ok)
{
	if (!ok) {
		printf("FAIL %s\n", what);
		s_failed = 1;
	}
}

static void expect_text(const char *what, const char *got, const char *want)
{
	if (strcmp(got, want) != 0) {
		printf("FAIL %s:\n  got  '%s'\n  want '%s'\n", what, got, want);
		s_failed = 1;
	}
}

static void expect_set(unsigned int i, const char *name, uint32_t mc, uint32_t sh, uint32_t tx)
{
	const struct gm_kick_set *g = gm_kick_set(i);

	expect(name, strcmp(g->name, name) == 0 && g->config2 == mc && g->config0 == sh &&
			     g->config1 ==
				     (tx | VIVS_MC_PROFILE_CONFIG1_RA_VALID_QUAD_COUNT_AFTER_EARLY_Z));
}

static void submit(uint32_t fence)
{
	const struct gc_kick_log k = {.fence = fence, .kick_id = fence + 100u};

	gm_kick_series_submit(&s, &k, 0u);
}

/* every counter reads `v`, in an array of the driver's size: a read past it is
 * an error in a sanitizer build */
static void retire(uint32_t fence, uint64_t sub_us, uint64_t ret_us, uint32_t kicks, uint32_t v)
{
	uint32_t c[GC_RETIRE_COUNTERS];

	for (unsigned int i = 0; i < GC_RETIRE_COUNTERS; i++) {
		c[i] = v;
	}
	gm_kick_series_retire(&s, fence, s.t0_ns + sub_us * 1000u, s.t0_ns + ret_us * 1000u, kicks, c);
}

static void start(uint32_t base)
{
	gm_kick_series_reset(&s);
	s.t0_ns = 5000000000u;
	for (unsigned int i = 0; i < GM_KICK_COUNTERS; i++) {
		s.base[i] = base;
	}
}

static uint32_t cyc(uint32_t i)
{
	return gm_kick_series_delta(&s, &s.r[s.s[i].retire], GM_KICK_CYC);
}

int main(void)
{
	expect_set(GM_KICK_SET_SH0, "SH0", VIVS_MC_PROFILE_CONFIG2_MC_SH0_READ_BANDWIDTH,
		   VIVS_MC_PROFILE_CONFIG0_SH_PS_INST_COUNTER,
		   VIVS_MC_PROFILE_CONFIG1_TX_MEM_READ_IN_8B_COUNT);
	expect_set(GM_KICK_SET_SH1, "SH1", VIVS_MC_PROFILE_CONFIG2_MC_SH1_READ_BANDWIDTH,
		   VIVS_MC_PROFILE_CONFIG0_SH_RENDERED_PIXEL_COUNTER,
		   VIVS_MC_PROFILE_CONFIG1_TX_MEM_READ_IN_8B_COUNT);
	expect_set(GM_KICK_SET_MMU, "MMU", VIVS_MC_PROFILE_CONFIG2_MC_MMU_READ_BANDWIDTH,
		   VIVS_MC_PROFILE_CONFIG0_SH_RENDERED_PIXEL_COUNTER,
		   VIVS_MC_PROFILE_CONFIG1_TX_MEM_READ_COUNT);
	expect_set(GM_KICK_SET_FE, "FE", VIVS_MC_PROFILE_CONFIG2_MC_FE_READ_BANDWIDTH,
		   VIVS_MC_PROFILE_CONFIG0_SH_VS_INST_COUNTER,
		   VIVS_MC_PROFILE_CONFIG1_TX_MEM_READ_IN_8B_COUNT);

	/* an empty scene: the first line only */
	start(0u);
	gm_kick_series_join(&s);
	expect("empty: head", gm_kick_series_head(line, sizeof(line), "[clear] <default>",
						  gm_kick_set(GM_KICK_SET_MMU), &s) == 0);
	expect_text("empty: head", line,
		    "glmark2-kick: [clear] <default>: set MMU (mc=MMU_READ_BANDWIDTH "
		    "sh=RENDERED_PIXEL tx=MEM_READ ra=VALID_QUAD_AFTER_EARLY_Z) kicks 0 stored 0 "
		    "left out 0, retired 0 left out 0, count 16 B");
	expect("empty: no line", gm_kick_series_line(line, sizeof(line), "x", &s, 0u) == -1);

	/* one kick, every field its own value */
	start(1000u);
	gm_kick_series_frame(&s);
	gm_kick_series_frame(&s);
	const struct gc_kick_log k = {
		.fence = 7, .vertices = 6000000000u, .kick_id = 9u, .slot = 3u,
		.stream_gpu = 0x80001000u, .stream_bytes = 4096u, .arena_gpu = 0x80100000u,
		.arena_bytes = 512u, .targets = 2u, .target_gpu = 0x81000000u, .target_w = 800u,
		.target_h = 600u, .draws = 5u, .clears = 1u, .vs_gpu = 0x82000000u, .vs_insts = 11u,
		.fs_gpu = 0x82001000u, .fs_insts = 22u, .largest_vertices = 6u,
		.addrs = {
			.depth_gpu = 0x83000000u, .index_gpu = 0x84000000u, .num_streams = 2u,
			.num_vs_textures = 1u, .num_fs_textures = 9u,
			.stream_gpu = {0x85000000u, 0x85000010u}, .vs_texture_gpu = {0x86000000u},
			.fs_texture_gpu = {1u, 2u, 3u, 4u, 5u, 6u, 7u, 8u},
		},
	};
	const uint32_t c[GC_RETIRE_COUNTERS] = {1001u, 1002u, 1003u, 1004u, 1005u, 1006u, 1007u, 1008u};

	gm_kick_series_submit(&s, &k, 77u);
	gm_kick_series_retire(&s, 7u, s.t0_ns + 20000u, s.t0_ns + 90999u, 1u, c);
	gm_kick_series_join(&s);
	expect("one: line", gm_kick_series_line(line, sizeof(line), "arm=on [terrain] <default>", &s, 0u) == 0);
	expect_text("one: line", line,
		    "glmark2-kick: arm=on [terrain] <default>: f=1 n=0 id=9 to=0x81000000/800x600 "
		    "targets=2 draws=5 clears=1 verts=6000000000 slot=3 cmd=0x80001000+4096 "
		    "arena=0x80100000+512 ring=77 vs=0x82000000/11 fs=0x82001000/22 ad=0 sub=20 "
		    "ret=90 busy=0 cyc=1 idle=2 rd=48 wr=64 mc=5 sh=6 tx=7 ra=8");
	/* nine fragment textures, room for eight: the count says so */
	expect("one: set", gm_kick_series_set_line(line, sizeof(line), "arm=on [terrain] <default>", &s, 0u) == 1);
	expect_text("one: set", line,
		    "glmark2-kick: arm=on [terrain] <default>: ad=0 vb=2:0x85000000,0x85000010 "
		    "ib=0x84000000 vt=1:0x86000000 ft=9:0x00000001,0x00000002,0x00000003,0x00000004,"
		    "0x00000005,0x00000006,0x00000007,0x00000008 zs=0x83000000");

	/* sets a, b, a, none, b: three of them, each printed by its first kick;
	 * what is not an address of the set does not make a new one */
	struct gc_kick_log b = k;
	const struct gc_kick_log none = {.fence = 1};

	b.addrs.vs_texture_gpu[0] += 64u;
	start(0u);
	gm_kick_series_submit(&s, &k, 0u);
	expect("sets: none before the join",
	       gm_kick_series_set_line(line, sizeof(line), "x", &s, 0u) == 0 &&
		       gm_kick_series_line(line, sizeof(line), "x", &s, 0u) == 0 &&
		       strstr(line, "ad=") == NULL);
	gm_kick_series_submit(&s, &b, 0u);
	struct gc_kick_log again = k;

	again.slot++;
	again.largest_vertices++;
	gm_kick_series_submit(&s, &again, 0u);
	gm_kick_series_submit(&s, &none, 0u);
	gm_kick_series_submit(&s, &b, 0u);
	gm_kick_series_join(&s);
	const uint32_t want_ad[] = {0u, 1u, 0u, 2u, 1u};
	const int want_line[] = {1, 1, 0, 1, 0};

	for (uint32_t i = 0; i < 5u; i++) {
		expect("sets: number", s.s[i].ad == want_ad[i]);
		expect("sets: printed once",
		       gm_kick_series_set_line(line, sizeof(line), "x", &s, i) == want_line[i]);
	}
	gm_kick_series_set_line(line, sizeof(line), "x", &s, 3u);
	expect_text("sets: no draw", line,
		    "glmark2-kick: x: ad=2 vb=0 ib=0x00000000 vt=0 ft=0 zs=0x00000000");
	expect("sets: no such kick", gm_kick_series_set_line(line, sizeof(line), "x", &s, 5u) == -1);

	/* frames and kicks in them; the set-up's kick 10 retires into the scene,
	 * after kick 11's submit; 12 and 13 share an interrupt (told out of
	 * order); 14 never retires, so 15 cannot say "not busy" and 16, behind
	 * 15, can say "busy"; the counters wrap at 11 */
	start(UINT32_MAX - 9u);
	gm_kick_series_frame(&s);
	submit(11u);
	submit(12u);
	gm_kick_series_frame(&s);
	submit(13u);
	submit(14u);
	submit(15u);
	submit(16u);
	retire(10u, 0u, 50u, 1u, UINT32_MAX - 4u);
	retire(11u, 40u, 60u, 1u, 15u);
	retire(13u, 65u, 100u, 2u, 115u);
	retire(12u, 61u, 100u, 2u, 115u);
	retire(15u, 200u, 300u, 1u, 120u);
	retire(16u, 250u, 400u, 1u, 121u);
	gm_kick_series_join(&s);
	expect("join: frames", s.s[1].frame == 0u && s.s[1].in_frame == 1u && s.s[2].frame == 1u &&
				       s.s[2].in_frame == 0u && s.s[5].in_frame == 3u);
	expect("join: records", s.s[0].retire == 1 && s.s[1].retire == 3 && s.s[2].retire == 2 &&
					s.s[3].retire == -1 && s.s[4].retire == 4);
	expect("join: busy", s.s[0].busy == '1' && s.s[1].busy == '0' && s.s[2].busy == '1' &&
				     s.s[3].busy == '?' && s.s[4].busy == '?' && s.s[5].busy == '1');
	expect("join: differences", cyc(0u) == 20u && cyc(1u) == 100u && cyc(2u) == 100u &&
					    cyc(4u) == 5u && cyc(5u) == 1u);
	expect("join: shared", gm_kick_series_line(line, sizeof(line), "x", &s, 2u) == 0 &&
				       strstr(line, " ra=100 shared=2") != NULL);
	expect("join: not shared", gm_kick_series_line(line, sizeof(line), "x", &s, 0u) == 0 &&
					   strstr(line, "shared") == NULL);
	expect("join: no record", gm_kick_series_line(line, sizeof(line), "x", &s, 3u) == 0 &&
					  strstr(line, "/0 ad=0 no retire record") != NULL &&
					  strstr(line, "cyc=") == NULL);

	/* fences across the 32-bit wrap */
	start(0u);
	submit(1u);
	retire(UINT32_MAX, 0u, 30u, 1u, 1u);
	retire(1u, 10u, 40u, 1u, 2u);
	gm_kick_series_join(&s);
	expect("fence wrap", s.s[0].retire == 1 && s.s[0].busy == '1');

	/* more kicks than the stores hold: the first stay, the rest are counted */
	start(0u);
	gm_kick_series_frame(&s);
	for (uint32_t i = 1; i <= GM_KICK_SERIES_RETIRES + 2u; i++) {
		submit(i);
		retire(i, i * 10u, i * 10u + 5u, 1u, i);
	}
	gm_kick_series_join(&s);
	expect("full: submits", s.submits == GM_KICK_SERIES_KICKS && s.submits_left_out == 34u);
	expect("full: retires", s.retires == GM_KICK_SERIES_RETIRES && s.retires_left_out == 2u);
	expect("full: last", s.s[GM_KICK_SERIES_KICKS - 1u].retire == (int32_t)GM_KICK_SERIES_KICKS - 1);
	expect("full: no line", gm_kick_series_line(line, sizeof(line), "x", &s, GM_KICK_SERIES_KICKS) == -1);
	gm_kick_series_head(line, sizeof(line), "x", gm_kick_set(GM_KICK_SET_FE), &s);
	expect("full: head",
	       strstr(line, " kicks 42 stored 8 left out 34, retired 42 left out 2, count 16 B") != NULL);

	/* the widest values fit a line under a long name */
	memset(&s.s[0].k, 0xff, sizeof(s.s[0].k));
	s.s[0].frame = s.s[0].in_frame = s.s[0].ring = UINT32_MAX;
	s.s[0].ad = UINT32_MAX - 1u;
	s.s[0].ad_by = 0u;
	s.t0_ns = 0u;
	s.r[0].submit_ns = s.r[0].retire_ns = UINT64_MAX;
	s.r[0].kicks = UINT32_MAX;
	memset(s.r[0].c, 0xff, sizeof(s.r[0].c));
	char name[301];

	memset(name, 'n', sizeof(name) - 1u);
	name[sizeof(name) - 1u] = '\0';
	expect("widest: fits", gm_kick_series_line(line, sizeof(line), name, &s, 0u) == 0);

	/* every shorter buffer is refused */
	const size_t whole = strlen(line);

	for (size_t n = 1; n <= whole; n++) {
		expect("short: refused", gm_kick_series_line(line, n, name, &s, 0u) == -1);
	}
	expect("widest: set fits", gm_kick_series_set_line(line, sizeof(line), name, &s, 0u) == 1);
	const size_t whole_set = strlen(line);

	expect("widest: the set is shorter", whole_set < whole);
	for (size_t n = 1; n <= whole_set; n++) {
		expect("short: set refused",
		       gm_kick_series_set_line(line, n, name, &s, 0u) == -1);
	}
	expect("short: no head", gm_kick_series_head(line, 40u, "x", gm_kick_set(0u), &s) == -1);

	printf("kick_series_test: %s\n", s_failed ? "FAILED" : "ok");
	return s_failed;
}
