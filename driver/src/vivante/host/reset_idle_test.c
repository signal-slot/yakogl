/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2027 Signal Slot, Inc. */
/*
 * reset_idle_test.c: gc_render_reset_when_idle() (gc_render.c, included here
 * unchanged against shim/), the GPU reset a measurement asks for between two
 * kicks. Every register access of gc_render.c, every call into the register
 * sequences (gpu::vivante, stood in for here) and every retired or submitted
 * kick goes into one trace, so that the order is what is compared:
 *
 *   - with no kick in flight it does what gc_render_recover() does to the GPU,
 *     entry by entry;
 *   - with a kick that retires 3 ms in, it waits for that first, and the next
 *     kick comes after the whole init;
 *   - with a kick that does not retire it gives up at its bound with the GPU
 *     not touched and the kick not lost;
 *   - a reset or an init that fails is its result;
 *   - and in none of these does gc_render_resets() move.
 *
 * That the register sequences themselves write the same words after a recovery
 * and after an idle reset is tests_st.rs's
 * (driver/rust/src/gpu/vivante/tests_st.rs, a_requested_reset_writes_...).
 */
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

#include <zephyr/kernel.h>

#define REGS 0x38000000u

static char trace[2048];

static void note(const char *fmt, ...)
{
	const size_t n = strlen(trace);
	va_list ap;

	va_start(ap, fmt);
	(void)vsnprintf(trace + n, sizeof(trace) - n, fmt, ap);
	va_end(ap);
}

static uint32_t reg_read(uintptr_t addr)
{
	note("r%03lx ", (unsigned long)(addr - REGS));
	return 0;
}
static void reg_write(uint32_t val, uintptr_t addr)
{
	note("w%03lx=%x ", (unsigned long)(addr - REGS), val);
}
#define sys_read32 reg_read
#define sys_write32 reg_write
#ifndef BUILD_ASSERT
#define BUILD_ASSERT(cond, ...) _Static_assert(cond, "" __VA_ARGS__)
#endif

#include "../gc_render.c"

/* --- the shim's clock and log, and the GPU's interrupt --- */
int64_t model_us;
unsigned int model_log_errors;
bool model_log_quiet = true;

static int64_t retire_at; /* when the kick in flight retires; 0: it does not */

int64_t model_advance(int64_t until_us, struct k_sem *sem)
{
	struct gc_dev *g = gc_dev_get();

	ARG_UNUSED(sem);
	if (retire_at != 0 && retire_at <= until_us) {
		retire_at = 0;
		g->fence_done = gc_fence_last(g);
		g->event_free = GC_EVENT_ALL;
		note("retired ");
	}
	return until_us;
}

/* --- the register sequences: a name in the trace, and a result --- */
static int reset_rc, ring_rc;

int gc_bringup_reset(mm_reg_t regs, const struct gc_identity *idp)
{
	ARG_UNUSED(idp);
	note("reset%s%s ", regs == REGS ? "" : "(other registers)",
	     gc_dev_get()->fe_running || gc_dev_get()->mmu_on ? "(still marked running)" : "");
	return reset_rc;
}
int gc_hw_init(struct gc_dev *g)
{
	ARG_UNUSED(g);
	note("hw_init ");
	return 0;
}
int gc_mmu_init(struct gc_dev *g)
{
	ARG_UNUSED(g);
	note("mmu_init ");
	return 0;
}
int gc_mmu_enable(struct gc_dev *g)
{
	g->mmu_on = true;
	note("mmu_enable ");
	return 0;
}
int gc_ring_init(struct gc_dev *g)
{
	g->fe_running = true;
	note("ring_init ");
	return ring_rc;
}
int gc_event_alloc(struct gc_dev *g, uint32_t fence, uint32_t timeout_ms)
{
	ARG_UNUSED(fence);
	ARG_UNUSED(timeout_ms);
	g->event_free &= ~1u;
	return 0;
}
int gc_ring_submit(struct gc_dev *g, const struct gc_submit *s, uint32_t event, uint32_t fence)
{
	ARG_UNUSED(g);
	ARG_UNUSED(s);
	ARG_UNUSED(event);
	note("submit%u ", fence);
	return 0;
}
/* the stall dump's, which no case here reaches */
void gc_ring_dump(struct gc_dev *g)
{
	ARG_UNUSED(g);
	note("ring_dump ");
}
void gc_mmu_dump(struct gc_dev *g)
{
	ARG_UNUSED(g);
}
void gc_irq_dump(struct gc_dev *g)
{
	ARG_UNUSED(g);
}
void gc_idle_state_decode(uint32_t idle)
{
	ARG_UNUSED(idle);
}

/* --- the cases --- */
static int failed;

static void expect(const char *what, long long got, long long want)
{
	if (got == want) {
		printf("ok    %s\n", what);
	} else {
		printf("FAIL  %s: %lld, not %lld\n", what, got, want);
		failed = 1;
	}
}

static void expect_trace(const char *what, const char *want)
{
	if (strcmp(trace, want) == 0) {
		printf("ok    %s: %s\n", what, want);
	} else {
		printf("FAIL  %s:\n  got  %s\n  want %s\n", what, trace, want);
		failed = 1;
	}
}

/* A running service with `done` kicks behind it and an empty trace. */
static struct gc_dev *fresh(uint32_t done)
{
	struct gc_dev *g = gc_dev_get();

	memset(g, 0, sizeof(*g));
	g->regs = REGS;
	g->fence_next = done + 1;
	g->fence_done = done;
	g->event_free = GC_EVENT_ALL;
	g->fe_running = true;
	g->mmu_on = true;
	s_ready = true;
	retire_at = 0;
	reset_rc = 0;
	ring_rc = 0;
	trace[0] = '\0';
	return g;
}

static uint32_t submit(void)
{
	const struct gc_submit s = { 0 };
	uint32_t fence = 0;

	expect("a submit", gc_render_submit(&s, &fence), 0);
	return fence;
}

#define REINIT "reset hw_init mmu_enable ring_init "

int main(void)
{
	char recovery[sizeof(trace)];
	struct gc_dev *g;
	uint32_t fence;
	int64_t t0;

	/* what a recovery does to the GPU, and the same for the request */
	g = fresh(7);
	(void)submit();
	trace[0] = '\0';
	expect("a recovery", gc_render_recover("test"), 0);
	expect("counts as one", gc_render_resets(), 1);
	strcpy(recovery, trace);
	expect_trace("a recovery's reset and init", REINIT);
	g = fresh(7);
	expect("a requested reset, no kick in flight", gc_render_reset_when_idle(20), 0);
	expect_trace("the requested reset does the same", recovery);
	expect("it is no recovery", gc_render_resets(), 0);
	expect("the fences go on", gc_render_completed(), 7);
	expect("the kick before it is not lost", gc_render_wait(7, 20), 0);

	/* idle, reset, init, next kick */
	g = fresh(7);
	fence = submit();
	retire_at = model_us + 3000;
	t0 = model_us;
	expect("a requested reset, a kick retires 3 ms in", gc_render_reset_when_idle(20), 0);
	expect("waited (us)", model_us - t0, 3000);
	expect("every event is free", g->event_free, GC_EVENT_ALL);
	expect("the next kick's fence", submit(), fence + 1);
	expect_trace("the order", "submit8 retired " REINIT "submit9 ");
	expect("the kick waited for is not lost", gc_render_wait(fence, 20), 0);
	retire_at = model_us + 300;
	expect("the next kick retires", gc_render_wait(fence + 1, 20), 0);
	expect("no recovery", gc_render_resets(), 0);

	/* a kick in flight that does not retire in time */
	g = fresh(7);
	fence = submit();
	t0 = model_us;
	expect("refused with a kick in flight", gc_render_reset_when_idle(20), -ETIMEDOUT);
	expect("after its bound (us)", model_us - t0, 20000);
	expect_trace("the GPU is not touched", "submit8 ");
	expect("no recovery, no fence timeout", gc_render_resets() + g->fence_timeouts, 0);
	expect("the kick still runs", gc_render_completed(), 7);
	expect("with its event", g->event_free, GC_EVENT_ALL & ~1u);
	retire_at = model_us + 300;
	expect("and is not lost", gc_render_wait(fence, 20), 0);

	/* failures of the reset and of the init */
	(void)fresh(7);
	reset_rc = -EBUSY;
	expect("a reset that does not take", gc_render_reset_when_idle(20), -EBUSY);
	expect_trace("nothing after it", "reset ");
	expect("no recovery", gc_render_resets(), 0);
	(void)fresh(7);
	ring_rc = -ETIMEDOUT;
	expect("an init that fails", gc_render_reset_when_idle(20), -ETIMEDOUT);
	expect("no recovery", gc_render_resets(), 0);
	(void)fresh(7);
	s_ready = false;
	expect("no render service", gc_render_reset_when_idle(20), -ENODEV);
	expect_trace("the GPU is not touched", "");
	return failed;
}
