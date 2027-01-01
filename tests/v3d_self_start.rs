// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! The V3D 4.2 OSAL's jobs when the interrupt ends a job and starts the one
//! parked behind it (`CONFIG_YAKOGL_V3D_SELF_START`, src/osal/zephyr_v3d.c;
//! the design is docs/notes/v3d-pending-start.md (g)). The state machine is
//! src/osal/v3d_self_start.h. No host build reaches the OSAL, so the header is
//! built and run here as C, as tests/v3d_osal_windows.rs does for the windows.
//!
//! 1. The machine against a model GPU (`MODEL`). Three jobs, with or without
//!    a TFU job behind each, two behind one and a queue filled to its end.
//!    Every OSAL call (submit, wait, a poll, completed, an allocation, a free,
//!    a TFU job queued) is split where it takes and drops the lock, and every
//!    order of those steps and the GPU's events is walked: the end of a bin,
//!    of a render and of a TFU job at each of them, also while the lock is
//!    held. Checked in each: jobs start in submit order, one at a time, each
//!    once and none lost; the clean, the TFU jobs, the tile-state clear and
//!    the bin come in that order; no TFU job runs beside a render, and each
//!    is queued behind the newest job; each fence completes once, in order,
//!    after its job's TFU jobs; wait answers the job's own result; no free
//!    goes back before its fence; the interrupt line is low when the handler
//!    returns; and a parked job starts while the thread makes no call at all.
//! 2. The failures at every stage, in each job, with a GPU reset that works
//!    and one that fails: a fault, a stage that never ends, a render that
//!    ends only past the bound (its done bit may rise while the look holds
//!    the lock), a clean past the interrupt's bound, a conversion that did
//!    not count, a busy TFU, a dry overflow pool. The failed fence gets its
//!    error, its TFU jobs are dropped, the parked job runs after the reset,
//!    and after a failed reset nothing runs.
//! 3. The registers (`REGISTERS`): the same machine on
//!    driver/src/v3d/v3d_hw.c with the register model of
//!    tools/v3d/hw_mock_test.c, through the functions zephyr_v3d.c gives the
//!    machine. Two jobs with a TFU job between them write what the OSAL
//!    writes without the option (transcribed here from zephyr_v3d.c), in the
//!    same order, but for the interrupt masks.
//! 4. The walk fails when a protection is taken out of the header
//!    (`REMOVED`): each is removed from a copy, and the model must then exit
//!    with a failed check.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d_self_start
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
#![cfg(feature = "gpu-v3d")]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const MODEL: &str = r##"
/* The machine of src/osal/v3d_self_start.h against a model GPU: every order
 * of the thread's steps (each call split where it takes and drops the lock)
 * and the GPU's events is walked, for each script, TFU pattern, tile-state
 * size and failure. The thread side below is the OSAL's (zephyr_v3d.c under
 * CONFIG_YAKOGL_V3D_SELF_START) in small: fences, results, frees. */
#include <errno.h>
#include <setjmp.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "v3d_self_start.h"
#include "v3d_frees.h"

#define HANG 1000u
#define JOBS 3u
#define FREES 8u

enum kind {
	K_NONE,
	K_BIN_FED,      /* the binner asks for memory once and gets it */
	K_BIN_DRY,      /* the binner asks and the pool is dry */
	K_BIN_FAULT,    /* an MMU fault, no FLDONE */
	K_BIN_NEVER,    /* the bin never ends */
	K_RENDER_FAULT, /* FRDONE with an MMU fault */
	K_RENDER_NEVER,
	K_RENDER_SLOW,  /* the render ends, but only past the hang bound */
	K_CLEAN_SLOW,   /* the clean passes the interrupt's bound; the thread's works */
	K_CLEAN_DEAD,   /* the thread's clean fails too */
	K_TFU_FAULT,    /* TFUC with an MMU fault */
	K_TFU_NEVER,
	K_TFU_NOCOUNT,  /* TFUC, but the conversion counter did not move */
	K_TFU_BUSY,     /* the TFU is busy at the start */
	K_N,
};
static const char *const kind_name[K_N] = {
	"none", "bin fed", "bin dry", "bin fault", "bin never", "render fault", "render never",
	"render slow", "clean slow", "clean dead", "tfu fault", "tfu never", "tfu nocount", "tfu busy",
};

enum op {
	O_END = 0,
	O_OPEN,      /* the backend opens a job (frees wait for the next fence) */
	O_CLOSE,
	O_SUBMIT,
	O_TFUQ,      /* a TFU job behind the newest job */
	O_COMPLETED,
	O_POLL,      /* wait(fence arg, 0) */
	O_WAIT,      /* wait(fence arg) */
	O_FREE,
	O_ALLOC,     /* an allocation that finds room */
	O_ALLOC_ALL, /* one that does not: every job finished first */
	O_QUIESCE,   /* the thread makes no call while the GPU runs as far as it can */
};
struct step {
	enum op op;
	uint32_t arg;
};

/* the scenario */
static struct {
	int script;
	unsigned tfu_mask, big_mask;
	enum kind kind;
	uint32_t job; /* the job the failure is in */
	bool reset_fails;
} S;

/* the model GPU */
static struct {
	uint32_t status, unmasked;
	uint32_t running;  /* 0, V3D_SS_BIN, V3D_SS_RENDER or V3D_SS_TFU */
	uint32_t fence;    /* the job whose stage runs */
	uint32_t want_mem; /* the binner waits for a block */
	uint32_t fed, dead, slow_ok;
	uint32_t locked;
	uint32_t clock;
	uint32_t hung;
	uint32_t status_at_quiet;
} G;

/* what happened, and the OSAL's own state */
static struct {
	uint32_t submitted, completed, prev_completed;
	int32_t last_rc, prev_rc;
	uint32_t refused, last_bin, direct_tfu, job_open, nfree;
	struct {
		uint8_t big, cleared, bin, binned, render, render_done, clean, clean_dead, reset, completed;
		uint8_t tfu_q, tfu_started, tfu_ok, tfu_failed, tfu_dropped, refused;
		int32_t rc;
	} job[JOBS + 2];
	struct {
		uint32_t fence;
		uint8_t released;
	} fr[FREES];
} T;

static struct v3d_ss M;
static struct v3d_frees frees;

/* the walk */
static struct {
	uint8_t c[4096];
	uint32_t len, pos;
	jmp_buf pruned;
	uint32_t op;
	uint64_t h_op;
	uint32_t relaxes;
	unsigned long runs, cut, states, most;
} W;

#define SEEN_BITS 17u
static uint64_t seen[1u << SEEN_BITS];

static void fail(const char *what, unsigned line)
{
	printf("FAIL line %u: %s\n  script %d tfu 0x%x big 0x%x failure '%s' in job %u%s, at step %u, choices", line, what,
	       S.script, S.tfu_mask, S.big_mask, kind_name[S.kind], S.job, S.reset_fails ? ", reset fails" : "", W.op);
	for (uint32_t i = 0; i < W.pos; i++)
		printf(" %u", W.c[i]);
	printf("\n");
	exit(1);
}
#define CHECK(c) do { if (!(c)) fail(#c, __LINE__); } while (0)

static uint64_t mix(uint64_t h, const void *p, size_t n)
{
	const uint8_t *b = p;
	size_t i = 0;

	for (; i + 8 <= n; i += 8) {
		uint64_t v;

		memcpy(&v, b + i, 8);
		h = (h ^ v) * 0x9e3779b97f4a7c15ull;
		h ^= h >> 29;
	}
	for (; i < n; i++)
		h = (h ^ b[i]) * 0x100000001b3ull;
	return h;
}
static uint64_t mix32(uint64_t h, uint32_t v)
{
	return mix(h, &v, sizeof(v));
}

/* Everything the future depends on (no stamp but the stage's: the others
 * decide nothing). */
static uint64_t state_hash(void)
{
	uint64_t h = 0xcbf29ce484222325ull;

	h = mix(h, &G, sizeof(G));
	h = mix(h, &T, sizeof(T));
	h = mix32(h, M.stage);
	h = mix32(h, M.c_stage);
	h = mix32(h, M.run.fence);
	h = mix32(h, M.parked);
	h = mix32(h, M.parked ? M.park.fence : 0);
	h = mix32(h, M.tfu_n);
	for (uint32_t i = 0; i < M.tfu_n; i++)
		h = mix32(mix32(h, M.tfu[i].fence), M.tfu[i].w[0]);
	h = mix32(h, M.ended_n);
	for (uint32_t i = 0; i < M.ended_n; i++)
		h = mix32(h, M.ended[i].fence);
	h = mix32(h, M.stage == V3D_SS_STOPPED ? (uint32_t)M.stop_stage * 16u + (uint32_t)M.why : 0);
	h = mix32(h, M.stage == V3D_SS_STOPPED ? (uint32_t)M.why_rc : 0);
	h = mix32(h, frees.q.n);
	for (unsigned i = 0; i < frees.q.n; i++)
		h = mix32(mix32(h, frees.q.e[i].fence), frees.q.e[i].p.granule);
	return h;
}

static bool seen_before(uint64_t key)
{
	uint64_t k = key ? key : 1;

	for (uint32_t i = (uint32_t)(k >> 7);; i++) {
		uint64_t *e = &seen[i & ((1u << SEEN_BITS) - 1)];

		if (*e == k)
			return true;
		if (*e == 0) {
			*e = k;
			W.states++;
			CHECK(W.states < (1u << SEEN_BITS) / 2);
			return false;
		}
	}
}

/* One choice of the walk: a state met before, in a step that went the same
 * way, is not walked again. */
static uint32_t choose(void)
{
	uint32_t c;

	if (W.pos < W.len) {
		c = W.c[W.pos++];
	} else {
		const uint64_t sh = state_hash();

		if (seen_before(mix(mix(mix32(0x9e3779b97f4a7c15ull, W.op), &W.h_op, sizeof(W.h_op)), &sh, sizeof(sh))))
			longjmp(W.pruned, 1);
		CHECK(W.len < sizeof(W.c));
		W.c[W.len++] = 0;
		W.pos++;
		c = 0;
	}
	W.h_op = mix32(W.h_op, c + 1);
	return c;
}

/* ---- the GPU ------------------------------------------------------------- */

static bool plan(enum kind k)
{
	return S.kind == k && S.job == G.fence;
}

static bool gpu_can(void)
{
	if (G.hung && !G.running)
		return false;
	switch (G.running) {
	case V3D_SS_BIN:
		return !G.want_mem && !G.dead && !plan(K_BIN_NEVER);
	case V3D_SS_RENDER:
		return !plan(K_RENDER_NEVER) && (!plan(K_RENDER_SLOW) || G.slow_ok);
	case V3D_SS_TFU:
		return !plan(K_TFU_NEVER);
	default:
		return false;
	}
}

static void gpu_step(void)
{
	switch (G.running) {
	case V3D_SS_BIN:
		if (plan(K_BIN_FAULT)) {
			G.status |= V3D_SS_FAULT;
			G.dead = 1;
		} else if (plan(K_BIN_DRY) || (plan(K_BIN_FED) && !G.fed)) {
			G.status |= V3D_SS_OUTOMEM;
			G.want_mem = 1;
			G.fed = 1;
		} else {
			G.status |= V3D_SS_FLDONE;
			G.running = 0;
		}
		return;
	case V3D_SS_RENDER:
		G.running = 0;
		if (plan(K_RENDER_FAULT)) {
			G.status |= V3D_SS_FAULT | V3D_SS_FRDONE;
		} else {
			G.status |= V3D_SS_FRDONE;
			T.job[G.fence].render_done = 1;
		}
		return;
	case V3D_SS_TFU:
		G.running = 0;
		G.status |= plan(K_TFU_FAULT) ? (V3D_SS_FAULT | V3D_SS_TFUC) : V3D_SS_TFUC;
		return;
	default:
		return;
	}
}

/* the interrupt line is level-triggered: the handler runs until it is low */
static void deliver(void)
{
	for (unsigned n = 0; !G.locked && (G.status & G.unmasked & 0xfu); n++) {
		CHECK(n < 16); /* an interrupt that is never acknowledged */
		G.locked = 1;
		v3d_ss_irq(&M);
		G.locked = 0;
	}
}

enum { P_LOCK, P_UNLOCK, P_RELAX };

static void point(int kind)
{
	const uint64_t sh = state_hash();

	W.h_op = mix(mix32(W.h_op, 0x100u + (uint32_t)kind), &sh, sizeof(sh));
	if (kind == P_LOCK) {
		/* a bit may rise while the thread holds the lock: the interrupt
		 * waits for the unlock */
		if (gpu_can() && choose())
			gpu_step();
		return;
	}
	deliver();
	if (kind == P_RELAX) {
		/* the thread waits: the GPU goes on, or time passes */
		CHECK(++W.relaxes < 200);
		if (gpu_can()) {
			gpu_step();
		} else if (G.running && !G.dead && !G.want_mem) {
			G.clock += HANG;
			if (plan(K_RENDER_SLOW))
				G.slow_ok = 1;
		}
		deliver();
		return;
	}
	while (gpu_can() && choose()) {
		gpu_step();
		deliver();
	}
}

/* ---- the hardware steps -------------------------------------------------- */

static void o_lock(void *ctx)
{
	(void)ctx;
	CHECK(!G.locked);
	point(P_LOCK);
	G.locked = 1;
}
static void o_unlock(void *ctx)
{
	(void)ctx;
	CHECK(G.locked);
	G.locked = 0;
	point(P_UNLOCK);
}
static uint32_t o_now(void *ctx)
{
	(void)ctx;
	return G.clock;
}
static uint32_t o_status(void *ctx)
{
	(void)ctx;
	CHECK(G.locked);
	return G.status;
}
static void o_ack(void *ctx, uint32_t bits)
{
	(void)ctx;
	CHECK(G.locked && !(bits & ~(V3D_SS_FLDONE | V3D_SS_OUTOMEM | V3D_SS_FRDONE)));
	G.status &= ~bits;
}
static void o_mask(void *ctx, uint32_t bits)
{
	(void)ctx;
	CHECK(G.locked);
	G.unmasked &= ~bits;
}
static void o_quiet(void *ctx)
{
	(void)ctx;
	CHECK(G.locked);
	G.status_at_quiet = G.status;
	G.unmasked = 0;
}
static bool o_overflow(void *ctx)
{
	(void)ctx;
	CHECK(G.locked && G.running == V3D_SS_BIN && G.want_mem);
	if (plan(K_BIN_DRY))
		return false;
	G.want_mem = 0;
	return true;
}

/* job f's work on the GPU is over: rendered and clean with its TFU jobs run
 * and none left, or failed and reset */
static bool settled(uint32_t f)
{
	if (f == 0)
		return true;
	for (uint32_t i = 0; i < M.tfu_n; i++)
		if (M.tfu[i].fence == f)
			return false;
	if (G.running && G.fence == f)
		return T.job[f].reset && G.hung; /* a reset that failed left it */
	if (T.job[f].reset || T.job[f].clean_dead)
		return true;
	return T.job[f].render_done && T.job[f].clean && T.job[f].tfu_started == T.job[f].tfu_ok + T.job[f].tfu_failed;
}

static void o_clear(void *ctx, const struct v3d_ss_job *j)
{
	(void)ctx;
	CHECK(j->fence >= 1 && j->fence <= JOBS);
	/* the array is every job's: nothing may run while it is cleared */
	CHECK(!G.running && settled(j->fence - 1));
	CHECK(!G.locked || j->tile_state_size <= V3D_SS_ISR_CLEAR_MAX);
	CHECK(!T.job[j->fence].cleared && !T.job[j->fence].bin);
	T.job[j->fence].cleared = 1;
}
static void o_bin(void *ctx, const struct v3d_ss_job *j)
{
	const uint32_t f = j->fence;

	(void)ctx;
	CHECK(G.locked && !G.hung);
	CHECK(!G.running);               /* one job at a time */
	CHECK(f == T.last_bin + 1);      /* in submit order, none lost */
	CHECK(T.job[f].cleared && !T.job[f].bin); /* cleared first, started once */
	CHECK(settled(f - 1));           /* after the job before it, its clean and its TFU jobs */
	CHECK(M.stage == V3D_SS_BIN && M.run.fence == f);
	T.job[f].bin = 1;
	T.last_bin = f;
	G.status &= ~(V3D_SS_FLDONE | V3D_SS_OUTOMEM);
	G.unmasked |= V3D_SS_FLDONE | V3D_SS_OUTOMEM;
	G.running = V3D_SS_BIN;
	G.fence = f;
	G.want_mem = G.fed = G.dead = G.slow_ok = 0;
}
static void o_binned(void *ctx, const struct v3d_ss_job *j)
{
	(void)ctx;
	CHECK(G.locked && !G.running && T.job[j->fence].bin && !T.job[j->fence].binned);
	CHECK(!(G.status & V3D_SS_FLDONE) && !(G.unmasked & (V3D_SS_FLDONE | V3D_SS_OUTOMEM)));
	T.job[j->fence].binned = 1;
}
static void o_render(void *ctx, const struct v3d_ss_job *j)
{
	(void)ctx;
	CHECK(G.locked && !G.running && T.job[j->fence].binned && !T.job[j->fence].render);
	CHECK(G.fence == j->fence && M.stage == V3D_SS_RENDER);
	T.job[j->fence].render = 1;
	G.status &= ~V3D_SS_FRDONE;
	G.unmasked |= V3D_SS_FRDONE;
	G.running = V3D_SS_RENDER;
}
static int o_clean(void *ctx)
{
	const uint32_t f = M.run.fence;

	(void)ctx;
	CHECK(G.locked && !G.running && T.job[f].render_done && !T.job[f].clean);
	CHECK(!(G.status & (V3D_SS_FRDONE | V3D_SS_FAULT)) && !(G.unmasked & V3D_SS_FRDONE));
	if (S.job == f && (S.kind == K_CLEAN_SLOW || S.kind == K_CLEAN_DEAD))
		return -1;
	T.job[f].clean = 1;
	return 0;
}
static int o_tfu_start(void *ctx, const uint32_t w[8])
{
	const uint32_t f = w[0] >> 8, idx = w[0] & 0xffu;

	(void)ctx;
	CHECK(G.locked && !G.running && !G.hung); /* never beside a render */
	CHECK(f == M.run.fence && T.job[f].render_done && T.job[f].clean);
	CHECK(idx == T.job[f].tfu_started && !T.job[f].tfu_failed); /* in the order queued */
	T.job[f].tfu_started++;
	if (S.job == f && S.kind == K_TFU_BUSY)
		return -EBUSY;
	G.status &= ~V3D_SS_TFUC;
	G.unmasked |= V3D_SS_TFUC;
	G.running = V3D_SS_TFU;
	G.fence = f;
	return 0;
}
static int o_tfu_end(void *ctx)
{
	(void)ctx;
	CHECK(G.locked && !G.running && (G.status & V3D_SS_TFUC) && !(G.unmasked & V3D_SS_TFUC));
	G.status &= ~V3D_SS_TFUC;
	if (S.job == M.run.fence && S.kind == K_TFU_NOCOUNT)
		return -EIO;
	T.job[M.run.fence].tfu_ok++;
	return 0;
}

/* ---- the thread's side: the OSAL in small -------------------------------- */

static void release(const struct v3d_frees_run *r)
{
	CHECK(r->granule < T.nfree && !T.fr[r->granule].released);
	/* no free goes back before the job that may read it is over */
	CHECK(T.fr[r->granule].fence <= T.completed);
	T.fr[r->granule].released = 1;
}
static void drain(void)
{
	if (!G.hung)
		v3d_frees_drain(&frees, T.completed, release);
}
static void complete(uint32_t f, int rc)
{
	CHECK(!G.locked);
	CHECK(f == T.completed + 1 && f <= T.submitted); /* each fence once, in order */
	CHECK(!T.job[f].completed);
	T.job[f].completed = 1;
	T.job[f].rc = rc;
	T.prev_completed = T.completed;
	T.prev_rc = T.last_rc;
	T.completed = f;
	T.last_rc = rc;
	drain();
}
static void gpu_reset(uint32_t f)
{
	T.job[f].reset = 1;
	if (S.reset_fails) {
		G.hung = 1;
		return;
	}
	G.status = G.unmasked = G.running = G.want_mem = G.dead = 0;
}

static void o_ended(void *ctx, const struct v3d_ss_job *j, int rc)
{
	(void)ctx;
	/* a fence completes after its job's work, its TFU jobs included */
	CHECK(T.job[j->fence].bin && settled(j->fence));
	complete(j->fence, rc);
}
static int o_job_failed(void *ctx, const struct v3d_ss_stop *s)
{
	const uint32_t f = s->job.fence;
	const enum kind k = S.job == f ? S.kind : K_NONE;

	(void)ctx;
	CHECK(!G.locked && M.stage == V3D_SS_STOPPED && !T.job[f].reset);
	if (s->stage == V3D_SS_BIN) {
		CHECK((s->why == V3D_SS_WHY_DRY && k == K_BIN_DRY) || (s->why == V3D_SS_WHY_FAULT && k == K_BIN_FAULT) ||
		      (s->why == V3D_SS_WHY_LATE && k == K_BIN_NEVER));
	} else {
		CHECK(s->stage == V3D_SS_RENDER);
		CHECK((s->why == V3D_SS_WHY_FAULT && k == K_RENDER_FAULT) ||
		      (s->why == V3D_SS_WHY_LATE && (k == K_RENDER_NEVER || k == K_RENDER_SLOW)));
		/* a render whose done bit was up when the bound was read has ended */
		CHECK(s->why != V3D_SS_WHY_LATE || !(G.status_at_quiet & V3D_SS_FRDONE));
	}
	gpu_reset(f);
	return s->why == V3D_SS_WHY_DRY ? -ENOMEM : s->why == V3D_SS_WHY_FAULT ? -EFAULT : -ETIMEDOUT;
}
static int o_clean_full(void *ctx)
{
	const uint32_t f = M.run.fence;

	(void)ctx;
	CHECK(!G.locked && M.stage == V3D_SS_STOPPED && !G.running && T.job[f].render_done && !T.job[f].clean);
	if (S.job == f && S.kind == K_CLEAN_DEAD) {
		T.job[f].clean_dead = 1;
		return -ETIMEDOUT;
	}
	CHECK(S.job == f && S.kind == K_CLEAN_SLOW);
	T.job[f].clean = 1;
	return 0;
}
static void o_tfu_failed(void *ctx, const struct v3d_ss_stop *s)
{
	const uint32_t f = s->job.fence;
	const enum kind k = S.job == f ? S.kind : K_NONE;

	(void)ctx;
	CHECK(!G.locked && M.stage == V3D_SS_STOPPED && s->stage == V3D_SS_TFU);
	CHECK((s->why == V3D_SS_WHY_FAULT && k == K_TFU_FAULT) || (s->why == V3D_SS_WHY_LATE && k == K_TFU_NEVER) ||
	      (s->why == V3D_SS_WHY_TFU && s->rc == -EIO && k == K_TFU_NOCOUNT) ||
	      (s->why == V3D_SS_WHY_TFU && s->rc == -EBUSY && k == K_TFU_BUSY));
	T.job[f].tfu_failed++;
	if (s->why != V3D_SS_WHY_TFU)
		gpu_reset(f);
}
static void o_tfu_dropped(void *ctx, uint32_t fence, uint32_t n)
{
	(void)ctx;
	CHECK(!G.locked && n);
	T.job[fence].tfu_dropped += (uint8_t)n;
}
static bool o_hung(void *ctx)
{
	(void)ctx;
	return G.hung;
}
static void o_refused(void *ctx, const struct v3d_ss_job *j)
{
	(void)ctx;
	CHECK(G.hung && !T.job[j->fence].bin);
	T.job[j->fence].refused = 1;
	T.refused++;
	complete(j->fence, -EIO);
}
static void o_relax(void *ctx)
{
	(void)ctx;
	CHECK(!G.locked);
	point(P_RELAX);
}

static const struct v3d_ss_ops ops = {
	.lock = o_lock, .unlock = o_unlock, .now = o_now, .status = o_status, .ack = o_ack, .mask = o_mask,
	.quiet = o_quiet, .overflow = o_overflow, .clear = o_clear, .bin = o_bin, .binned = o_binned,
	.render = o_render, .clean = o_clean, .tfu_start = o_tfu_start, .tfu_end = o_tfu_end,
	.ended = o_ended, .job_failed = o_job_failed, .clean_full = o_clean_full, .tfu_failed = o_tfu_failed,
	.tfu_dropped = o_tfu_dropped, .hung = o_hung, .refused = o_refused, .relax = o_relax,
};

/* z_submit */
static void t_submit(void)
{
	v3d_ss_unpark(&M);
	const uint32_t f = ++T.submitted;

	CHECK(f <= JOBS);
	T.job[f].big = (S.big_mask >> (f - 1)) & 1u;
	if (G.hung) {
		T.job[f].refused = 1;
		T.refused++;
		complete(f, -EIO);
		return;
	}
	const struct v3d_ss_job j = {
		.fence = f,
		.tile_state_size = T.job[f].big ? V3D_SS_ISR_CLEAR_MAX + 64u : 4096u,
		.c0 = G.clock,
	};
	v3d_ss_submit(&M, &j);
}

/* z_wait */
static int t_wait(uint32_t f, bool poll)
{
	CHECK(f >= 1 && f <= T.submitted);
	v3d_ss_look(&M);
	while (f > T.completed) {
		if (poll)
			return 1;
		o_relax(NULL);
		v3d_ss_look(&M);
	}
	if (f == T.completed)
		return T.last_rc;
	return f == T.prev_completed ? T.prev_rc : 0;
}

/* osal_v3d_tfu: alone on the idle GPU */
static void t_tfu_now(void)
{
	if (G.hung)
		return;
	v3d_ss_wait_idle(&M);
	if (G.hung)
		return;
	CHECK(M.stage == V3D_SS_IDLE && !M.parked && !G.running && settled(T.submitted));
	CHECK(T.completed == T.submitted);
	CHECK(!(G.unmasked & V3D_SS_TFUC));
	T.direct_tfu++;
}

/* OSAL_QUERY_V3D_TFU_QUEUE, and the backend's answer to a full queue */
static void t_tfuq(void)
{
	const uint32_t newest = T.submitted;
	uint32_t w[8] = { (newest << 8) | T.job[newest].tfu_q }, fence = 0;
	int rc = G.hung ? 1 : v3d_ss_tfu_queue(&M, w, &fence);

	if (rc < 0) {
		(void)t_wait(newest, false);
		rc = 1;
	}
	if (rc == 1) {
		t_tfu_now();
		return;
	}
	CHECK(fence == newest); /* behind the newest job, never an older one */
	T.job[newest].tfu_q++;
}

static void t_poll_and_drain(void)
{
	if (G.hung)
		return;
	v3d_ss_look(&M);
	drain();
}

static void t_free(void)
{
	if (G.hung)
		return; /* the OSAL keeps it: the hung job may use it */
	t_poll_and_drain();
	CHECK(T.nfree < FREES);
	const uint32_t id = T.nfree++;

	T.fr[id].fence = T.job_open ? T.submitted + 1 : T.submitted;
	CHECK(v3d_frees_free(&frees, id, 1, 1, T.submitted, T.completed, (pf_wait_fn)0, release) == 0);
}

static void t_alloc(bool all)
{
	if (frees.q.n)
		t_poll_and_drain();
	if (all) {
		if (T.submitted != T.completed)
			v3d_ss_wait_idle(&M);
		drain();
	}
}

/* The thread makes no call: what the interrupt alone gets done. */
static void t_quiesce(void)
{
	deliver();
	while (gpu_can()) {
		gpu_step();
		deliver();
	}
	if (S.kind != K_NONE && S.kind != K_BIN_FED)
		return;
	/* every job up to the first large tile state behind a running job has
	 * run to its end, TFU jobs included, with no look at all */
	if (M.parked) {
		CHECK(M.stage == V3D_SS_IDLE && T.job[M.park.fence].big && settled(M.park.fence - 1));
		return;
	}
	CHECK(M.stage == V3D_SS_IDLE && !G.running && M.tfu_n == 0);
	for (uint32_t f = 1; f <= T.submitted; f++)
		CHECK(T.job[f].bin && T.job[f].render_done && T.job[f].clean && T.job[f].tfu_ok == T.job[f].tfu_q);
}

/* ---- the scripts --------------------------------------------------------- */

#define TQ(n) { O_TFUQ, (n) } /* only when bit n - 1 of the TFU pattern is set */

/* a frame's shape: three jobs, waits out of order, frees with a job open and
 * closed, allocations, a poll */
static const struct step script0[] = {
	{ O_OPEN, 0 }, { O_FREE, 0 }, { O_SUBMIT, 0 }, { O_CLOSE, 0 }, TQ(1), { O_COMPLETED, 0 },
	{ O_OPEN, 0 }, { O_FREE, 0 }, { O_SUBMIT, 0 }, { O_CLOSE, 0 }, TQ(2), { O_ALLOC, 0 }, { O_FREE, 0 },
	{ O_POLL, 1 }, { O_SUBMIT, 0 }, TQ(3), { O_WAIT, 2 }, { O_COMPLETED, 0 }, { O_FREE, 0 }, { O_POLL, 3 },
	{ O_WAIT, 3 }, { O_ALLOC_ALL, 0 }, { O_END, 0 },
};
/* the swap's copy: two jobs, then no call at all while the GPU works */
static const struct step script1[] = {
	{ O_SUBMIT, 0 }, TQ(1), { O_SUBMIT, 0 }, TQ(2), { O_FREE, 0 }, { O_QUIESCE, 0 }, { O_WAIT, 2 }, { O_WAIT, 1 },
	{ O_SUBMIT, 0 }, TQ(3), { O_QUIESCE, 0 }, { O_COMPLETED, 0 }, { O_ALLOC_ALL, 0 }, { O_END, 0 },
};
/* two TFU jobs behind one job, and a queue filled to its end */
static const struct step script2[] = {
	{ O_SUBMIT, 0 }, { O_TFUQ, 0 }, { O_TFUQ, 0 }, { O_SUBMIT, 0 }, { O_TFUQ, 0 }, { O_QUIESCE, 0 },
	{ O_SUBMIT, 0 }, { O_TFUQ, 0 }, { O_TFUQ, 0 }, { O_TFUQ, 0 }, { O_TFUQ, 0 }, { O_TFUQ, 0 }, { O_WAIT, 3 },
	{ O_END, 0 },
};
static const struct step *const scripts[] = { script0, script1, script2 };
#define NSCRIPTS 3

static int expected_rc(uint32_t f)
{
	if (S.job != f)
		return 0;
	switch (S.kind) {
	case K_BIN_DRY:
		return -ENOMEM;
	case K_BIN_FAULT:
	case K_RENDER_FAULT:
		return -EFAULT;
	case K_BIN_NEVER:
	case K_RENDER_NEVER:
	case K_CLEAN_DEAD:
		return -ETIMEDOUT;
	default:
		return 0;
	}
}

static void run(void)
{
	memset(&G, 0, sizeof(G));
	memset(&T, 0, sizeof(T));
	memset(&M, 0, sizeof(M));
	memset(&frees, 0, sizeof(frees));
	M.ops = &ops;
	M.hang = HANG;
	W.relaxes = 0;

	const struct step *sc = scripts[S.script];

	for (W.op = 0; sc[W.op].op != O_END; W.op++) {
		const struct step st = sc[W.op];

		W.h_op = 0;
		switch (st.op) {
		case O_OPEN:
		case O_CLOSE:
			T.job_open = st.op == O_OPEN;
			frees.job_open = T.job_open;
			if (!T.job_open)
				drain();
			break;
		case O_SUBMIT:
			t_submit();
			break;
		case O_TFUQ:
			if (st.arg == 0 || (S.tfu_mask >> (st.arg - 1)) & 1u)
				t_tfuq();
			break;
		case O_COMPLETED:
			v3d_ss_look(&M);
			break;
		case O_POLL:
		case O_WAIT: {
			const int rc = t_wait(st.arg, st.op == O_POLL);

			/* wait's answer is the job's own result */
			CHECK(rc == 1 ? st.op == O_POLL : (T.job[st.arg].completed && rc == T.job[st.arg].rc));
			break;
		}
		case O_FREE:
			t_free();
			break;
		case O_ALLOC:
		case O_ALLOC_ALL:
			t_alloc(st.op == O_ALLOC_ALL);
			break;
		case O_QUIESCE:
			t_quiesce();
			break;
		default:
			break;
		}
	}
	/* the end: every fence waited for */
	W.h_op = 0;
	for (uint32_t f = 1; f <= T.submitted; f++)
		(void)t_wait(f, false);
	v3d_ss_wait_idle(&M);
	drain();

	CHECK(T.submitted == JOBS && T.completed == T.submitted);
	CHECK(M.stage == V3D_SS_IDLE && !M.parked && M.ended_n == 0 && M.tfu_n == 0);
	if (!G.hung)
		CHECK(!G.running && !G.unmasked && frees.q.n == 0);
	for (uint32_t f = 1; f <= JOBS; f++) {
		CHECK(T.job[f].completed);
		if (T.job[f].refused) {
			/* after a failed reset nothing runs */
			CHECK(G.hung && !T.job[f].bin && T.job[f].rc == -EIO && !T.job[f].tfu_started);
		} else if (S.job == f && S.kind == K_RENDER_SLOW) {
			CHECK(T.job[f].rc == 0 || (T.job[f].rc == -ETIMEDOUT && T.job[f].reset));
		} else {
			CHECK(T.job[f].bin && T.job[f].rc == expected_rc(f));
		}
		/* no TFU job lost: each one queued ran, failed or was dropped,
		 * and one is dropped only behind a failure */
		CHECK(T.job[f].tfu_ok + T.job[f].tfu_failed + T.job[f].tfu_dropped == T.job[f].tfu_q);
		CHECK(!T.job[f].tfu_dropped || T.job[f].rc != 0 || T.job[f].tfu_failed);
		CHECK(T.job[f].tfu_failed <= 1);
		if (S.kind == K_NONE || S.kind == K_BIN_FED)
			CHECK(T.job[f].tfu_ok == T.job[f].tfu_q && !T.job[f].reset);
	}
	if (!G.hung)
		for (uint32_t i = 0; i < T.nfree; i++)
			CHECK(T.fr[i].released);
}

static void walk(void)
{
	memset(seen, 0, sizeof(seen));
	W.states = 0;
	W.len = 0;
	for (;;) {
		W.pos = 0;
		if (setjmp(W.pruned) == 0) {
			run();
			W.runs++;
		} else {
			W.cut++;
		}
		while (W.len && W.c[W.len - 1] == 1)
			W.len--;
		if (!W.len)
			break;
		W.c[W.len - 1] = 1;
	}
	if (W.states > W.most)
		W.most = W.states;
}

int main(void)
{
	unsigned long walks = 0;

	for (S.script = 0; S.script < NSCRIPTS; S.script++) {
		const unsigned masks = S.script == 2 ? 1 : 8;

		for (S.tfu_mask = 0; S.tfu_mask < masks; S.tfu_mask++) {
			for (int k = K_NONE; k < K_N; k++) {
				/* a failure: with a TFU job behind every job, and (where
				 * the failure is not a TFU job's) with none */
				if (k != K_NONE && S.script != 2 && S.tfu_mask != 7 && (S.tfu_mask != 0 || k >= K_TFU_FAULT))
					continue;
				S.kind = (enum kind)k;
				for (S.job = 1; S.job <= (k == K_NONE ? 1u : JOBS); S.job++) {
					for (int rf = 0; rf <= (k == K_NONE || k == K_BIN_FED || k == K_CLEAN_SLOW ? 0 : 1); rf++) {
						S.reset_fails = rf;
						S.big_mask = 0;
						walk();
						walks++;
					}
				}
			}
			/* a tile state too large for the interrupt, in each job */
			S.kind = K_NONE;
			S.job = 1;
			S.reset_fails = false;
			for (S.big_mask = 1; S.big_mask < 8 && (S.tfu_mask == 0 || S.tfu_mask == 7 || S.script == 2);
			     S.big_mask++) {
				walk();
				walks++;
			}
		}
	}
	printf("v3d_self_start model: %lu walks, %lu orders run to the end, %lu cut at a state already walked "
	       "(%lu states in the largest walk)\n", walks, W.runs, W.cut, W.most);
	return 0;
}
"##;

const REGISTERS: &str = r##"
/* The same machine on driver/src/v3d/v3d_hw.c and the register model of
 * tools/v3d/hw_mock_test.c, through the register half of the header (the
 * functions zephyr_v3d.c gives the machine). The writes of two jobs with a
 * TFU job between them must be the writes the OSAL makes without the option,
 * in the same order, but for the interrupt masks; and the interrupt line must
 * be low whenever the handler returns. */
#define main hw_mock_main
#include "hw_mock_test.c"
#undef main

#define V3D_SELF_START_HW
#include "v3d_self_start.h"

#define BIN_IRQS (V3D_CTL_0_INT_STS_INT_FLDONE_SET | V3D_CTL_0_INT_STS_INT_OUTOMEM_SET)

static struct v3d_ss M;
static const uint32_t ov_blocks[2] = { 0x00700000u, 0x00740000u };
static struct v3d_bin_overflow ov;
static struct v3d_ss_hw hw = { .regs = &R, .ov = &ov };

/* the interrupt masks, followed from the write log (1: masked) */
static uint32_t core_msk, hub_msk;
static unsigned cursor;

static void fresh(void)
{
	reset_model();
	v3d_irq_quiesce(&R);
	v3d_caches_init(&R);
	nlog = 0;
	cursor = 0;
	core_msk = hub_msk = ~0u;
	ov = (struct v3d_bin_overflow){ ov_blocks, 2, 256 * 1024, 0 };
}

static bool line(void)
{
	for (; cursor < nlog; cursor++) {
		const struct wr w = wlog[cursor];

		if (w.blk == 'C' && w.off == V3D_CTL_0_INT_MSK_SET)
			core_msk |= w.val;
		if (w.blk == 'C' && w.off == V3D_CTL_0_INT_MSK_CLR)
			core_msk &= ~w.val;
		if (w.blk == 'H' && w.off == V3D_HUB_CTL_INT_MSK_SET)
			hub_msk |= w.val;
		if (w.blk == 'H' && w.off == V3D_HUB_CTL_INT_MSK_CLR)
			hub_msk &= ~w.val;
	}
	return (core[V3D_CTL_0_INT_STS / 4] & ~core_msk) || (hub[V3D_HUB_CTL_INT_STS / 4] & ~hub_msk);
}

/* the handler, as often as the level-triggered line asks */
static unsigned pump(void)
{
	unsigned n = 0;

	while (line() && n < 64) {
		v3d_ss_irq(&M);
		n++;
	}
	return n;
}

/* what the thread was told */
static struct {
	uint32_t ended[8];
	int rc[8];
	unsigned n, job_failed, tfu_failed, dropped;
	struct v3d_ss_stop stop;
	bool hung;
} seen;

static void o_lock(void *c) { (void)c; }
static void o_unlock(void *c) { (void)c; }
static uint32_t o_now(void *c) { (void)c; return now_us; }
static uint32_t o_status(void *c) { return v3d_ss_hw_status(c); }
static void o_ack(void *c, uint32_t b) { v3d_ss_hw_ack(c, b); }
static void o_mask(void *c, uint32_t b) { v3d_ss_hw_mask(c, b); }
static void o_quiet(void *c) { v3d_ss_hw_quiet(c); }
static bool o_overflow(void *c) { return v3d_ss_hw_overflow(c); }
static void o_clear(void *c, const struct v3d_ss_job *j) { (void)c; (void)j; }
static void o_bin(void *c, const struct v3d_ss_job *j) { v3d_ss_hw_bin(c, j); }
static void o_binned(void *c, const struct v3d_ss_job *j) { (void)c; (void)j; }
static void o_render(void *c, const struct v3d_ss_job *j) { v3d_ss_hw_render(c, j); }
static int o_clean(void *c) { return v3d_ss_hw_clean(c); }
static int o_tfu_start(void *c, const uint32_t w[8]) { return v3d_ss_hw_tfu_start(c, w); }
static int o_tfu_end(void *c) { return v3d_ss_hw_tfu_end(c); }
static void o_ended(void *c, const struct v3d_ss_job *j, int rc)
{
	(void)c;
	seen.ended[seen.n] = j->fence;
	seen.rc[seen.n++] = rc;
}
static int o_job_failed(void *c, const struct v3d_ss_stop *s)
{
	(void)c;
	seen.job_failed++;
	seen.stop = *s;
	v3d_irq_quiesce(&R); /* the reset's first and last step */
	return s->why == V3D_SS_WHY_DRY ? -ENOMEM : s->why == V3D_SS_WHY_FAULT ? -EFAULT : -ETIMEDOUT;
}
static int o_clean_full(void *c) { (void)c; return v3d_caches_clean(&R); }
static void o_tfu_failed(void *c, const struct v3d_ss_stop *s)
{
	(void)c;
	seen.tfu_failed++;
	seen.stop = *s;
	if (s->why != V3D_SS_WHY_TFU)
		v3d_irq_quiesce(&R);
}
static void o_tfu_dropped(void *c, uint32_t f, uint32_t n) { (void)c; (void)f; seen.dropped += n; }
static bool o_hung(void *c) { (void)c; return seen.hung; }
static void o_refused(void *c, const struct v3d_ss_job *j) { o_ended(c, j, -EIO); }
static void o_relax(void *c) { (void)c; now_us += 100; }

static const struct v3d_ss_ops ops = {
	.lock = o_lock, .unlock = o_unlock, .now = o_now, .status = o_status, .ack = o_ack, .mask = o_mask,
	.quiet = o_quiet, .overflow = o_overflow, .clear = o_clear, .bin = o_bin, .binned = o_binned,
	.render = o_render, .clean = o_clean, .tfu_start = o_tfu_start, .tfu_end = o_tfu_end,
	.ended = o_ended, .job_failed = o_job_failed, .clean_full = o_clean_full, .tfu_failed = o_tfu_failed,
	.tfu_dropped = o_tfu_dropped, .hung = o_hung, .refused = o_refused, .relax = o_relax,
};

static const struct v3d_ss_job J1 = {
	.fence = 1, .bcl_start = 0x10000, .bcl_end = 0x10011, .rcl_start = 0x11000, .rcl_end = 0x1107f,
	.tile_alloc = 0x20000, .tile_alloc_size = 0x4000, .tile_state = 0x30000, .tile_state_size = 0x1000,
};
static const struct v3d_ss_job J2 = {
	.fence = 2, .bcl_start = 0x40000, .bcl_end = 0x40021, .rcl_start = 0x41000, .rcl_end = 0x4103f,
	.tile_alloc = 0x50000, .tile_alloc_size = 0x4000, .tile_state = 0x30000, .tile_state_size = 0x1000,
};
static const struct v3d_tfu_job TFU = {
	.icfg = 0x3a00, .iia = 0x200000, .iis = 0x100, .ica = 0, .iua = 0, .ioa = 0x100030, .ios = 0x01000100,
	.coef0 = 0,
};
static const uint32_t TFU_W[8] = { 0x3a00, 0x200000, 0x100, 0, 0, 0x100030, 0x01000100, 0 };

static void machine(void)
{
	fresh();
	memset(&seen, 0, sizeof(seen));
	memset(&M, 0, sizeof(M));
	M.ops = &ops;
	M.ctx = &hw;
	M.hang = 4000000;
}

/* zephyr_v3d.c without the option, a job from its start to its fence:
 * start_job, v3d_isr at FLDONE, finish_inflight */
static void today_job(const struct v3d_ss_job *j, const struct v3d_tfu_job *tfu)
{
	struct v3d_stall st;
	struct v3d_tfu_status ts;

	sys_write32(BIN_IRQS, R.core + V3D_CTL_0_INT_CLR);
	sys_write32(BIN_IRQS, R.core + V3D_CTL_0_INT_MSK_CLR);
	v3d_submit_bin(&R, j->bcl_start, j->bcl_end, j->tile_alloc, j->tile_alloc_size, j->tile_state);
	sys_write32(sys_read32(R.core + V3D_CTL_0_INT_STS) & BIN_IRQS, R.core + V3D_CTL_0_INT_CLR);
	sys_write32(BIN_IRQS, R.core + V3D_CTL_0_INT_MSK_SET);
	v3d_submit_render(&R, j->rcl_start, j->rcl_end);
	CHECK(v3d_wait(&R, V3D_CTL_0_INT_STS_INT_FRDONE_SET, 4000000, &st) == 0, "today: the render's wait");
	CHECK(v3d_caches_clean(&R) == 0, "today: the clean");
	if (tfu)
		CHECK(v3d_tfu_run(&R, tfu, 4000000, &ts) == 0, "today: the TFU job");
}

static bool mask_write(const struct wr *w)
{
	return (w->blk == 'C' && (w->off == V3D_CTL_0_INT_MSK_SET || w->off == V3D_CTL_0_INT_MSK_CLR)) ||
	       (w->blk == 'H' && (w->off == V3D_HUB_CTL_INT_MSK_SET || w->off == V3D_HUB_CTL_INT_MSK_CLR));
}

static unsigned keep_writes(struct wr *out)
{
	unsigned n = 0;

	for (unsigned i = 0; i < nlog; i++)
		if (!mask_write(&wlog[i]))
			out[n++] = wlog[i];
	return n;
}

static void t_same_writes(void)
{
	static struct wr today[512], self[512];
	uint32_t fence = 0;

	fresh();
	today_job(&J1, &TFU);
	today_job(&J2, NULL);
	const unsigned ntoday = keep_writes(today);

	machine();
	v3d_ss_submit(&M, &J1);
	CHECK(M.stage == V3D_SS_BIN && line(), "the bin runs and its interrupt is up");
	CHECK(v3d_ss_tfu_queue(&M, TFU_W, &fence) == 0 && fence == 1, "the TFU job is queued behind job 1");
	v3d_ss_submit(&M, &J2);
	CHECK(M.parked && M.park.fence == 2, "job 2 is parked");
	/* from here the thread makes no call */
	const unsigned irqs = pump();
	CHECK(!line(), "the line is low after %u interrupts", irqs);
	CHECK(M.stage == V3D_SS_IDLE && !M.parked && M.ended_n == 2 && M.tfu_n == 0,
	      "both jobs ended by the interrupt: stage %d parked %d ended %u", M.stage, M.parked, M.ended_n);
	CHECK(M.isr_ended == 2 && M.isr_started == 1 && M.isr_stops == 0 && M.tfu_ran == 1,
	      "ended %u started %u stops %u tfu %u", M.isr_ended, M.isr_started, M.isr_stops, M.tfu_ran);
	CHECK((core_msk & (BIN_IRQS | V3D_CTL_0_INT_STS_INT_FRDONE_SET)) == (BIN_IRQS | V3D_CTL_0_INT_STS_INT_FRDONE_SET) &&
		      (hub_msk & V3D_HUB_CTL_INT_STS_INT_TFUC_SET),
	      "every interrupt of the machine is masked again: core 0x%x hub 0x%x", core_msk, hub_msk);
	CHECK(hub_msk == ~0u, "the hub's MMU interrupts were never unmasked: 0x%x", hub_msk);
	const unsigned nself = keep_writes(self);
	bool same = nself == ntoday;

	for (unsigned i = 0; same && i < nself; i++)
		same = self[i].blk == today[i].blk && self[i].off == today[i].off && self[i].val == today[i].val;
	CHECK(same, "the writes differ from the OSAL's without the option (%u against %u)", nself, ntoday);
	if (!same)
		for (unsigned i = 0; i < nself || i < ntoday; i++)
			printf("  %3u today %c 0x%04x 0x%08x   self %c 0x%04x 0x%08x\n", i, i < ntoday ? today[i].blk : '-',
			       i < ntoday ? today[i].off : 0, i < ntoday ? today[i].val : 0, i < nself ? self[i].blk : '-',
			       i < nself ? self[i].off : 0, i < nself ? self[i].val : 0);
	v3d_ss_look(&M);
	CHECK(seen.n == 2 && seen.ended[0] == 1 && seen.ended[1] == 2 && seen.rc[0] == 0 && seen.rc[1] == 0,
	      "the thread completes fences 1 and 2 in order");
}

static void t_failures(void)
{
	uint32_t fence = 0;

	/* TFUC without the conversion counted: stopped for the thread */
	machine();
	model.tfu_no_count = true;
	v3d_ss_submit(&M, &J1);
	(void)v3d_ss_tfu_queue(&M, TFU_W, &fence);
	v3d_ss_submit(&M, &J2);
	(void)pump();
	CHECK(M.stage == V3D_SS_STOPPED && M.stop_stage == V3D_SS_TFU && M.why == V3D_SS_WHY_TFU && M.why_rc == -EIO &&
		      !line(),
	      "a TFU job that did not count stops the machine: stage %d why %d rc %d", M.stage, M.why, M.why_rc);
	CHECK(M.parked && find('C', V3D_CLE_0_CT0QBA, find('C', V3D_CLE_0_CT0QBA, 0) + 1) < 0,
	      "job 2 was not started behind it");
	v3d_ss_look(&M);
	CHECK(seen.tfu_failed == 1 && seen.n == 1 && seen.ended[0] == 1 && seen.rc[0] == 0 && M.stage == V3D_SS_BIN &&
		      M.run.fence == 2,
	      "the thread settles it: job 1 stands, job 2 starts");
	(void)pump();
	v3d_ss_look(&M);
	CHECK(seen.n == 2 && seen.ended[1] == 2 && seen.rc[1] == 0 && M.stage == V3D_SS_IDLE && !line(), "job 2 ends");

	/* a TFU job that faults raises no TFUC: found at the thread's look */
	machine();
	model.tfu_faults = true;
	v3d_ss_submit(&M, &J1);
	(void)v3d_ss_tfu_queue(&M, TFU_W, &fence);
	(void)pump();
	CHECK(M.stage == V3D_SS_TFU && !line(), "a faulted TFU job raises no interrupt");
	v3d_ss_look(&M);
	CHECK(seen.tfu_failed == 1 && seen.stop.why == V3D_SS_WHY_FAULT && seen.n == 1 && seen.rc[0] == 0 &&
		      M.stage == V3D_SS_IDLE,
	      "the look finds the fault");

	/* an MMU fault in the bin */
	machine();
	model.mmu_fault_on_bin = true;
	v3d_ss_submit(&M, &J1);
	CHECK(pump() == 0 && M.stage == V3D_SS_BIN, "a faulted bin raises no interrupt");
	v3d_ss_look(&M);
	CHECK(seen.job_failed == 1 && seen.stop.stage == V3D_SS_BIN && seen.stop.why == V3D_SS_WHY_FAULT && seen.n == 1 &&
		      seen.rc[0] == -EFAULT,
	      "the look fails the job with -EFAULT");

	/* a render that never ends, with a job parked behind it */
	machine();
	model.render_never_ends = true;
	v3d_ss_submit(&M, &J1);
	v3d_ss_submit(&M, &J2);
	(void)pump();
	v3d_ss_look(&M);
	CHECK(M.stage == V3D_SS_RENDER && seen.n == 0 && seen.job_failed == 0, "a render in time is left alone");
	now_us += 4000000;
	model.render_never_ends = false;
	v3d_ss_look(&M);
	CHECK(seen.job_failed == 1 && seen.stop.stage == V3D_SS_RENDER && seen.stop.why == V3D_SS_WHY_LATE && seen.n == 1 &&
		      seen.rc[0] == -ETIMEDOUT && M.stage == V3D_SS_BIN && M.run.fence == 2,
	      "past the bound the job fails and the parked one starts");
	(void)pump();
	v3d_ss_look(&M);
	CHECK(seen.n == 2 && seen.rc[1] == 0 && !line(), "the parked job ends");

	/* the binner's overflow pool: fed, then dry */
	machine();
	model.oom_blocks = 2;
	v3d_ss_submit(&M, &J1);
	(void)pump();
	v3d_ss_look(&M);
	CHECK(seen.n == 1 && seen.rc[0] == 0 && ov.used == 2 && hw.overflow_fed == 2 &&
		      val_at(find('C', V3D_PTB_0_BPOA, 0)) == ov_blocks[0],
	      "two blocks fed: used %u", ov.used);
	machine();
	model.oom_blocks = 3;
	v3d_ss_submit(&M, &J1);
	(void)pump();
	CHECK(M.stage == V3D_SS_STOPPED && M.why == V3D_SS_WHY_DRY && !line(), "a dry pool stops the machine");
	v3d_ss_look(&M);
	CHECK(seen.job_failed == 1 && seen.n == 1 && seen.rc[0] == -ENOMEM, "the job fails with -ENOMEM");
}

int main(void)
{
	t_same_writes();
	t_failures();
	printf("v3d_self_start registers: %d checks, %d failed\n", checks, failed);
	return failed ? 1 : 0;
}
"##;

/// A protection of src/osal/v3d_self_start.h: its name, its text, and the
/// text without it. Each must make the model's walk fail.
const REMOVED: &[(&str, &str, &str)] = &[
    (
        "the fault check at FRDONE",
        "\t\tif (st & V3D_SS_FAULT) {\n\t\t\tv3d_ss_stop(m, V3D_SS_WHY_FAULT, 0);\n\t\t\tm->isr_stops++;\n\t\t\treturn;\n\t\t}\n\t\to->ack(m->ctx, V3D_SS_FRDONE);",
        "\t\to->ack(m->ctx, V3D_SS_FRDONE);",
    ),
    (
        "the fault check at TFUC",
        "\t\tif (st & V3D_SS_FAULT) {\n\t\t\tv3d_ss_stop(m, V3D_SS_WHY_FAULT, 0);\n\t\t\tm->isr_stops++;\n\t\t\treturn;\n\t\t}\n\t\to->mask(m->ctx, V3D_SS_TFUC);",
        "\t\to->mask(m->ctx, V3D_SS_TFUC);",
    ),
    (
        "a done bit that is up at the hang bound belongs to the interrupt",
        ">= m->hang && !(st & done))",
        ">= m->hang && !(st & done & 0u))",
    ),
    (
        "the interrupt runs the TFU jobs (left to the thread, the machine stops at each)",
        "const int rc = m->ops->tfu_start(m->ctx, t.w);",
        "const int rc = isr ? -16 : m->ops->tfu_start(m->ctx, t.w);",
    ),
    (
        "the interrupt starts the parked job",
        "if (m->parked && m->park.tile_state_size <= V3D_SS_ISR_CLEAR_MAX) {",
        "if (0) {",
    ),
    (
        "a large tile state is left to the thread",
        "if (m->parked && m->park.tile_state_size <= V3D_SS_ISR_CLEAR_MAX) {",
        "if (m->parked) {",
    ),
    (
        "the look starts a parked job the interrupt left",
        "const bool claimed = !stopped && v3d_ss_claim(m);",
        "const bool claimed = false;",
    ),
    (
        "a TFU job is queued behind the newest job",
        "t->fence = m->parked ? m->park.fence : m->run.fence;",
        "t->fence = m->run.fence;",
    ),
    (
        "a failed job's TFU jobs are dropped",
        "const uint32_t dropped = drop ? v3d_ss_drop_tfu(m, m->run.fence) : 0;",
        "const uint32_t dropped = drop ? 0 : 0;",
    ),
    (
        "a submit takes the ended records under its lock",
        "\tconst uint32_t n = v3d_ss_pop(m, done);\n\tif (m->stage == V3D_SS_IDLE) {",
        "\tconst uint32_t n = 0;\n\tdone[0] = m->run;\n\tif (m->stage == V3D_SS_IDLE) {",
    ),
];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("v3d_self_start-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the scratch directory");
    dir
}

/// Builds `source` (and `with`) in `dir` with the include directories in
/// order, and runs it.
fn build_and_run(dir: &Path, source: &str, include: &[PathBuf], with: &[PathBuf]) -> Output {
    let src = dir.join("check.c");
    let exe = dir.join("check");
    std::fs::write(&src, source).expect("the source");
    let mut cc = Command::new("cc");
    /* the compiler's own temporary files next to the program */
    cc.env("TMPDIR", dir).args(["-std=c11", "-O2", "-Wall", "-Wextra", "-Werror"]);
    for i in include {
        cc.arg(format!("-I{}", i.display()));
    }
    let st = cc.arg(&src).args(with).arg("-o").arg(&exe).status().expect("cc runs");
    assert!(st.success(), "the check builds");
    Command::new(&exe).output().expect("the check runs")
}

fn osal_includes() -> Vec<PathBuf> {
    vec![root().join("src/osal"), root().join("include")]
}

#[test]
fn every_order_of_thread_steps_and_gpu_events_keeps_jobs_fences_and_frees() {
    let dir = scratch("model");
    let out = build_and_run(&dir, MODEL, &osal_includes(), &[]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{text}");
    assert!(text.contains("orders run to the end"), "the walk's line: {text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_registers_are_written_as_without_the_option() {
    let dir = scratch("registers");
    let include = [
        root().join("tools/v3d/hostshim"),
        root().join("driver/src/v3d"),
        root().join("tools/v3d"),
        root().join("src/osal"),
    ];
    let out = build_and_run(&dir, REGISTERS, &include, &[root().join("driver/src/v3d/v3d_hw.c")]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_walk_fails_when_a_protection_is_taken_out() {
    let header = std::fs::read_to_string(root().join("src/osal/v3d_self_start.h")).expect("the header");
    let runs: Vec<_> = REMOVED
        .iter()
        .enumerate()
        .map(|(i, &(name, text, without))| {
            assert_eq!(header.matches(text).count(), 1, "{name}: its text is in the header once");
            let changed = header.replace(text, without);
            std::thread::spawn(move || {
                let dir = scratch(&format!("removed-{i}"));
                std::fs::write(dir.join("v3d_self_start.h"), changed).expect("the changed header");
                /* the changed copy is found before the tree's */
                let mut include = vec![dir.clone()];
                include.extend(osal_includes());
                let out = build_and_run(&dir, MODEL, &include, &[]);
                let _ = std::fs::remove_dir_all(&dir);
                (name, out)
            })
        })
        .collect();
    for run in runs {
        let (name, out) = run.join().expect("the run");
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.code() == Some(1) && text.starts_with("FAIL line "),
            "without {name:?} the walk must fail a check, and it {}: {text}",
            if out.status.success() { "passed" } else { "ended some other way" }
        );
    }
}
