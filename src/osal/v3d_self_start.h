/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2027 Signal Slot, Inc. */
/*
 * v3d_self_start.h - the V3D 4.2 OSAL's jobs when the interrupt, not a look
 * of the CPU, ends a job and starts the one parked behind it
 * (CONFIG_YAKOGL_V3D_SELF_START, src/osal/zephyr_v3d.c; the design is
 * docs/notes/v3d-pending-start.md (g)). Plain C with no Zephyr in it, so the
 * host checks it (tests/v3d_self_start.rs).
 *
 * Without the option a parked job starts only where the OSAL looks at the
 * GPU (wait, completed, the next submit, an allocation). Here the interrupt
 * runs the whole successful end of a job: FRDONE, the cache clean, the TFU
 * jobs queued behind the job one by one (each ended by the hub's TFUC), then
 * the parked job's tile-state clear and its bin. Every failure and all the
 * bookkeeping (fences, results, frees, the job ring, prints, the GPU reset)
 * stay with the thread.
 *
 * Who owns the machine (struct v3d_ss), by stage:
 *
 *   IDLE     nothing runs. Only the thread starts something from here.
 *   BIN      the interrupt: FLDONE starts the render, OUTOMEM feeds the
 *            binner or, with the pool dry, stops.
 *   RENDER   the interrupt: FRDONE with no fault runs the clean, then the
 *            first TFU job queued for this fence or the end of the job.
 *   TFU      the interrupt: TFUC with no fault and the conversion counted
 *            runs the next TFU job of this fence or the end of the job.
 *   STOPPED  the thread. Every interrupt of the machine is masked. The
 *            interrupt stops on a fault, a dry pool, a clean past its bound
 *            or a TFU job that did not start or count; the thread stops a
 *            stage that faulted or is past the hang bound (v3d_ss_look).
 *   THREAD   the thread has taken the job in `run` to clear its tile state
 *            outside the lock and start its bin.
 *
 * The end of a job puts its record into `ended` (two at most: two jobs are
 * outstanding at most, and a submit takes the ended ones under the lock it
 * adds its job under), then starts the parked job if its tile state is at
 * most V3D_SS_ISR_CLEAR_MAX bytes; a larger one waits for the thread's look.
 * The thread completes fences only from the records it takes, in order, so a
 * fence completes after its job's TFU jobs and a free (v3d_frees.h) goes
 * back no earlier than without the option.
 *
 * One lock guards the machine. The functions marked "lock held" are called
 * under it (the interrupt handler takes it itself); the others take it
 * through ops->lock and never hold it over a print, a wait or a reset. The
 * thread's functions are for one thread at a time, as the OSAL's calls are.
 *
 * With V3D_SELF_START_HW defined before the include (and v3d.h, v3d_regs.h
 * and sys_read32/sys_write32 in scope), the second half gives the register
 * side of the hardware steps on driver/src/v3d/v3d_hw.c, which the OSAL and
 * the host test share.
 */
#ifndef V3D_SELF_START_H
#define V3D_SELF_START_H

#include <stdbool.h>
#include <stdint.h>

#define V3D_SS_TFU_MAX 4u   /* TFU jobs queued (zephyr_v3d.c TFU_QUEUE_MAX) */
#define V3D_SS_ENDED_MAX 2u /* ended jobs the thread has not taken */
/* the largest tile state the interrupt clears: a 1920x1080 window in 64x64
 * tiles; a job with more is started by the thread */
#define V3D_SS_ISR_CLEAR_MAX (128u * 1024u)

/* What the GPU reports (ops->status), as the machine names it. */
#define V3D_SS_FLDONE  0x01u /* the bin ended */
#define V3D_SS_OUTOMEM 0x02u /* the binner wants memory */
#define V3D_SS_FRDONE  0x04u /* the render ended */
#define V3D_SS_TFUC    0x08u /* a TFU job ended */
#define V3D_SS_FAULT   0x10u /* an MMU fault (never cleared by the machine) */

enum v3d_ss_stage {
	V3D_SS_IDLE = 0,
	V3D_SS_BIN,
	V3D_SS_RENDER,
	V3D_SS_TFU,
	V3D_SS_STOPPED,
	V3D_SS_THREAD,
};

enum v3d_ss_why {
	V3D_SS_WHY_NONE = 0,
	V3D_SS_WHY_FAULT, /* an MMU fault in the stage */
	V3D_SS_WHY_LATE,  /* the stage is past the hang bound and has not ended */
	V3D_SS_WHY_DRY,   /* the binner's overflow pool ran dry */
	V3D_SS_WHY_CLEAN, /* the clean passed the interrupt's bound */
	V3D_SS_WHY_TFU,   /* a TFU job did not start or did not count (rc) */
};

/* One job: what starts it, and its stamps (ops->now), each job's own
 * because the next job starts before the thread has read this one's. */
struct v3d_ss_job {
	uint32_t fence;
	uint32_t bcl_start, bcl_end, rcl_start, rcl_end;
	uint32_t tile_alloc, tile_alloc_size, tile_state, tile_state_size;
	void *tile_state_cpu;
	uint32_t c0;       /* the submit call */
	uint32_t c_bin;    /* the bin's start, after the tile-state clear */
	uint32_t c_fldone; /* the bin's end */
	uint32_t c_render; /* the render's start */
	uint32_t c_frdone; /* the render's end */
	uint32_t c_clean;  /* the clean's end */
	uint32_t c_end;    /* the GPU's last work for the job, its TFU jobs included */
	uint32_t idle;     /* the GPU's last work before this job to c_bin; 0 for the first job */
	uint32_t tfu_n, tfu_cyc; /* the TFU jobs run behind it and their time */
};

/* A TFU job queued behind job `fence`: its eight register words, in the
 * order of struct v3d_tfu_job (icfg, iia, iis, ica, iua, ioa, ios, coef0). */
struct v3d_ss_tfu {
	uint32_t fence;
	uint32_t w[8];
};

/* A stopped stage, for the thread. */
struct v3d_ss_stop {
	enum v3d_ss_stage stage; /* BIN, RENDER or TFU */
	enum v3d_ss_why why;
	int rc;                  /* V3D_SS_WHY_TFU: the start's or the count's error */
	uint32_t c_stop;         /* when the thread saw it */
	struct v3d_ss_job job;   /* the job it stopped in */
};

struct v3d_ss_ops {
	void (*lock)(void *ctx);
	void (*unlock)(void *ctx);

	/* ---- the hardware: lock held, from the interrupt or the thread ---- */
	uint32_t (*now)(void *ctx);
	uint32_t (*status)(void *ctx);            /* the V3D_SS_* bits up now */
	void (*ack)(void *ctx, uint32_t bits);    /* clear FLDONE, OUTOMEM, FRDONE */
	void (*mask)(void *ctx, uint32_t bits);   /* mask those interrupts (TFUC too) */
	void (*quiet)(void *ctx);                 /* mask every interrupt of the machine */
	bool (*overflow)(void *ctx);              /* the next overflow block; false: dry */
	void (*clear)(void *ctx, const struct v3d_ss_job *j); /* the tile state zeroed */
	/* the bin started: its stale bits cleared, FLDONE and OUTOMEM unmasked */
	void (*bin)(void *ctx, const struct v3d_ss_job *j);
	void (*binned)(void *ctx, const struct v3d_ss_job *j); /* the pool record */
	/* the render started: its stale bit cleared, FRDONE unmasked */
	void (*render)(void *ctx, const struct v3d_ss_job *j);
	int (*clean)(void *ctx);                  /* the cache clean within the interrupt's bound */
	/* a TFU job started, TFUC unmasked; not 0: nothing started */
	int (*tfu_start)(void *ctx, const uint32_t w[8]);
	int (*tfu_end)(void *ctx);                /* TFUC cleared; not 0: it did not count */

	/* ---- the thread's: no lock held ---- */
	/* job `j` is over with `rc`: its fence completes, its times are noted */
	void (*ended)(void *ctx, const struct v3d_ss_job *j, int rc);
	/* a bin or a render failed: the record, the GPU reset; the fence's error */
	int (*job_failed)(void *ctx, const struct v3d_ss_stop *s);
	int (*clean_full)(void *ctx);             /* the clean with the thread's bound */
	/* a TFU job failed: the record and, after a fault or a hang, the reset */
	void (*tfu_failed)(void *ctx, const struct v3d_ss_stop *s);
	void (*tfu_dropped)(void *ctx, uint32_t fence, uint32_t n); /* n TFU jobs queued behind `fence` dropped */
	bool (*hung)(void *ctx);                  /* a GPU reset failed: nothing more starts */
	void (*refused)(void *ctx, const struct v3d_ss_job *j); /* a parked job not started: hung */
	void (*relax)(void *ctx);                 /* between two looks of a wait */
};

struct v3d_ss {
	const struct v3d_ss_ops *ops;
	void *ctx;
	uint32_t hang;           /* the hang bound of a stage, in ops->now units */

	enum v3d_ss_stage stage;
	uint32_t c_stage;        /* when the stage began: the hang bound counts from it */
	struct v3d_ss_job run;   /* BIN, RENDER, TFU, STOPPED, THREAD: the job */
	bool parked;
	struct v3d_ss_job park;  /* the job behind it */
	struct v3d_ss_tfu tfu[V3D_SS_TFU_MAX];
	uint32_t tfu_n;
	uint32_t c_tfu;          /* TFU: when the job started */
	struct v3d_ss_job ended[V3D_SS_ENDED_MAX];
	uint32_t ended_n;
	/* STOPPED: the stage it stopped in and why */
	enum v3d_ss_stage stop_stage;
	enum v3d_ss_why why;
	int why_rc;
	bool ran;                /* a job has ended: gpu_end is set */
	uint32_t gpu_end;        /* when the GPU last stopped working */

	uint32_t tfu_ran;        /* queued TFU jobs that ran and counted */
	/* the interrupt's work: jobs it ended, parked jobs it started, and how
	 * often it stopped for the thread */
	uint32_t isr_ended, isr_started, isr_stops;
};

/* ---- lock held ---------------------------------------------------------- */

static inline void v3d_ss_stop(struct v3d_ss *m, enum v3d_ss_why why, int rc)
{
	m->ops->quiet(m->ctx);
	m->stop_stage = m->stage;
	m->why = why;
	m->why_rc = rc;
	m->stage = V3D_SS_STOPPED;
}

/* The bin of the job in `run`, its tile state cleared. */
static inline void v3d_ss_bin(struct v3d_ss *m)
{
	struct v3d_ss_job *j = &m->run;

	j->c_bin = m->ops->now(m->ctx);
	const int32_t gap = (int32_t)(j->c_bin - m->gpu_end);
	j->idle = (m->ran && gap >= 0) ? (uint32_t)gap : 0;
	m->stage = V3D_SS_BIN;
	m->c_stage = j->c_bin;
	m->ops->bin(m->ctx, j);
}

/* Drops the queued TFU jobs that follow `fence`; how many. */
static inline uint32_t v3d_ss_drop_tfu(struct v3d_ss *m, uint32_t fence)
{
	uint32_t kept = 0;

	for (uint32_t i = 0; i < m->tfu_n; i++)
		if (m->tfu[i].fence != fence)
			m->tfu[kept++] = m->tfu[i];
	const uint32_t dropped = m->tfu_n - kept;
	m->tfu_n = kept;
	return dropped;
}

/* The job in `run` is clean, or one of its TFU jobs ended: the next TFU job
 * queued for its fence, in the order queued, or the end of the job, its
 * record to `ended`, and the parked job's clear and bin. */
static inline void v3d_ss_next(struct v3d_ss *m, bool isr)
{
	struct v3d_ss_job *j = &m->run;
	uint32_t i = 0;

	while (i < m->tfu_n && m->tfu[i].fence != j->fence)
		i++;
	if (i < m->tfu_n) {
		const struct v3d_ss_tfu t = m->tfu[i];

		for (; i + 1 < m->tfu_n; i++)
			m->tfu[i] = m->tfu[i + 1];
		m->tfu_n--;
		m->c_tfu = m->ops->now(m->ctx);
		m->stage = V3D_SS_TFU;
		m->c_stage = m->c_tfu;
		const int rc = m->ops->tfu_start(m->ctx, t.w);
		if (rc) {
			v3d_ss_stop(m, V3D_SS_WHY_TFU, rc);
			m->isr_stops += isr;
		}
		return;
	}
	j->c_end = m->ops->now(m->ctx);
	m->gpu_end = j->c_end;
	m->ran = true;
	m->ended[m->ended_n++] = *j;
	m->isr_ended += isr;
	m->stage = V3D_SS_IDLE;
	if (m->parked && m->park.tile_state_size <= V3D_SS_ISR_CLEAR_MAX) {
		m->run = m->park;
		m->parked = false;
		m->ops->clear(m->ctx, &m->run);
		v3d_ss_bin(m);
		m->isr_started += isr;
	}
}

/* The interrupt. It acts only on the bits of the stage it finds: another
 * stage's bit is that stage's, cleared by its start before it is unmasked. */
static inline void v3d_ss_irq(struct v3d_ss *m)
{
	const struct v3d_ss_ops *o = m->ops;
	struct v3d_ss_job *j = &m->run;
	const uint32_t st = o->status(m->ctx);

	switch (m->stage) {
	case V3D_SS_BIN: {
		const uint32_t ev = st & (V3D_SS_FLDONE | V3D_SS_OUTOMEM);

		if (!ev)
			return;
		o->ack(m->ctx, ev);
		if ((ev & V3D_SS_OUTOMEM) && !o->overflow(m->ctx)) {
			v3d_ss_stop(m, V3D_SS_WHY_DRY, 0);
			m->isr_stops++;
			return;
		}
		if (ev & V3D_SS_FLDONE) {
			o->mask(m->ctx, V3D_SS_FLDONE | V3D_SS_OUTOMEM);
			j->c_fldone = o->now(m->ctx);
			o->binned(m->ctx, j);
			j->c_render = o->now(m->ctx);
			m->stage = V3D_SS_RENDER;
			m->c_stage = j->c_render;
			o->render(m->ctx, j);
		}
		return;
	}
	case V3D_SS_RENDER:
		if (!(st & V3D_SS_FRDONE))
			return;
		/* a render that faulted is not a finished one: nothing more
		 * starts, and the thread fails the job and resets the GPU */
		if (st & V3D_SS_FAULT) {
			v3d_ss_stop(m, V3D_SS_WHY_FAULT, 0);
			m->isr_stops++;
			return;
		}
		o->ack(m->ctx, V3D_SS_FRDONE);
		o->mask(m->ctx, V3D_SS_FRDONE);
		j->c_frdone = o->now(m->ctx);
		if (o->clean(m->ctx)) {
			v3d_ss_stop(m, V3D_SS_WHY_CLEAN, 0);
			m->isr_stops++;
			return;
		}
		j->c_clean = o->now(m->ctx);
		v3d_ss_next(m, true);
		return;
	case V3D_SS_TFU: {
		if (!(st & V3D_SS_TFUC))
			return;
		if (st & V3D_SS_FAULT) {
			v3d_ss_stop(m, V3D_SS_WHY_FAULT, 0);
			m->isr_stops++;
			return;
		}
		o->mask(m->ctx, V3D_SS_TFUC);
		const int rc = o->tfu_end(m->ctx);
		if (rc) {
			v3d_ss_stop(m, V3D_SS_WHY_TFU, rc);
			m->isr_stops++;
			return;
		}
		j->tfu_n++;
		j->tfu_cyc += o->now(m->ctx) - m->c_tfu;
		m->tfu_ran++;
		v3d_ss_next(m, true);
		return;
	}
	default:
		return; /* IDLE, STOPPED, THREAD: the thread's */
	}
}

/* The ended records, oldest first, out of the machine; how many. */
static inline uint32_t v3d_ss_pop(struct v3d_ss *m, struct v3d_ss_job out[V3D_SS_ENDED_MAX])
{
	const uint32_t n = m->ended_n;

	for (uint32_t i = 0; i < n; i++)
		out[i] = m->ended[i];
	m->ended_n = 0;
	return n;
}

/* Is the running stage stuck? A fault, or the hang bound passed with the
 * stage's done bit down, stops it here. A done bit that is up belongs to the
 * interrupt, which is pending and runs when the lock drops: the stage ended
 * in time, as a wait that sees the bit at its last poll says today. True
 * with `out` filled when the machine is stopped, by this look or by the
 * interrupt. */
static inline bool v3d_ss_stuck(struct v3d_ss *m, struct v3d_ss_stop *out)
{
	const uint32_t now = m->ops->now(m->ctx);

	if (m->stage == V3D_SS_BIN || m->stage == V3D_SS_RENDER || m->stage == V3D_SS_TFU) {
		const uint32_t st = m->ops->status(m->ctx);
		const uint32_t done = m->stage == V3D_SS_BIN	? (V3D_SS_FLDONE | V3D_SS_OUTOMEM) :
				      m->stage == V3D_SS_RENDER ? V3D_SS_FRDONE :
								  V3D_SS_TFUC;

		if (st & V3D_SS_FAULT)
			v3d_ss_stop(m, V3D_SS_WHY_FAULT, 0);
		else if ((uint32_t)(now - m->c_stage) >= m->hang && !(st & done))
			v3d_ss_stop(m, V3D_SS_WHY_LATE, 0);
	}
	if (m->stage != V3D_SS_STOPPED)
		return false;
	out->stage = m->stop_stage;
	out->why = m->why;
	out->rc = m->why_rc;
	out->c_stop = now;
	out->job = m->run;
	return true;
}

/* A parked job on an idle machine is the thread's to start: taken. */
static inline bool v3d_ss_claim(struct v3d_ss *m)
{
	if (m->stage != V3D_SS_IDLE || !m->parked)
		return false;
	m->run = m->park;
	m->parked = false;
	m->stage = V3D_SS_THREAD;
	return true;
}

/* ---- the thread: no lock held ------------------------------------------- */

/* The job the thread took (v3d_ss_claim): started, or refused when the GPU
 * is taken as hung, as a submit then is. */
static inline void v3d_ss_start_claimed(struct v3d_ss *m, bool claimed)
{
	const struct v3d_ss_ops *o = m->ops;

	if (!claimed)
		return;
	if (o->hung(m->ctx)) {
		o->lock(m->ctx);
		const struct v3d_ss_job j = m->run;
		const uint32_t dropped = v3d_ss_drop_tfu(m, j.fence);
		m->stage = V3D_SS_IDLE;
		o->unlock(m->ctx);
		if (dropped)
			o->tfu_dropped(m->ctx, j.fence, dropped);
		o->refused(m->ctx, &j);
		return;
	}
	/* the stage is THREAD: the interrupt leaves `run` alone */
	o->clear(m->ctx, &m->run);
	o->lock(m->ctx);
	v3d_ss_bin(m);
	o->unlock(m->ctx);
}

/* The stopped job is over with `rc` (its render's result; the GPU is idle,
 * reset if it had to be): its queued TFU jobs are dropped when `drop`, its
 * fence completes, and the parked job starts. */
static inline void v3d_ss_over(struct v3d_ss *m, int rc, bool drop)
{
	const struct v3d_ss_ops *o = m->ops;

	o->lock(m->ctx);
	const uint32_t dropped = drop ? v3d_ss_drop_tfu(m, m->run.fence) : 0;
	m->run.c_end = o->now(m->ctx);
	m->gpu_end = m->run.c_end;
	m->ran = true;
	const struct v3d_ss_job j = m->run;
	m->stage = V3D_SS_IDLE;
	const bool claimed = v3d_ss_claim(m);
	o->unlock(m->ctx);
	if (dropped)
		o->tfu_dropped(m->ctx, j.fence, dropped);
	o->ended(m->ctx, &j, rc);
	v3d_ss_start_claimed(m, claimed);
}

/* What the thread does with a stopped machine. The stage stays STOPPED, and
 * so the machine the thread's alone, until the lock is taken again. */
static inline void v3d_ss_settle(struct v3d_ss *m, const struct v3d_ss_stop *s)
{
	const struct v3d_ss_ops *o = m->ops;

	if (s->stage == V3D_SS_TFU) {
		/* the job's render stands; the TFU jobs behind the failed one
		 * are dropped (the GPU was reset under them) */
		o->tfu_failed(m->ctx, s);
		o->lock(m->ctx);
		m->run.tfu_n++;
		m->run.tfu_cyc += o->now(m->ctx) - m->c_tfu;
		o->unlock(m->ctx);
		v3d_ss_over(m, 0, true);
		return;
	}
	if (s->why == V3D_SS_WHY_CLEAN) {
		/* the clean again from its start, with the thread's bound; then
		 * the job goes on where the interrupt would have taken it */
		const int rc = o->clean_full(m->ctx);

		if (rc == 0) {
			o->lock(m->ctx);
			m->run.c_clean = o->now(m->ctx);
			m->stage = V3D_SS_RENDER;
			v3d_ss_next(m, false);
			const bool claimed = v3d_ss_claim(m);
			o->unlock(m->ctx);
			v3d_ss_start_claimed(m, claimed);
			return;
		}
		o->lock(m->ctx);
		m->run.c_clean = o->now(m->ctx);
		o->unlock(m->ctx);
		v3d_ss_over(m, rc, true);
		return;
	}
	const int rc = o->job_failed(m->ctx, s);

	o->lock(m->ctx);
	if (s->stage == V3D_SS_BIN) {
		m->run.c_fldone = s->c_stop;
		m->run.c_render = s->c_stop;
	}
	m->run.c_frdone = s->c_stop;
	m->run.c_clean = s->c_stop;
	o->unlock(m->ctx);
	v3d_ss_over(m, rc, true);
}

/* The thread's look, never blocking: the ended jobs' fences complete, in
 * order; a stage that faulted or is past its bound is stopped and settled;
 * a parked job the interrupt left (a large tile state) is started. */
static inline void v3d_ss_look(struct v3d_ss *m)
{
	const struct v3d_ss_ops *o = m->ops;
	struct v3d_ss_job done[V3D_SS_ENDED_MAX];
	struct v3d_ss_stop stop;

	o->lock(m->ctx);
	const uint32_t n = v3d_ss_pop(m, done);
	const bool stopped = v3d_ss_stuck(m, &stop);
	const bool claimed = !stopped && v3d_ss_claim(m);
	o->unlock(m->ctx);
	for (uint32_t i = 0; i < n; i++)
		o->ended(m->ctx, &done[i], 0);
	if (stopped)
		v3d_ss_settle(m, &stop);
	else
		v3d_ss_start_claimed(m, claimed);
}

/* Until no job is parked: the running one has ended, or failed, and the
 * parked one has started or been refused. Before a submit. */
static inline void v3d_ss_unpark(struct v3d_ss *m)
{
	const struct v3d_ss_ops *o = m->ops;

	for (;;) {
		v3d_ss_look(m);
		o->lock(m->ctx);
		const bool parked = m->parked;
		o->unlock(m->ctx);
		if (!parked)
			return;
		o->relax(m->ctx);
	}
}

/* Until nothing runs, nothing is parked and every ended job is taken. */
static inline void v3d_ss_wait_idle(struct v3d_ss *m)
{
	const struct v3d_ss_ops *o = m->ops;

	for (;;) {
		v3d_ss_look(m);
		o->lock(m->ctx);
		const bool busy = m->stage != V3D_SS_IDLE || m->parked || m->ended_n;
		o->unlock(m->ctx);
		if (!busy)
			return;
		o->relax(m->ctx);
	}
}

/* Job `j` (fence, lists, tile state, c0) after v3d_ss_unpark, with the GPU
 * not taken as hung: started on an idle machine, else parked. The ended
 * records are taken under the same lock, so `ended` cannot overflow, and no
 * start is lost: either the interrupt sees the parked job, or this sees the
 * machine idle. */
static inline void v3d_ss_submit(struct v3d_ss *m, const struct v3d_ss_job *j)
{
	const struct v3d_ss_ops *o = m->ops;
	struct v3d_ss_job done[V3D_SS_ENDED_MAX];
	bool claimed = false;

	o->lock(m->ctx);
	const uint32_t n = v3d_ss_pop(m, done);
	if (m->stage == V3D_SS_IDLE) {
		m->run = *j;
		m->stage = V3D_SS_THREAD;
		claimed = true;
	} else {
		m->park = *j;
		m->parked = true;
	}
	o->unlock(m->ctx);
	for (uint32_t i = 0; i < n; i++)
		o->ended(m->ctx, &done[i], 0);
	v3d_ss_start_claimed(m, claimed);
}

/* A TFU job behind the newest job: the parked one, else the running one
 * (0, `fence` set); 1 when the machine is idle with nothing parked, and the
 * caller runs it now; -1 when the queue is full. A job that samples the
 * chain is submitted after this call, so the TFU job cannot come too late
 * for it. */
static inline int v3d_ss_tfu_queue(struct v3d_ss *m, const uint32_t w[8], uint32_t *fence)
{
	const struct v3d_ss_ops *o = m->ops;
	int rc = 0;

	o->lock(m->ctx);
	if (m->stage == V3D_SS_IDLE && !m->parked) {
		rc = 1;
	} else if (m->tfu_n == V3D_SS_TFU_MAX) {
		rc = -1;
	} else {
		struct v3d_ss_tfu *t = &m->tfu[m->tfu_n++];

		t->fence = m->parked ? m->park.fence : m->run.fence;
		for (uint32_t i = 0; i < 8; i++)
			t->w[i] = w[i];
		*fence = t->fence;
	}
	o->unlock(m->ctx);
	return rc;
}

/* The GPU did work outside the machine (a TFU job the thread ran on the
 * idle GPU) that ended at `c`: the next job's idle counts from there. */
static inline void v3d_ss_gpu_end(struct v3d_ss *m, uint32_t c)
{
	m->ops->lock(m->ctx);
	m->gpu_end = c;
	m->ops->unlock(m->ctx);
}

/* ---- the register side --------------------------------------------------- */
#ifdef V3D_SELF_START_HW

/* The interrupt's own bound on each of the clean's two steps, in us
 * (v3d_caches_clean: 100 ms a step). */
#define V3D_SS_HW_CLEAN_STEP_US 25u

#define V3D_SS_HW_MMU_FAULTS \
	(V3D_HUB_CTL_INT_STS_INT_MMU_WRV_SET | V3D_HUB_CTL_INT_STS_INT_MMU_PTI_SET | V3D_HUB_CTL_INT_STS_INT_MMU_CAP_SET)

struct v3d_ss_hw {
	const struct v3d_regs *regs;
	struct v3d_bin_overflow *ov; /* ov->used is per job */
	uint32_t overflow_fed;       /* blocks given to the binner */
	struct v3d_tfu_job tfu;      /* the TFU job started last */
	struct v3d_tfu_status tfu_st;
};

static inline uint32_t v3d_ss_hw_core_bits(uint32_t bits)
{
	return ((bits & V3D_SS_FLDONE) ? V3D_CTL_0_INT_STS_INT_FLDONE_SET : 0) |
	       ((bits & V3D_SS_OUTOMEM) ? V3D_CTL_0_INT_STS_INT_OUTOMEM_SET : 0) |
	       ((bits & V3D_SS_FRDONE) ? V3D_CTL_0_INT_STS_INT_FRDONE_SET : 0);
}

static inline uint32_t v3d_ss_hw_status(const struct v3d_ss_hw *h)
{
	const uint32_t core = sys_read32(h->regs->core + V3D_CTL_0_INT_STS);
	const uint32_t hub = sys_read32(h->regs->hub + V3D_HUB_CTL_INT_STS);

	return ((core & V3D_CTL_0_INT_STS_INT_FLDONE_SET) ? V3D_SS_FLDONE : 0) |
	       ((core & V3D_CTL_0_INT_STS_INT_OUTOMEM_SET) ? V3D_SS_OUTOMEM : 0) |
	       ((core & V3D_CTL_0_INT_STS_INT_FRDONE_SET) ? V3D_SS_FRDONE : 0) |
	       ((hub & V3D_HUB_CTL_INT_STS_INT_TFUC_SET) ? V3D_SS_TFUC : 0) |
	       ((hub & V3D_SS_HW_MMU_FAULTS) ? V3D_SS_FAULT : 0);
}

static inline void v3d_ss_hw_ack(const struct v3d_ss_hw *h, uint32_t bits)
{
	sys_write32(v3d_ss_hw_core_bits(bits), h->regs->core + V3D_CTL_0_INT_CLR);
}

static inline void v3d_ss_hw_mask(const struct v3d_ss_hw *h, uint32_t bits)
{
	if (v3d_ss_hw_core_bits(bits))
		sys_write32(v3d_ss_hw_core_bits(bits), h->regs->core + V3D_CTL_0_INT_MSK_SET);
	if (bits & V3D_SS_TFUC)
		sys_write32(V3D_HUB_CTL_INT_STS_INT_TFUC_SET, h->regs->hub + V3D_HUB_CTL_INT_MSK_SET);
}

static inline void v3d_ss_hw_quiet(const struct v3d_ss_hw *h)
{
	v3d_ss_hw_mask(h, V3D_SS_FLDONE | V3D_SS_OUTOMEM | V3D_SS_FRDONE | V3D_SS_TFUC);
}

/* The next overflow block, address then size, as Mesa's v3d_isr_core. */
static inline bool v3d_ss_hw_overflow(struct v3d_ss_hw *h)
{
	if (h->ov->used >= h->ov->nblocks)
		return false;
	sys_write32(h->ov->blocks[h->ov->used], h->regs->core + V3D_PTB_0_BPOA);
	sys_write32(h->ov->block_size, h->regs->core + V3D_PTB_0_BPOS);
	h->ov->used++;
	h->overflow_fed++;
	return true;
}

static inline void v3d_ss_hw_bin(struct v3d_ss_hw *h, const struct v3d_ss_job *j)
{
	const uint32_t bin = V3D_CTL_0_INT_STS_INT_FLDONE_SET | V3D_CTL_0_INT_STS_INT_OUTOMEM_SET;

	h->ov->used = 0;
	/* a stale done or out-of-memory bit is cleared before the two are
	 * unmasked, so it cannot be taken for this job's */
	sys_write32(bin, h->regs->core + V3D_CTL_0_INT_CLR);
	sys_write32(bin, h->regs->core + V3D_CTL_0_INT_MSK_CLR);
	v3d_submit_bin(h->regs, j->bcl_start, j->bcl_end, j->tile_alloc, j->tile_alloc_size, j->tile_state);
}

static inline void v3d_ss_hw_render(const struct v3d_ss_hw *h, const struct v3d_ss_job *j)
{
	/* v3d_submit_render clears a stale FRDONE before the render starts;
	 * only then is the bit unmasked */
	v3d_submit_render(h->regs, j->rcl_start, j->rcl_end);
	sys_write32(V3D_CTL_0_INT_STS_INT_FRDONE_SET, h->regs->core + V3D_CTL_0_INT_MSK_CLR);
}

static inline int v3d_ss_hw_clean(const struct v3d_ss_hw *h)
{
	return v3d_caches_clean_within(h->regs, V3D_SS_HW_CLEAN_STEP_US);
}

static inline int v3d_ss_hw_tfu_start(struct v3d_ss_hw *h, const uint32_t w[8])
{
	h->tfu = (struct v3d_tfu_job){
		.icfg = w[0], .iia = w[1], .iis = w[2], .ica = w[3],
		.iua = w[4], .ioa = w[5], .ios = w[6], .coef0 = w[7],
	};
	/* v3d_tfu_start clears a stale TFUC before the job starts */
	const int rc = v3d_tfu_start(h->regs, &h->tfu, &h->tfu_st);

	if (rc == 0)
		sys_write32(V3D_HUB_CTL_INT_STS_INT_TFUC_SET, h->regs->hub + V3D_HUB_CTL_INT_MSK_CLR);
	return rc;
}

/* The hub's TFUC is cleared here (v3d_tfu_end): the line is level-triggered. */
static inline int v3d_ss_hw_tfu_end(struct v3d_ss_hw *h)
{
	h->tfu_st.hub_int_sts = sys_read32(h->regs->hub + V3D_HUB_CTL_INT_STS);
	return v3d_tfu_end(h->regs, 0, &h->tfu_st);
}

#endif /* V3D_SELF_START_HW */

#endif
