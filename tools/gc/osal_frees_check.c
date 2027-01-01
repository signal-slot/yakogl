/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * osal_frees_check.c - host check of src/osal/gc_frees.h, the GC7000 Zephyr
 * OSAL's rule for giving freed GPU memory back (zephyr_gc.c uses it; no host
 * build reaches that file).
 *
 *   cc -std=c11 -O1 -Wall -Wextra -Werror -Isrc/osal tools/gc/osal_frees_check.c \
 *      -o build/gc-check/osal_frees_check && build/gc-check/osal_frees_check
 *
 * The shapes:
 * 1. dEQP texture.size on the i.MX8MP: the previous case's textures are
 *    deleted with no frame open and every submitted kick completed. They go
 *    back at once. Before gc_frees.h they waited for a kick nothing would
 *    submit until the next draw, and 32 MiB stayed held.
 * 2. A free while a frame is recorded: held until that frame (the next kick
 *    submitted) has completed, and not before.
 * 3. A free with no frame open while the last kick is still running: held
 *    until that kick, not the one after.
 * 4. Before the backend has said anything, a frame is assumed open (the old
 *    rule), so an OSAL whose backend never reports is no worse than before.
 * 5. A full queue whose oldest kick is still being recorded: no wait can
 *    complete it, so the free is refused (-EBUSY) and counted, and nothing is
 *    given back early.
 * 6. A full queue whose oldest kick was submitted: the wait for it
 *    (pending_frees.h) gives the queue back, counted as drained, and the new
 *    block is held.
 * 7. A submit that fails uses up a fence (gc_render_submit), and a recovery
 *    counts it as completed (gc_render_recover). A free in the next open frame
 *    is held until that frame's own kick has completed, then given back.
 * 8. The failed fence never signals by itself, so nothing waits for it: with
 *    no frame open a free goes by the last kick that was submitted, and a full
 *    queue refuses rather than wait. The recovery gives the held blocks back.
 * 9. The fences wrap (issue #29208): after UINT32_MAX comes 1. Shapes 2, 3, 6
 *    and 7 hold for every position of the counter around that.
 */
#include <stdio.h>
#include <string.h>

#include "gc_frees.h"

/* the OSAL's wait, as pending_frees.h calls it: kick `fence` completes */
static int nwaits;

static int wait_ok(uint32_t fence, uint32_t *completed)
{
	nwaits++;
	*completed = fence;
	return 0;
}

/* the driver's fence numbers, as gc_render.c moves them */
struct model {
	uint32_t issued;    /* gc_render_issued() */
	uint32_t completed; /* gc_render_completed() */
	uint32_t submitted; /* the OSAL's s_last_submitted */
};

/* gc_render_submit(): a failed submit keeps the number it took */
static void model_submit(struct model *m, bool ok)
{
	const uint32_t fence = fence32_next(m->issued);

	/* gc_render_issued() is fence_next - 1: 0, not UINT32_MAX, when the
	 * next fence is 1 */
	m->issued = fence32_next(fence) - 1;
	if (ok)
		m->submitted = fence;
}

/* the newest fence handed out (gc_fence_last, gc_internal.h) */
static uint32_t model_last(const struct model *m)
{
	return m->issued == 0 && m->completed != 0 ? UINT32_MAX : m->issued;
}

/* gc_render_recover(): every number handed out counts as completed */
static void model_recover(struct model *m)
{
	m->completed = model_last(m);
}

static int checks, failures;

static void check(bool ok, const char *what)
{
	checks++;
	if (!ok) {
		failures++;
		printf("osal_frees_check: FAIL %s\n", what);
	}
}

/* the pool: which blocks came back, and how many bytes */
static uint32_t nreleased;
static size_t released_bytes;
static uint32_t last_gpu;

static void release(const struct gc_frees_block *b)
{
	nreleased++;
	released_bytes += b->size;
	last_gpu = b->gpu;
}

static void reset(struct gc_frees *f)
{
	gc_frees_init(f);
	nreleased = 0;
	nwaits = 0;
	released_bytes = 0;
	last_gpu = 0;
}

static struct gc_frees_block blk(uint32_t gpu, size_t size)
{
	static char cpu;

	return (struct gc_frees_block){ .cpu = &cpu, .gpu = gpu, .phys = gpu, .size = size };
}

int main(void)
{
	static struct gc_frees f;

	/* 1. texture.size: nothing recorded, every kick done */
	reset(&f);
	f.frame_open = false;
	for (uint32_t i = 0; i < 4; i++) {
		struct gc_frees_block b = blk(0x1000 * (i + 1), 8u << 20);

		check(gc_frees_free(&f, &b, 5, 5, 5, wait_ok, release) == 0, "1: free accepted");
	}
	check(nreleased == 4 && released_bytes == 32u << 20, "1: all 32 MiB back at once");
	check(f.q.n == 0 && f.held_bytes == 0, "1: nothing held");
	check(f.freed_at_once == 4 && f.drained == 0, "1: counted as freed at once");

	/* 2. a frame open: held for the next kick */
	reset(&f);
	f.frame_open = true;
	{
		struct gc_frees_block b = blk(0x2000, 4096);

		check(gc_frees_free(&f, &b, 5, 5, 5, wait_ok, release) == 0, "2: free accepted");
	}
	check(nreleased == 0 && f.q.n == 1, "2: held while the frame is recorded");
	gc_frees_drain(&f, 5, release);
	check(nreleased == 0, "2: not back at the kick before the frame");
	f.frame_open = false; /* the backend submitted it: kick 6 */
	gc_frees_drain(&f, 5, release);
	check(nreleased == 0, "2: not back while kick 6 runs");
	gc_frees_drain(&f, 6, release);
	check(nreleased == 1 && last_gpu == 0x2000 && f.q.n == 0, "2: back once kick 6 completed");
	check(f.drained == 1 && f.freed_at_once == 0, "2: counted as drained");
	check(f.held_peak_bytes == 4096 && f.held_bytes == 0, "2: high-water kept, held now 0");

	/* 3. no frame open, the last kick still running */
	reset(&f);
	f.frame_open = false;
	{
		struct gc_frees_block b = blk(0x3000, 4096);

		check(gc_frees_free(&f, &b, 7, 7, 6, wait_ok, release) == 0, "3: free accepted");
	}
	check(nreleased == 0 && f.q.e[0].fence == 7, "3: held for the running kick 7, not 8");
	gc_frees_drain(&f, 7, release);
	check(nreleased == 1 && f.q.n == 0, "3: back once kick 7 completed");

	/* 4. nothing reported yet: the old rule */
	reset(&f);
	check(f.frame_open, "4: a frame is assumed open until the backend says");
	{
		struct gc_frees_block b = blk(0x4000, 4096);

		check(gc_frees_free(&f, &b, 5, 5, 5, wait_ok, release) == 0, "4: free accepted");
	}
	check(nreleased == 0 && f.q.e[0].fence == 6, "4: held for the next kick, as before");

	/* 5. a full list leaks, never frees early */
	reset(&f);
	for (uint32_t i = 0; i < GC_FREES_MAX; i++) {
		struct gc_frees_block b = blk(0x10000 + i, 4096);

		gc_frees_free(&f, &b, 5, 5, 5, wait_ok, release);
	}
	check(f.q.n == GC_FREES_MAX && nreleased == 0, "5: the list is full, nothing back");
	{
		struct gc_frees_block b = blk(0x20000, 8192);

		check(gc_frees_free(&f, &b, 5, 5, 5, wait_ok, release) == -EBUSY && nwaits == 0,
		      "5: the next free is refused: its oldest kick is not submitted");
	}
	check(f.q.refused == 1 && f.q.refused_unsubmitted == 1 && f.q.refused_kib == 8 && nreleased == 0,
	      "5: refused and counted, not given back");
	check(f.held_peak_bytes == (size_t)GC_FREES_MAX * 4096, "5: high-water is the full list");
	gc_frees_drain(&f, 6, release);
	check(nreleased == GC_FREES_MAX && f.held_bytes == 0, "5: all back once kick 6 completed");

	/* 6. a full queue, its oldest kick submitted: wait, drain, hold */
	reset(&f);
	for (uint32_t i = 0; i < GC_FREES_MAX; i++) {
		struct gc_frees_block b = blk(0x10000 + i, 4096);

		gc_frees_free(&f, &b, 5, 5, 5, wait_ok, release); /* held for kick 6 */
	}
	{
		struct gc_frees_block b = blk(0x30000, 4096);

		/* kick 6 submitted and running, the next frame open: fence 7 */
		check(gc_frees_free(&f, &b, 6, 6, 5, wait_ok, release) == 0 && nwaits == 1,
		      "6: the free waits for kick 6 and is held");
	}
	check(nreleased == GC_FREES_MAX && f.drained == GC_FREES_MAX, "6: kick 6's blocks back, counted as drained");
	check(f.q.n == 1 && f.q.e[0].fence == 7 && f.held_bytes == 4096 && f.q.waits == 1 && f.q.refused == 0,
	      "6: the new block held for kick 7, one wait counted");

	/* 7. a failed submit, a recovery, then a free in an open frame */
	reset(&f);
	{
		struct model m = { .issued = 5, .completed = 5, .submitted = 5 };
		struct gc_frees_block b = blk(0x5000, 4096);

		model_submit(&m, false); /* takes fence 6 */
		model_recover(&m);
		f.frame_open = true;
		check(gc_frees_free(&f, &b, m.submitted, m.issued, m.completed, wait_ok, release) == 0,
		      "7: free accepted");
		check(nreleased == 0 && f.q.n == 1, "7: held while the frame is recorded");
		f.frame_open = false;
		model_submit(&m, true); /* the frame's kick, fence 7 */
		gc_frees_drain(&f, m.completed, release);
		check(nreleased == 0, "7: not back while the frame's kick runs");
		m.completed = m.issued;
		gc_frees_drain(&f, m.completed, release);
		check(nreleased == 1 && last_gpu == 0x5000 && f.q.n == 0 && f.held_bytes == 0,
		      "7: back once the frame's kick completed");
	}

	/* 8. a failed submit and no recovery yet: nothing waits for its fence */
	reset(&f);
	{
		struct model m = { .issued = 5, .completed = 5, .submitted = 5 };
		struct gc_frees_block b = blk(0x6000, 4096);

		for (uint32_t i = 0; i < GC_FREES_MAX; i++) {
			struct gc_frees_block e = blk(0x10000 + i, 4096);

			gc_frees_free(&f, &e, m.submitted, m.issued, m.completed, wait_ok, release);
		}
		f.frame_open = false;
		model_submit(&m, false); /* the frame is lost; fence 6 */
		check(gc_frees_free(&f, &b, m.submitted, m.issued, m.completed, wait_ok, release) == 0 &&
			      nreleased == 1 && last_gpu == 0x6000,
		      "8: no frame open: back at once, not held for the failed fence");
		f.frame_open = true;
		check(gc_frees_free(&f, &b, m.submitted, m.issued, m.completed, wait_ok, release) == -EBUSY &&
			      nwaits == 0,
		      "8: a full queue does not wait for the failed fence");
		model_recover(&m);
		gc_frees_drain(&f, m.completed, release);
		check(nreleased == 1 + GC_FREES_MAX && f.q.n == 0, "8: the recovery gives the lost frame's blocks back");
	}

	/* 9. across the wrap: `start` is the last kick, done, when it begins */
	for (uint32_t i = 0, start = UINT32_MAX - 3; i < 7; i++, start = fence32_next(start)) {
		struct model m = { .issued = fence32_next(start) - 1, .completed = start, .submitted = start };
		struct gc_frees_block b = blk(0x7000, 4096);
		uint32_t k1, k2;

		/* a frame open: held for its kick */
		reset(&f);
		gc_frees_free(&f, &b, m.submitted, m.issued, m.completed, wait_ok, release);
		check(nreleased == 0, "9: held while the frame is recorded");
		model_submit(&m, true);
		k1 = m.submitted;
		gc_frees_drain(&f, m.completed, release);
		check(nreleased == 0, "9: not back while the frame's kick runs");

		/* no frame open, that kick running: held for it too */
		f.frame_open = false;
		gc_frees_free(&f, &b, m.submitted, m.issued, m.completed, wait_ok, release);
		check(nreleased == 0 && f.q.n == 2, "9: no frame open: held for the running kick");
		model_submit(&m, true); /* a second kick behind it */
		k2 = m.submitted;
		gc_frees_free(&f, &b, m.submitted, m.issued, k1, wait_ok, release);
		check(nreleased == 2 && f.q.n == 1, "9: the first kick's blocks back, the second's held");
		gc_frees_drain(&f, k2, release);
		check(nreleased == 3 && f.q.n == 0, "9: all back once the second kick completed");

		/* no frame open, a kick from before the newest completed one */
		m.completed = k2;
		gc_frees_free(&f, &b, k1, m.issued, m.completed, wait_ok, release);
		check(nreleased == 4 && f.freed_at_once == 1, "9: a completed kick's block goes back at once");

		/* a submit that fails, a recovery, a free in the next frame */
		model_submit(&m, false);
		model_recover(&m);
		f.frame_open = true;
		gc_frees_free(&f, &b, m.submitted, m.issued, m.completed, wait_ok, release);
		check(nreleased == 4 && f.q.n == 1, "9: after a recovery, held while the frame is recorded");
		model_submit(&m, true);
		gc_frees_drain(&f, m.submitted, release);
		check(nreleased == 5 && f.q.n == 0, "9: after a recovery, back once the frame's kick completed");

		/* a full queue waits for the kick that was submitted */
		m.completed = m.submitted;
		for (uint32_t j = 0; j < GC_FREES_MAX; j++)
			gc_frees_free(&f, &b, m.submitted, m.issued, m.completed, wait_ok, release);
		model_submit(&m, true);
		check(gc_frees_free(&f, &b, m.submitted, m.issued, m.completed, wait_ok, release) == 0 &&
			      nwaits == 1 && nreleased == 5 + GC_FREES_MAX && f.q.n == 1,
		      "9: a full queue waits for its kick, then holds the new block");
	}

	/* the gate's row wants the line below, which only a run that got here
	 * prints; the count is what ran, not a number kept by hand */
	printf("osal_frees_check: %d checks run (planned %d), %d failed\n", checks, checks, failures);
	return failures != 0;
}
