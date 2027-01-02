/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * gm_kick_series.h: the glmark2 image's per-kick log
 * (CONFIG_GLMARK2_KICK_SERIES): a fixed-size store of one scene's GPU kicks,
 * and the console lines it is printed as after the scene. Pure C, no Zephyr.
 * host/kick_series_test.c checks the store, the join and the lines.
 *
 * Two stores, filled apart and joined by fence when printed:
 *   submit  on the GL thread, after a kick's submit returned its fence: what
 *           the kick held (src/vivante/gc_kick_log.h), its frame and number
 *   retire  in the interrupt that retired the kick: both times on one clock
 *           and the GPU's free-running counters
 * Each keeps its first records and counts the ones left out for lack of room.
 *
 * A kick's counter values are the difference to the interrupt before (for the
 * first, to the reading at the scene's start), so the time the GPU sat idle
 * before the kick is in them. Kicks that one interrupt retired share one
 * reading: each of their lines repeats the same sum and ends in "shared=N".
 * A difference is right across one 32-bit wrap. After a GPU reset within the
 * scene (the driver logs it) the next difference means nothing.
 *
 * The lines, with NAME the scene's name in its other lines ("arm=off " or
 * "arm=on " first in an A/B image):
 *   glmark2-kick: NAME: set SET (mc=.. sh=.. tx=.. ra=..) kicks T stored S
 *     left out L, retired R left out M, count C B
 *   glmark2-kick: NAME: f=F n=N id=ID to=ADDR/WxH targets=P draws=D clears=C
 *     verts=V slot=S cmd=ADDR+BYTES arena=ADDR+BYTES ring=WORD vs=ADDR/INSTS
 *     fs=ADDR/INSTS ad=A sub=US ret=US busy=0|1|? cyc=.. idle=.. rd=BYTES
 *     wr=BYTES mc=.. sh=.. tx=.. ra=.. [shared=N]
 *   glmark2-kick: NAME: ad=A vb=N:ADDR,.. ib=ADDR vt=N:ADDR,.. ft=N:ADDR,..
 *     zs=ADDR
 * (one line each). The option's help in Kconfig says what each field is.
 *
 * The last is an address set: what the kick's largest draw (most vertices
 * times instances, the first of equals) read and tested. vb is its vertex
 * streams, ib its index buffer (0: drawn without indices), vt and ft the base
 * addresses of the textures bound for its vertex and its fragment stage, zs
 * its depth target (0: none). N is how many there are; the addresses are the
 * first GC_KICK_LOG_STREAMS, _VS_TEXTURES and _FS_TEXTURES of them, so a
 * longer N says that some were left out. A kick with no draw has a set of
 * zeros. The scene's sets are numbered from 0 in the order the kicks first use
 * them, and each is printed once, before the first kick whose ad names it.
 * Lines without ad are from an image that did not log the addresses.
 * C is GC_HI_COUNT_BYTES, the bytes one step of the GPU's byte counters was
 * taken for when rd and wr were made from them; a first line without it is
 * from an image that used 8.
 */
#ifndef GM_KICK_SERIES_H
#define GM_KICK_SERIES_H

#include <inttypes.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "gc_kick_log.h"
#include "gc_render.h" /* GC_HI_COUNT_BYTES */

#ifdef __cplusplus
extern "C" {
#endif

/* kicks a scene's store holds: CONFIG_GLMARK2_KICK_SERIES_KICKS */
#ifndef GM_KICK_SERIES_KICKS
#define GM_KICK_SERIES_KICKS 1024u
#endif
/* kicks of the scene's set-up can still retire into the scene */
#define GM_KICK_SERIES_RETIRES (GM_KICK_SERIES_KICKS + 32u)
/* a line's buffer: the widest values need under 590, the rest is the name's */
#define GM_KICK_SERIES_LINE 896u

/* The counters of a retire record, as the driver gives them to its retire hook,
 * in gc_render.h's order (enum gc_retire_counter; main.cpp asserts it). */
enum {
	GM_KICK_CYC,
	GM_KICK_IDLE,
	GM_KICK_RD8,
	GM_KICK_WR8,
	GM_KICK_MC,
	GM_KICK_SH,
	GM_KICK_TX,
	GM_KICK_RA,
	GM_KICK_COUNTERS
};

/* A counter signal set: the MC_PROFILE_CONFIG2, 0 and 1 words and what the
 * module counters then count. The words are state_hi.xml.h's values (the host
 * test composes them from its names). */
struct gm_kick_set {
	const char *name;
	uint32_t config2, config0, config1;
	const char *signals;
};

enum { GM_KICK_SET_SH0, GM_KICK_SET_SH1, GM_KICK_SET_MMU, GM_KICK_SET_FE, GM_KICK_SETS };

static inline const struct gm_kick_set *gm_kick_set(unsigned int i)
{
	static const struct gm_kick_set sets[GM_KICK_SETS] = {
		{"SH0", 0x18u, 0x07000000u, 0x06020000u,
		 "mc=SH0_READ_BANDWIDTH sh=PS_INST tx=MEM_READ_IN_8B ra=VALID_QUAD_AFTER_EARLY_Z"},
		{"SH1", 0x19u, 0x08000000u, 0x06020000u,
		 "mc=SH1_READ_BANDWIDTH sh=RENDERED_PIXEL tx=MEM_READ_IN_8B ra=VALID_QUAD_AFTER_EARLY_Z"},
		{"MMU", 0x16u, 0x08000000u, 0x05020000u,
		 "mc=MMU_READ_BANDWIDTH sh=RENDERED_PIXEL tx=MEM_READ ra=VALID_QUAD_AFTER_EARLY_Z"},
		{"FE", 0x15u, 0x09000000u, 0x06020000u,
		 "mc=FE_READ_BANDWIDTH sh=VS_INST tx=MEM_READ_IN_8B ra=VALID_QUAD_AFTER_EARLY_Z"},
	};

	return &sets[i < GM_KICK_SETS ? i : 0u];
}

#define GM_KICK_NO_SET UINT32_MAX

struct gm_kick_submit {
	struct gc_kick_log k;
	uint32_t frame, in_frame, ring;
	/* set by gm_kick_series_join() */
	int32_t retire; /* its retire record, -1: none */
	char busy;      /* '1', '0', or '?' */
	uint32_t ad;    /* its address set's number, GM_KICK_NO_SET: not joined */
	uint32_t ad_by; /* the first record with this set */
};

struct gm_kick_retire {
	uint64_t submit_ns, retire_ns;
	uint32_t fence;
	uint32_t kicks; /* retired by the same interrupt, this one included */
	uint32_t first; /* the interrupt's first record */
	uint32_t c[GM_KICK_COUNTERS];
};

struct gm_kick_series {
	/* the GL thread's */
	uint32_t submits, submits_left_out;
	uint32_t frame, in_frame; /* the running frame, its kicks so far */
	int frame_started;
	/* the interrupt's */
	uint32_t retires, retires_left_out;
	uint32_t irq_first, irq_left;
	/* the clock and the counters at the scene's start */
	uint64_t t0_ns;
	uint32_t base[GM_KICK_COUNTERS];
	struct gm_kick_submit s[GM_KICK_SERIES_KICKS];
	struct gm_kick_retire r[GM_KICK_SERIES_RETIRES];
};

/* Empty the stores, with neither side reporting. `base` and `t0_ns` are the
 * caller's to set when it starts the retire side. */
static inline void gm_kick_series_reset(struct gm_kick_series *s)
{
	s->submits = s->submits_left_out = 0u;
	s->frame = s->in_frame = 0u;
	s->frame_started = 0;
	s->retires = s->retires_left_out = 0u;
	s->irq_first = s->irq_left = 0u;
}

/* A frame of the scene starts. */
static inline void gm_kick_series_frame(struct gm_kick_series *s)
{
	if (s->frame_started) {
		s->frame++;
	}
	s->frame_started = 1;
	s->in_frame = 0u;
}

/* A kick was submitted; `ring` is the FE ring's position after it. */
static inline void gm_kick_series_submit(struct gm_kick_series *s, const struct gc_kick_log *k,
					 uint32_t ring)
{
	const uint32_t n = s->in_frame++;

	if (s->submits >= GM_KICK_SERIES_KICKS) {
		if (s->submits_left_out != UINT32_MAX) {
			s->submits_left_out++;
		}
		return;
	}
	struct gm_kick_submit *e = &s->s[s->submits++];

	e->k = *k;
	e->frame = s->frame;
	e->in_frame = n;
	e->ring = ring;
	e->retire = -1;
	e->busy = '?';
	e->ad = GM_KICK_NO_SET;
	e->ad_by = 0u;
}

/* A kick retired, one of `kicks` in this interrupt, whose calls follow each
 * other. `counters` has GM_KICK_COUNTERS words, the driver's array. Runs in the
 * interrupt: no printing, no call out. */
static inline void gm_kick_series_retire(struct gm_kick_series *s, uint32_t fence,
					 uint64_t submit_ns, uint64_t retire_ns, uint32_t kicks,
					 const uint32_t *counters)
{
	if (s->irq_left == 0u) {
		s->irq_first = s->retires;
		s->irq_left = kicks;
	}
	s->irq_left--;
	if (s->retires >= GM_KICK_SERIES_RETIRES) {
		if (s->retires_left_out != UINT32_MAX) {
			s->retires_left_out++;
		}
		return;
	}
	struct gm_kick_retire *e = &s->r[s->retires++];

	e->submit_ns = submit_ns;
	e->retire_ns = retire_ns;
	e->fence = fence;
	e->kicks = kicks;
	e->first = s->irq_first;
	for (unsigned int i = 0; i < GM_KICK_COUNTERS; i++) {
		e->c[i] = counters[i];
	}
}

/* Number the address sets of the submit records (gm_kick_series_join). */
static inline void gm_kick_series_sets(struct gm_kick_series *s)
{
	uint32_t sets = 0u;

	for (uint32_t i = 0; i < s->submits; i++) {
		struct gm_kick_submit *e = &s->s[i];

		e->ad = GM_KICK_NO_SET;
		/* frames repeat their sets: the latest record with it is near */
		for (uint32_t j = i; j-- > 0u;) {
			if (memcmp(&s->s[j].k.addrs, &e->k.addrs, sizeof(e->k.addrs)) == 0) {
				e->ad = s->s[j].ad;
				e->ad_by = s->s[j].ad_by;
				break;
			}
		}
		if (e->ad == GM_KICK_NO_SET) {
			e->ad = sets++;
			e->ad_by = i;
		}
	}
}

/* Once both sides have stopped: each submit record's address set and retire
 * record, and whether a kick submitted before it was still running at its submit ('?'
 * when that, or an earlier kick's end, was not recorded). */
static inline void gm_kick_series_join(struct gm_kick_series *s)
{
	uint64_t last_end = 0u; /* of the kicks before this one */
	int unknown = 0;
	uint32_t at = 0u;

	gm_kick_series_sets(s);
	for (uint32_t j = 0; s->submits != 0u && j < s->retires; j++) {
		/* the set-up's kicks, submitted before the scene's first */
		if ((int32_t)(s->r[j].fence - (uint32_t)s->s[0].k.fence) < 0 &&
		    s->r[j].retire_ns > last_end) {
			last_end = s->r[j].retire_ns;
		}
	}
	for (uint32_t i = 0; i < s->submits; i++) {
		struct gm_kick_submit *e = &s->s[i];

		e->retire = -1;
		e->busy = '?';
		/* nearly in order: look on from the last one found */
		for (uint32_t n = 0; n < s->retires; n++) {
			const uint32_t j = (at + n) % s->retires;

			if (s->r[j].fence == (uint32_t)e->k.fence) {
				e->retire = (int32_t)j;
				at = j;
				break;
			}
		}
		if (e->retire < 0) {
			unknown = 1;
			continue;
		}
		const struct gm_kick_retire *r = &s->r[e->retire];

		if (last_end > r->submit_ns) {
			e->busy = '1';
		} else if (!unknown) {
			e->busy = '0';
		}
		if (r->retire_ns > last_end) {
			last_end = r->retire_ns;
		}
	}
}

/* Counter `i` of a retire record: the difference to the interrupt before. */
static inline uint32_t gm_kick_series_delta(const struct gm_kick_series *s,
					    const struct gm_kick_retire *r, unsigned int i)
{
	return r->c[i] - (r->first == 0u ? s->base[i] : s->r[r->first - 1u].c[i]);
}

/* The log's first line, without a newline. -1 when `len` is too small. */
static inline int gm_kick_series_head(char *buf, size_t len, const char *name,
				      const struct gm_kick_set *set, const struct gm_kick_series *s)
{
	int n = snprintf(buf, len,
			 "glmark2-kick: %s: set %s (%s) kicks %" PRIu64 " stored %" PRIu32
			 " left out %" PRIu32 ", retired %" PRIu64 " left out %" PRIu32
			 ", count %u B",
			 name, set->name, set->signals,
			 (uint64_t)s->submits + s->submits_left_out, s->submits,
			 s->submits_left_out, (uint64_t)s->retires + s->retires_left_out,
			 s->retires_left_out, GC_HI_COUNT_BYTES);

	if (n < 0 || (size_t)n >= len) {
		return -1;
	}
	return 0;
}

/* Append `before` and an address at `at`: where the text ends then, or `len`
 * when it does not fit (and for an `at` of `len`). */
static inline size_t gm_kick_series_put(char *buf, size_t len, size_t at, const char *before,
					uint32_t gpu)
{
	if (at >= len) {
		return len;
	}
	const int n = snprintf(buf + at, len - at, "%s0x%08" PRIx32, before, gpu);

	return n < 0 || (size_t)n >= len - at ? len : at + (size_t)n;
}

/* The same for a list: " KEY=N" and the first `cap` of its N addresses. */
static inline size_t gm_kick_series_list(char *buf, size_t len, size_t at, const char *key,
					 uint32_t count, const uint32_t *gpu, uint32_t cap)
{
	if (at >= len) {
		return len;
	}
	const int n = snprintf(buf + at, len - at, " %s=%" PRIu32, key, count);

	at = n < 0 || (size_t)n >= len - at ? len : at + (size_t)n;
	for (uint32_t i = 0; i < count && i < cap; i++) {
		at = gm_kick_series_put(buf, len, at, i == 0u ? ":" : ",", gpu[i]);
	}
	return at;
}

/* The line of the address set of stored kick `i` (after gm_kick_series_join),
 * without a newline: 1 when it is written, 0 when an earlier kick's line
 * printed the set, -1 when there is no such kick or `len` is too small (the
 * widest is shorter than the widest kick line). */
static inline int gm_kick_series_set_line(char *buf, size_t len, const char *name,
					  const struct gm_kick_series *s, uint32_t i)
{
	if (i >= s->submits) {
		return -1;
	}
	const struct gm_kick_submit *e = &s->s[i];
	const struct gc_kick_addrs *a = &e->k.addrs;

	if (e->ad == GM_KICK_NO_SET || e->ad_by != i) {
		return 0;
	}
	const int n = snprintf(buf, len, "glmark2-kick: %s: ad=%" PRIu32, name, e->ad);
	size_t at = n < 0 || (size_t)n >= len ? len : (size_t)n;

	at = gm_kick_series_list(buf, len, at, "vb", a->num_streams, a->stream_gpu,
				 GC_KICK_LOG_STREAMS);
	at = gm_kick_series_put(buf, len, at, " ib=", a->index_gpu);
	at = gm_kick_series_list(buf, len, at, "vt", a->num_vs_textures, a->vs_texture_gpu,
				 GC_KICK_LOG_VS_TEXTURES);
	at = gm_kick_series_list(buf, len, at, "ft", a->num_fs_textures, a->fs_texture_gpu,
				 GC_KICK_LOG_FS_TEXTURES);
	at = gm_kick_series_put(buf, len, at, " zs=", a->depth_gpu);
	return at < len ? 1 : -1;
}

/* The line of stored kick `i` (after gm_kick_series_join), without a newline.
 * -1 when there is none or `len` is too small. */
static inline int gm_kick_series_line(char *buf, size_t len, const char *name,
				      const struct gm_kick_series *s, uint32_t i)
{
	if (i >= s->submits) {
		return -1;
	}
	const struct gm_kick_submit *e = &s->s[i];
	const struct gc_kick_log *k = &e->k;
	int n = snprintf(buf, len,
			 "glmark2-kick: %s: f=%" PRIu32 " n=%" PRIu32 " id=%" PRIu32
			 " to=0x%08" PRIx32 "/%" PRIu32 "x%" PRIu32 " targets=%" PRIu32
			 " draws=%" PRIu32 " clears=%" PRIu32 " verts=%" PRIu64 " slot=%" PRIu32
			 " cmd=0x%08" PRIx32 "+%" PRIu32 " arena=0x%08" PRIx32 "+%" PRIu32
			 " ring=%" PRIu32 " vs=0x%08" PRIx32 "/%" PRIu32 " fs=0x%08" PRIx32
			 "/%" PRIu32,
			 name, e->frame, e->in_frame, k->kick_id, k->target_gpu, k->target_w,
			 k->target_h, k->targets, k->draws, k->clears, k->vertices, k->slot,
			 k->stream_gpu, k->stream_bytes, k->arena_gpu, k->arena_bytes, e->ring,
			 k->vs_gpu, k->vs_insts, k->fs_gpu, k->fs_insts);

	if (n < 0 || (size_t)n >= len) {
		return -1;
	}
	size_t at = (size_t)n;

	if (e->ad != GM_KICK_NO_SET) {
		n = snprintf(buf + at, len - at, " ad=%" PRIu32, e->ad);
		if (n < 0 || (size_t)n >= len - at) {
			return -1;
		}
		at += (size_t)n;
	}
	if (e->retire < 0) {
		n = snprintf(buf + at, len - at, " no retire record");
		return n < 0 || (size_t)n >= len - at ? -1 : 0;
	}
	const struct gm_kick_retire *r = &s->r[e->retire];

	n = snprintf(buf + at, len - at,
		     " sub=%" PRIu64 " ret=%" PRIu64 " busy=%c cyc=%" PRIu32 " idle=%" PRIu32
		     " rd=%" PRIu64 " wr=%" PRIu64 " mc=%" PRIu32 " sh=%" PRIu32 " tx=%" PRIu32
		     " ra=%" PRIu32,
		     (r->submit_ns - s->t0_ns) / 1000u, (r->retire_ns - s->t0_ns) / 1000u, e->busy,
		     gm_kick_series_delta(s, r, GM_KICK_CYC), gm_kick_series_delta(s, r, GM_KICK_IDLE),
		     (uint64_t)gm_kick_series_delta(s, r, GM_KICK_RD8) * GC_HI_COUNT_BYTES,
		     (uint64_t)gm_kick_series_delta(s, r, GM_KICK_WR8) * GC_HI_COUNT_BYTES,
		     gm_kick_series_delta(s, r, GM_KICK_MC), gm_kick_series_delta(s, r, GM_KICK_SH),
		     gm_kick_series_delta(s, r, GM_KICK_TX), gm_kick_series_delta(s, r, GM_KICK_RA));
	if (n < 0 || (size_t)n >= len - at) {
		return -1;
	}
	at += (size_t)n;
	if (r->kicks > 1u) {
		n = snprintf(buf + at, len - at, " shared=%" PRIu32, r->kicks);
		return n < 0 || (size_t)n >= len - at ? -1 : 0;
	}
	return 0;
}

#ifdef __cplusplus
}
#endif

#endif /* GM_KICK_SERIES_H */
