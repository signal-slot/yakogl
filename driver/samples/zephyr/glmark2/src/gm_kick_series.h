/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * gm_kick_series.h: the glmark2 image's per-kick log
 * (CONFIG_GLMARK2_KICK_SERIES): a fixed-size store of one scene's GPU kicks,
 * the counter signal sets, and the console lines printed after the scene.
 * Pure C, no Zephyr. host/kick_series_test.c checks it on the host.
 *
 * Two records a kick, kept apart and joined by fence when printed: what the
 * GL back end submitted (struct gc_kick_log, on the thread that draws) and
 * what the interrupt that retired it saw (struct gm_kick_retire). Each store
 * keeps the first GM_KICK_SERIES_KICKS records and counts the later ones as
 * dropped.
 *
 * The lines, NAME as in gm_frame_series.h:
 *   glmark2-kick: NAME: kicks T stored S dropped D; retired T stored S dropped D; set=SET ...
 *   glmark2-kick: NAME: dropped for lack of room: ...       (only when D != 0)
 *   glmark2-kick: NAME: f=F.N id=K ...                      (one a stored kick)
 * The Kconfig help of GLMARK2_KICK_SERIES says what each field is. NAME may
 * hold colons and spaces: a reader takes the fields from the right of the
 * line's last ": ", and no field holds that sequence.
 */
#ifndef GM_KICK_SERIES_H
#define GM_KICK_SERIES_H

#include <assert.h>
#include <inttypes.h>
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>

#ifdef __cplusplus
extern "C" {
#endif

#ifndef GM_KICK_SERIES_KICKS
#define GM_KICK_SERIES_KICKS 1024u
#endif
/* a line's buffer: the widest values need under 620, the rest is for the name */
#define GM_KICK_SERIES_LINE 960u

/* ---- the counters -------------------------------------------------------- */

/* struct gc_render_retired's counters (gc_render.h), in its order */
enum {
	GM_KICK_CYCLES,
	GM_KICK_IDLE,
	GM_KICK_READ8,  /* units of 8 bytes */
	GM_KICK_WRITE8, /* units of 8 bytes */
	GM_KICK_MC,
	GM_KICK_SH,
	GM_KICK_TX,
	GM_KICK_RA,
	GM_KICK_COUNTERS
};

/* A signal set: the words of MC_PROFILE_CONFIG0..2 and what they select. The
 * host test holds them to the names in driver/src/vivante/hw/state_hi.xml.h.
 * That CONFIG2's low byte is what MC_PROFILE_MC_READ (0x468) counts is
 * inferred from those names and not verified on a board. */
struct gm_kick_set {
	const char *name;
	uint32_t config0, config1, config2;
	const char *mc, *sh, *tx, *ra;
};

enum { GM_KICK_SET_SH0, GM_KICK_SET_SH1, GM_KICK_SET_MMU, GM_KICK_SET_FE, GM_KICK_SETS };

static inline const struct gm_kick_set *gm_kick_set(unsigned int i)
{
	static const struct gm_kick_set sets[GM_KICK_SETS] = {
		{"SH0", 0x07000000u, 0x06020000u, 0x18u, "SH0_READ_BANDWIDTH", "PS_INST_COUNTER",
		 "MEM_READ_IN_8B_COUNT", "VALID_QUAD_COUNT_AFTER_EARLY_Z"},
		{"SH1", 0x08000000u, 0x06020000u, 0x19u, "SH1_READ_BANDWIDTH",
		 "RENDERED_PIXEL_COUNTER", "MEM_READ_IN_8B_COUNT",
		 "VALID_QUAD_COUNT_AFTER_EARLY_Z"},
		{"MMU", 0x08000000u, 0x05020000u, 0x16u, "MMU_READ_BANDWIDTH",
		 "RENDERED_PIXEL_COUNTER", "MEM_READ_COUNT", "VALID_QUAD_COUNT_AFTER_EARLY_Z"},
		{"FE", 0x09000000u, 0x06020000u, 0x15u, "FE_READ_BANDWIDTH", "VS_INST_COUNTER",
		 "MEM_READ_IN_8B_COUNT", "VALID_QUAD_COUNT_AFTER_EARLY_Z"},
	};

	return i < GM_KICK_SETS ? &sets[i] : NULL;
}

/* ---- the store ----------------------------------------------------------- */

/* The back end's record of a submitted kick, handed to the callback of
 * gc_debug_set_kick_log(). The Rust twin is GcKickLog
 * (src/vivante/kick_log.rs), which says what each field is and asserts the
 * same offsets. */
struct gc_kick_log {
	int64_t fence;
	uint64_t target_gpu, stream_gpu, arena_gpu, vs_gpu, fs_gpu;
	uint32_t target_w, target_h;
	uint32_t kick_id, slot, stream_bytes, arena_bytes;
	uint32_t draws, clears, passes, vertices;
	uint32_t vs_instrs, fs_instrs;
};
static_assert(sizeof(struct gc_kick_log) == 96, "struct gc_kick_log");
static_assert(offsetof(struct gc_kick_log, target_gpu) == 8, "gc_kick_log.target_gpu");
static_assert(offsetof(struct gc_kick_log, fs_gpu) == 40, "gc_kick_log.fs_gpu");
static_assert(offsetof(struct gc_kick_log, target_w) == 48, "gc_kick_log.target_w");
static_assert(offsetof(struct gc_kick_log, kick_id) == 56, "gc_kick_log.kick_id");
static_assert(offsetof(struct gc_kick_log, draws) == 72, "gc_kick_log.draws");
static_assert(offsetof(struct gc_kick_log, fs_instrs) == 92, "gc_kick_log.fs_instrs");

struct gm_kick_submit {
	struct gc_kick_log k;
	uint32_t frame;    /* the scene's frame, from 0 */
	uint32_t nr;       /* the kick's number in the frame, from 0 */
	uint32_t ring_pos; /* gc_render_ring_pos() after the submit */
};

/* struct gc_render_retired's fields */
struct gm_kick_retire {
	uint64_t submit_ns, retire_ns;
	uint32_t fence;
	uint16_t index, of;
	uint32_t c[GM_KICK_COUNTERS];
};

struct gm_kick_series {
	uint32_t submits, submits_dropped; /* written by the thread that draws */
	uint32_t retires, retires_dropped; /* written by the interrupt */
	struct gm_kick_submit s[GM_KICK_SERIES_KICKS];
	struct gm_kick_retire r[GM_KICK_SERIES_KICKS];
};

/* Not while the interrupt may add: before the retire hook is set. */
static inline void gm_kick_series_reset(struct gm_kick_series *s)
{
	s->submits = s->submits_dropped = 0u;
	s->retires = s->retires_dropped = 0u;
}

static inline void gm_kick_series_submit(struct gm_kick_series *s, const struct gc_kick_log *k,
					 uint32_t frame, uint32_t nr, uint32_t ring_pos)
{
	if (s->submits >= GM_KICK_SERIES_KICKS) {
		s->submits_dropped++;
		return;
	}
	struct gm_kick_submit *e = &s->s[s->submits++];

	e->k = *k;
	e->frame = frame;
	e->nr = nr;
	e->ring_pos = ring_pos;
}

/* In the interrupt, in the order the kicks retire. */
static inline void gm_kick_series_retire(struct gm_kick_series *s, const struct gm_kick_retire *r)
{
	if (s->retires >= GM_KICK_SERIES_KICKS) {
		s->retires_dropped++;
		return;
	}
	s->r[s->retires++] = *r;
}

/* ---- the join ------------------------------------------------------------ */

/* The retirement of the kick with `fence`, looked for from entry `hint` on
 * (kicks retire in order, so the i-th kick's is near entry i); NULL when it is
 * not in the store. */
static inline const struct gm_kick_retire *gm_kick_find(const struct gm_kick_series *s,
							uint32_t fence, uint32_t hint)
{
	for (uint32_t k = 0u; k < s->retires; k++) {
		const struct gm_kick_retire *r = &s->r[(hint + k) % s->retires];

		if (r->fence == fence) {
			return r;
		}
	}
	return NULL;
}

/* Was a kick submitted before `r`'s still not retired when `r`'s was? The
 * store is in the order of the retirements, so the look back ends at the
 * first one that came before the submit. */
static inline int gm_kick_queued(const struct gm_kick_series *s, const struct gm_kick_retire *r)
{
	uint32_t i = (uint32_t)(r - s->r) - r->index + r->of;

	for (i = i < s->retires ? i : s->retires; i-- > 0u && s->r[i].retire_ns > r->submit_ns;) {
		if ((int32_t)(s->r[i].fence - r->fence) < 0) {
			return 1;
		}
	}
	return 0;
}

/* The counters of `r`'s interrupt less those of the store's interrupt before
 * it, in d[]. -1 when there is none before. */
static inline int gm_kick_delta(const struct gm_kick_series *s, const struct gm_kick_retire *r,
				uint32_t d[GM_KICK_COUNTERS])
{
	const uint32_t first = (uint32_t)(r - s->r) - r->index;

	if (first == 0u) {
		return -1;
	}
	for (unsigned int i = 0; i < GM_KICK_COUNTERS; i++) {
		d[i] = r->c[i] - s->r[first - 1u].c[i];
	}
	return 0;
}

/* ---- the lines ----------------------------------------------------------- */

/* Append to the line at *at; -1 when it does not fit. */
static inline
#if defined(__GNUC__)
	__attribute__((format(printf, 4, 5)))
#endif
	int gm_kick_put(char *buf, size_t len, size_t *at, const char *fmt, ...)
{
	va_list ap;

	va_start(ap, fmt);
	const int n = vsnprintf(buf + *at, len - *at, fmt, ap);
	va_end(ap);
	if (n < 0 || (size_t)n >= len - *at) {
		return -1;
	}
	*at += (size_t)n;
	return 0;
}

/* The log's first line, without a newline. -1 when `len` is too small. */
static inline int gm_kick_series_head(char *buf, size_t len, const char *name,
				      const struct gm_kick_series *s, const struct gm_kick_set *set)
{
	size_t at = 0u;

	return gm_kick_put(buf, len, &at,
			   "glmark2-kick: %s: kicks %" PRIu64 " stored %" PRIu32 " dropped %" PRIu32
			   "; retired %" PRIu64 " stored %" PRIu32 " dropped %" PRIu32
			   "; set=%s mc=%s sh=%s tx=%s ra=%s",
			   name, (uint64_t)s->submits + s->submits_dropped, s->submits,
			   s->submits_dropped, (uint64_t)s->retires + s->retires_dropped, s->retires,
			   s->retires_dropped, set->name, set->mc, set->sh, set->tx, set->ra);
}

/* The line that says records were dropped: 1 when there is one, 0 when nothing
 * was dropped, -1 when `len` is too small. */
static inline int gm_kick_series_dropped(char *buf, size_t len, const char *name,
					 const struct gm_kick_series *s)
{
	size_t at = 0u;

	if (s->submits_dropped == 0u && s->retires_dropped == 0u) {
		return 0;
	}
	return gm_kick_put(buf, len, &at,
			   "glmark2-kick: %s: dropped for lack of room: the scene's last %" PRIu32
			   " kicks and %" PRIu32 " retirements (the store holds %u)",
			   name, s->submits_dropped, s->retires_dropped,
			   (unsigned int)GM_KICK_SERIES_KICKS) == 0
		       ? 1
		       : -1;
}

static inline uint64_t gm_kick_us(uint64_t ns, uint64_t t0_ns)
{
	return ns > t0_ns ? (ns - t0_ns) / 1000u : 0u;
}

/* Kick `i`'s line, without a newline; its times count from t0_ns. 1, 0 when
 * the store has no kick `i`, -1 when `len` is too small. */
static inline int gm_kick_series_line(char *buf, size_t len, const char *name,
				      const struct gm_kick_series *s, uint32_t i, uint64_t t0_ns)
{
	size_t at = 0u;

	if (i >= s->submits) {
		return 0;
	}
	const struct gm_kick_submit *e = &s->s[i];
	const struct gc_kick_log *k = &e->k;
	const struct gm_kick_retire *r = gm_kick_find(s, (uint32_t)k->fence, i);

	if (gm_kick_put(buf, len, &at,
			"glmark2-kick: %s: f=%" PRIu32 ".%" PRIu32 " id=%" PRIu32 " fence=%" PRIu32
			" to=0x%" PRIx64 "/%" PRIu32 "x%" PRIu32 " passes=%" PRIu32 " draws=%" PRIu32
			" clears=%" PRIu32 " verts=%" PRIu32 " slot=%" PRIu32 " cmd=0x%" PRIx64
			"+%" PRIu32 " arena=0x%" PRIx64 "+%" PRIu32 " ring=%" PRIu32
			" vs=0x%" PRIx64 "/%" PRIu32 " fs=0x%" PRIx64 "/%" PRIu32,
			name, e->frame, e->nr, k->kick_id, (uint32_t)k->fence, k->target_gpu,
			k->target_w, k->target_h, k->passes, k->draws, k->clears, k->vertices,
			k->slot, k->stream_gpu, k->stream_bytes, k->arena_gpu, k->arena_bytes,
			e->ring_pos, k->vs_gpu, k->vs_instrs, k->fs_gpu, k->fs_instrs) != 0) {
		return -1;
	}
	if (r == NULL) {
		return gm_kick_put(buf, len, &at, " retire=absent") == 0 ? 1 : -1;
	}
	if (gm_kick_put(buf, len, &at,
			" submit=%" PRIu64 " retire=%" PRIu64 " queued=%d irq=%u/%u",
			gm_kick_us(r->submit_ns, t0_ns), gm_kick_us(r->retire_ns, t0_ns),
			gm_kick_queued(s, r), r->index + 1u, (unsigned int)r->of) != 0) {
		return -1;
	}
	uint32_t d[GM_KICK_COUNTERS];

	if (gm_kick_delta(s, r, d) != 0) {
		return gm_kick_put(buf, len, &at, " counters=absent") == 0 ? 1 : -1;
	}
	return gm_kick_put(buf, len, &at,
			   " cycles=%" PRIu32 " idle=%" PRIu32 " rd=%" PRIu64 " wr=%" PRIu64
			   " mc=%" PRIu32 " sh=%" PRIu32 " tx=%" PRIu32 " ra=%" PRIu32 "%s",
			   d[GM_KICK_CYCLES], d[GM_KICK_IDLE], (uint64_t)d[GM_KICK_READ8] * 8u,
			   (uint64_t)d[GM_KICK_WRITE8] * 8u, d[GM_KICK_MC], d[GM_KICK_SH],
			   d[GM_KICK_TX], d[GM_KICK_RA], r->of > 1u ? " shared" : "") == 0
		       ? 1
		       : -1;
}

#ifdef __cplusplus
}
#endif

#endif /* GM_KICK_SERIES_H */
