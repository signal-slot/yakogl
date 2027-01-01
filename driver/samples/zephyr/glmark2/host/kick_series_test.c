/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * kick_series_test.c: the per-kick log (src/gm_kick_series.h) on the host:
 * the signal sets against the register header's names, the join of submits
 * and retirements by fence, kicks that share an interrupt, a counter wrap, a
 * kick with no retirement, a full store, the widest values and short buffers.
 * Exit 1 on a difference.
 */
#include <stdio.h>
#include <string.h>

#define GM_KICK_SERIES_KICKS 8u
#include "gm_kick_series.h"
#include "hw/state_hi.xml.h"

static int s_failed;
static struct gm_kick_series s;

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
		printf("FAIL %s:\n got '%s'\nwant '%s'\n", what, got, want);
		s_failed = 1;
	}
}

static void submit(uint32_t fence, uint32_t frame, uint32_t nr)
{
	const struct gc_kick_log k = {
		.fence = fence, .target_gpu = 0xb1000000u, .stream_gpu = 0xb2000000u,
		.arena_gpu = 0xb3000000u, .vs_gpu = 0xb4000000u, .fs_gpu = 0xb5000000u,
		.target_w = 800u, .target_h = 600u, .kick_id = fence - 100u, .slot = fence % 4u,
		.stream_bytes = 4096u, .arena_bytes = 512u, .draws = 2u, .clears = 1u,
		.passes = 1u, .vertices = 300u, .vs_instrs = 20u, .fs_instrs = 30u,
	};

	gm_kick_series_submit(&s, &k, frame, nr, 10u * fence);
}

/* every counter at `c` times its number plus one */
static void retire(uint32_t fence, uint64_t submit_us, uint64_t retire_us, uint16_t index,
		   uint16_t of, uint32_t c)
{
	struct gm_kick_retire r = {
		.submit_ns = submit_us * 1000u, .retire_ns = retire_us * 1000u, .fence = fence,
		.index = index, .of = of,
	};

	for (uint32_t i = 0; i < GM_KICK_COUNTERS; i++) {
		r.c[i] = c * (i + 1u);
	}
	gm_kick_series_retire(&s, &r);
}

static void line_is(const char *what, uint32_t i, const char *want)
{
	char line[GM_KICK_SERIES_LINE];

	expect(what, gm_kick_series_line(line, sizeof(line), "x", &s, i, 1000000u) == 1);
	expect_text(what, line, want);
}

static void sets(void)
{
	/* set, CONFIG2's MC signal, CONFIG0's SH signal, CONFIG1's TX signal */
	static const uint32_t want[GM_KICK_SETS][3] = {
		[GM_KICK_SET_SH0] = {VIVS_MC_PROFILE_CONFIG2_MC_SH0_READ_BANDWIDTH,
				     VIVS_MC_PROFILE_CONFIG0_SH_PS_INST_COUNTER,
				     VIVS_MC_PROFILE_CONFIG1_TX_MEM_READ_IN_8B_COUNT},
		[GM_KICK_SET_SH1] = {VIVS_MC_PROFILE_CONFIG2_MC_SH1_READ_BANDWIDTH,
				     VIVS_MC_PROFILE_CONFIG0_SH_RENDERED_PIXEL_COUNTER,
				     VIVS_MC_PROFILE_CONFIG1_TX_MEM_READ_IN_8B_COUNT},
		[GM_KICK_SET_MMU] = {VIVS_MC_PROFILE_CONFIG2_MC_MMU_READ_BANDWIDTH,
				     VIVS_MC_PROFILE_CONFIG0_SH_RENDERED_PIXEL_COUNTER,
				     VIVS_MC_PROFILE_CONFIG1_TX_MEM_READ_COUNT},
		[GM_KICK_SET_FE] = {VIVS_MC_PROFILE_CONFIG2_MC_FE_READ_BANDWIDTH,
				    VIVS_MC_PROFILE_CONFIG0_SH_VS_INST_COUNTER,
				    VIVS_MC_PROFILE_CONFIG1_TX_MEM_READ_IN_8B_COUNT},
	};

	for (unsigned int i = 0; i < GM_KICK_SETS; i++) {
		const struct gm_kick_set *set = gm_kick_set(i);

		expect(set->name, set->config2 == want[i][0] && set->config0 == want[i][1] &&
					  set->config1 ==
						  (want[i][2] |
						   VIVS_MC_PROFILE_CONFIG1_RA_VALID_QUAD_COUNT_AFTER_EARLY_Z));
	}
	expect("no such set", gm_kick_set(GM_KICK_SETS) == NULL);
}

int main(void)
{
	char line[GM_KICK_SERIES_LINE];
	const struct gm_kick_set *set = gm_kick_set(GM_KICK_SET_SH0);

	sets();

	/* an empty scene: the first line only */
	gm_kick_series_reset(&s);
	expect("empty: head", gm_kick_series_head(line, sizeof(line), "[a] <b>", &s, set) == 0);
	expect_text("empty: head", line,
		    "glmark2-kick: [a] <b>: kicks 0 stored 0 dropped 0; retired 0 stored 0 dropped 0; "
		    "set=SH0 mc=SH0_READ_BANDWIDTH sh=PS_INST_COUNTER tx=MEM_READ_IN_8B_COUNT "
		    "ra=VALID_QUAD_COUNT_AFTER_EARLY_Z");
	expect("empty: nothing dropped", gm_kick_series_dropped(line, sizeof(line), "x", &s) == 0);
	expect("empty: no kick", gm_kick_series_line(line, sizeof(line), "x", &s, 0u, 0u) == 0);

	/* 101 alone; 102 submitted after it retired; 103 while 102 ran; 104 and
	 * 105 retired by one interrupt; 106 not retired. 99 is a kick from
	 * before the scene, in the retire store only. */
	retire(99u, 900u, 1100u, 0u, 1u, 1000u);
	submit(101u, 0u, 0u);
	retire(101u, 1200u, 1300u, 0u, 1u, 1100u);
	submit(102u, 0u, 1u);
	submit(103u, 1u, 0u);
	retire(102u, 1400u, 1600u, 0u, 1u, 1300u);
	submit(104u, 1u, 1u);
	submit(105u, 1u, 2u);
	retire(103u, 1500u, 1700u, 0u, 1u, 1600u);
	retire(104u, 1750u, 1900u, 0u, 2u, 2000u);
	retire(105u, 1800u, 1900u, 1u, 2u, 2000u);
	submit(106u, 2u, 0u);

#define KICK(f, n, id, fence, slot, ring)                                                            \
	"glmark2-kick: x: f=" #f "." #n " id=" #id " fence=" #fence                                  \
	" to=0xb1000000/800x600 passes=1 draws=2 clears=1 verts=300 slot=" #slot                     \
	" cmd=0xb2000000+4096 arena=0xb3000000+512 ring=" #ring                                      \
	" vs=0xb4000000/20 fs=0xb5000000/30"
	line_is("alone", 0u,
		KICK(0, 0, 1, 101, 1, 1010) " submit=200 retire=300 queued=0 irq=1/1 cycles=100 "
					    "idle=200 rd=2400 wr=3200 mc=500 sh=600 tx=700 ra=800");
	line_is("after the one before", 1u,
		KICK(0, 1, 2, 102, 2, 1020) " submit=400 retire=600 queued=0 irq=1/1 cycles=200 "
					    "idle=400 rd=4800 wr=6400 mc=1000 sh=1200 tx=1400 ra=1600");
	line_is("queued", 2u,
		KICK(1, 0, 3, 103, 3, 1030) " submit=500 retire=700 queued=1 irq=1/1 cycles=300 "
					    "idle=600 rd=7200 wr=9600 mc=1500 sh=1800 tx=2100 ra=2400");
	line_is("the first of two in one interrupt", 3u,
		KICK(1, 1, 4, 104, 0, 1040) " submit=750 retire=900 queued=0 irq=1/2 cycles=400 "
					    "idle=800 rd=9600 wr=12800 mc=2000 sh=2400 tx=2800 "
					    "ra=3200 shared");
	line_is("the second of two in one interrupt", 4u,
		KICK(1, 2, 5, 105, 1, 1050) " submit=800 retire=900 queued=1 irq=2/2 cycles=400 "
					    "idle=800 rd=9600 wr=12800 mc=2000 sh=2400 tx=2800 "
					    "ra=3200 shared");
	line_is("not retired", 5u, KICK(2, 0, 6, 106, 2, 1060) " retire=absent");

	/* the retire store's first interrupt has nothing to count from; a 32-bit
	 * counter that wrapped still gives its difference */
	gm_kick_series_reset(&s);
	submit(101u, 0u, 0u);
	submit(102u, 0u, 1u);
	retire(101u, 1200u, 1300u, 0u, 1u, 0xffffff00u);
	retire(102u, 1400u, 1500u, 0u, 1u, 0x100u);
	line_is("first reading", 0u,
		KICK(0, 0, 1, 101, 1, 1010) " submit=200 retire=300 queued=0 irq=1/1 counters=absent");
	line_is("wrap", 1u,
		KICK(0, 1, 2, 102, 2, 1020) " submit=400 retire=500 queued=0 irq=1/1 cycles=512 "
					    "idle=1024 rd=12288 wr=16384 mc=2560 sh=3072 tx=3584 "
					    "ra=4096");

	/* more kicks than the store holds: the first stay, the rest are counted
	 * and the log says so */
	gm_kick_series_reset(&s);
	for (uint32_t i = 0; i < GM_KICK_SERIES_KICKS + 3u; i++) {
		submit(101u + i, i, 0u);
		if (i != 0u) {
			retire(101u + i, 1000u + i, 1001u + i, 0u, 1u, i);
		}
	}
	expect("over: kept", s.s[0].k.fence == 101 &&
				     s.s[GM_KICK_SERIES_KICKS - 1u].k.fence == 100 + GM_KICK_SERIES_KICKS);
	expect("over: head", gm_kick_series_head(line, sizeof(line), "x", &s, set) == 0);
	expect("over: head's counts",
	       strstr(line, ": kicks 11 stored 8 dropped 3; retired 10 stored 8 dropped 2; ") != NULL);
	expect("over: said", gm_kick_series_dropped(line, sizeof(line), "x", &s) == 1);
	expect_text("over: said", line,
		    "glmark2-kick: x: dropped for lack of room: the scene's last 3 kicks and 2 "
		    "retirements (the store holds 8)");
	expect("over: past the end",
	       gm_kick_series_line(line, sizeof(line), "x", &s, GM_KICK_SERIES_KICKS, 0u) == 0);

	/* the widest values fit a line under a long name; a short buffer is
	 * refused, not cut */
	gm_kick_series_reset(&s);
	struct gc_kick_log k;
	struct gm_kick_retire r;
	memset(&k, 0xff, sizeof(k));
	memset(&r, 0xff, sizeof(r));
	r.index = 0u;
	r.submit_ns -= 1000u;
	memset(s.r, 0, sizeof(s.r[0]));
	s.r[0].of = 1u;
	s.retires = 1u;
	gm_kick_series_submit(&s, &k, UINT32_MAX, UINT32_MAX, UINT32_MAX);
	gm_kick_series_retire(&s, &r);
	char name[301];
	memset(name, 'n', sizeof(name) - 1u);
	name[sizeof(name) - 1u] = '\0';
	expect("widest", gm_kick_series_line(line, sizeof(line), name, &s, 0u, 0u) == 1);
	expect("short: no line", gm_kick_series_line(line, 200u, "x", &s, 0u, 0u) == -1);
	expect("short: no head", gm_kick_series_head(line, 20u, "x", &s, set) == -1);

	printf("kick_series_test: %s\n", s_failed ? "FAILED" : "ok");
	return s_failed;
}
