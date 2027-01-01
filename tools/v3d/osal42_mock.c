/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2027 Signal Slot, Inc. */
/*
 * osal42_mock: src/osal/zephyr_v3d.c, unmodified, with driver/src/v3d/v3d_hw.c
 * against a model of the V3D 4.2's registers, driven through gles_osal.h's ops
 * as the GL core drives them. tools/v3d/osal42_mock.sh builds it, once without
 * and once with CONFIG_YAKOGL_V3D_SELF_START, and says what each scenario is.
 *
 * The model GPU. A stage (a bin, a render, a TFU job) starts at the register
 * write that starts it on the hardware and ends at one of three moments: when
 * the test says so (gpu_step), when the CPU has spun STAGE_US in k_busy_wait,
 * or at a chosen point inside an OSAL call (struct fire). Its end raises the
 * status bit, and the interrupt line is the status bits that are not masked:
 * the handler the OSAL gave IRQ_CONNECT is called whenever the line is high
 * and the CPU takes interrupts.
 *
 * The points inside a call (point()): every register access, clock read,
 * wait, lock and unlock, and every basic block of zephyr_v3d.c and the headers
 * it includes (the script builds that file with -fsanitize-coverage=trace-pc).
 *
 * The model checks at every start that the GPU is idle and the last render
 * clean, that the jobs come in the order submitted, each once, that the tile
 * state is zero, and that nobody touches it while its job runs (all jobs share
 * it, as the backend's do). It proves the OSAL's order, not the silicon's
 * behaviour.
 *
 * Scenarios 1 to 6 run with job numbers from 1 and again with the last job
 * before them numbered just below, and at, UINT32_MAX (STARTS,
 * osal42_start.c): the OSAL's 32-bit numbers wrap among their jobs, the
 * fences it hands out (64 bits) count on.
 *
 * Each case runs in a child process: the OSAL's state is static.
 */
#include <errno.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

#include <zephyr/kernel.h>
#include <zephyr/irq.h>
#include <zephyr/sys/sys_io.h>
#include <zephyr/sys/device_mmio.h>
#include <zephyr/kernel/internal/mm.h>
#include "gles_osal.h"
#include "osal_internal.h"
#include "v3d_kick.h"
#include "v3d.h"
#include "v3d_job.h"
#include "v3d_regs.h"
#include "zephyr_v3d.h"
#include "v3d_frees.h"

#ifdef CONFIG_YAKOGL_V3D_SELF_START
#define SELF_START true
#define MODE "self-start on"
#else
#define SELF_START false
#define MODE "self-start off"
#endif

#define STAGE_US   6u          /* a stage's length, in time the CPU spins */
#define SPIN_LIMIT 10000000u   /* an OSAL call that spins this long (its hang bound is 4 s) never returns */
#define CASE_S     60u         /* a case that takes this long loops without waiting */
#define CASE_FAILS 8           /* a case stops at this many failed checks */
#define TS_BYTES   4096u
#define TS_BUSY    0xa5        /* what the running job has in the tile state */
#define OVERFLOW_BYTES (256u * 1024u)
#define MAX_JOBS   8
#define MAX_TFU    8

#define FAULTS V3D_HUB_CTL_INT_STS_INT_MMU_PTI_SET
#define FLDONE V3D_CTL_0_INT_STS_INT_FLDONE_SET
#define FRDONE V3D_CTL_0_INT_STS_INT_FRDONE_SET
#define OUTOMEM V3D_CTL_0_INT_STS_INT_OUTOMEM_SET
#define TFUC   V3D_HUB_CTL_INT_STS_INT_TFUC_SET

/* ---- results, shared with the children ----------------------------------- */
enum when { BEFORE = 1, INSIDE, AFTER };
static struct shared {
	unsigned checks, failed;
	bool finished;   /* the case ran to its end */
	enum when when;  /* where the chosen render end fell */
} *sh;

static char label[160];
static char said[8192]; /* what the OSAL printed, shown when a check fails */
static size_t said_n;
static unsigned case_fails;

#define CHECK(c, ...)                                                                              \
	do {                                                                                       \
		sh->checks++;                                                                      \
		if (!(c)) {                                                                        \
			sh->failed++;                                                              \
			printf("FAIL [%s] %s (line %d): ", MODE, label, __LINE__);                 \
			printf(__VA_ARGS__);                                                       \
			printf("\n");                                                              \
			if (++case_fails == CASE_FAILS)                                            \
				exit(1);                                                           \
		}                                                                                  \
	} while (0)

/* ---- the model ----------------------------------------------------------- */
enum stage { NONE, BIN, RENDER };
/* FAULT: an MMU fault and no end; FAULT_DONE: the fault, and the stage ends */
enum bad { GOOD, FAULT, FAULT_DONE, HANG };

struct job { /* job i has fence `first` + i */
	struct v3d_kick k;
	bool binned, rendered, cleaned, dead;
	enum bad bin_bad, render_bad;
	unsigned oom; /* overflow blocks its bin asks for */
};
struct tfu {
	int64_t after; /* the job it follows */
	bool started, done;
};

static struct {
	uint32_t hub[0x4000 / 4], core[0x4000 / 4], pm[0x1000 / 4], asb[0x1000 / 4];
	uint32_t core_mask, hub_mask; /* 1: masked */
	enum stage stage;
	bool wants_memory;            /* the binner waits for a block */
	unsigned fed;                 /* blocks given to this bin */
	int cur;                      /* the job whose stage runs, or ran last */
	int bins;                     /* jobs binned: the next must be bins + 1 */
	int tfu;                      /* the TFU job running, 0 none */
	bool dirty;                   /* a render ended and is not clean */
	bool tmu_out;                 /* the clean's first step done */
	uint32_t t0;                  /* `spun` when the stage started */
	unsigned resets;
} g;

static struct job jobs[MAX_JOBS + 1];
static struct tfu tfus[MAX_TFU + 1];
static int njobs, ntfus;
static int64_t first; /* the fence of the last job before job 1 */
void mock_start_at(int64_t last); /* osal42_start.c (the script writes it) */
static struct osal_gpu_mem lists, pool, tile_state;
static char trace[512];

static const struct osal_ops *const o = &osal_zephyr_ops;

/* the CPU */
static uint32_t clock_us, spun, call_spun;
static void (*isr)(const void *);
static const void *isr_arg;
static unsigned isr_irq;
static bool irq_on, in_isr, in_point, in_call;
static unsigned irq_off; /* irq_lock and spinlock depth */
static unsigned late, late_left; /* points from the line's rise to the handler */
static unsigned points;  /* since the call began */

/* the render end a case places: at point `at` of the call (0: before it) */
static struct {
	bool armed;
	unsigned at;
	int job;
} fire;

/* memory freed for a job that runs: still taken until that job is over */
static struct {
	int job;
	uint32_t used;
} guard;

static void note(const char *what, int id)
{
	const size_t n = strlen(trace);

	snprintf(trace + n, sizeof(trace) - n, "%s%s%.0d", n ? " " : "", what, id);
}

/* The GPU has done everything job f is for: its render and clean and the TFU
 * jobs behind it; or it failed and the GPU was reset. */
static bool over(int f)
{
	if (f < 1)
		return true;
	if (jobs[f].dead)
		return true;
	for (int i = 1; i <= ntfus; i++)
		if (tfus[i].after == f && !tfus[i].done)
			return false;
	return jobs[f].rendered && jobs[f].cleaned;
}

static bool tile_state_is(int v)
{
	const uint8_t *p = tile_state.cpu;

	for (uint32_t i = 0; i < TS_BYTES; i++)
		if (p[i] != v)
			return false;
	return true;
}

static uint32_t mem_used(void)
{
	uint32_t used;

	osal_v3d_mem_used(&used, NULL, NULL);
	return used;
}

static void start_stage(enum stage s, int job)
{
	g.stage = s;
	g.cur = job;
	g.t0 = spun;
}

/* The running bin or render reaches its end, or the binner runs out. */
static void end_stage(void)
{
	struct job *j = &jobs[g.cur];
	const enum bad bad = g.stage == BIN ? j->bin_bad : j->render_bad;

	if (g.stage == NONE || g.wants_memory || bad == HANG)
		return;
	if (bad != GOOD)
		g.hub[V3D_HUB_CTL_INT_STS / 4] |= FAULTS;
	if (bad == FAULT)
		return;
	if (g.stage == BIN && g.fed < j->oom) {
		g.wants_memory = true;
		g.core[V3D_CTL_0_INT_STS / 4] |= OUTOMEM;
		note("oom", g.cur);
		return;
	}
	CHECK(tile_state_is(TS_BUSY), "the tile state changed while job %d ran", g.cur);
	if (g.stage == BIN) {
		j->binned = true;
		g.core[V3D_CTL_0_INT_STS / 4] |= FLDONE;
	} else {
		j->rendered = true;
		g.dirty = true;
		g.tmu_out = false;
		g.core[V3D_CTL_0_INT_STS / 4] |= FRDONE;
		note("end", g.cur);
	}
	g.stage = NONE;
}

static void end_tfu(void)
{
	uint32_t *cs = &g.hub[V3D_TFU_CS / 4];

	*cs = ((V3D_TFU_CS_CVTCT_GET(*cs) + 1u) & 0xffu) << 16; /* counted, not busy */
	g.hub[V3D_HUB_CTL_INT_STS / 4] |= TFUC;
	tfus[g.tfu].done = true;
	g.tfu = 0;
}

static bool line_high(void)
{
	return (g.core[V3D_CTL_0_INT_STS / 4] & ~g.core_mask) || (g.hub[V3D_HUB_CTL_INT_STS / 4] & ~g.hub_mask);
}

/* The handler, while the line is high and the CPU takes interrupts. */
static void take_irq(void)
{
	if (!line_high()) {
		late_left = late;
		return;
	}
	if (!irq_on || irq_off || in_isr)
		return;
	if (late_left) {
		late_left--;
		return;
	}
	for (int n = 0; line_high(); n++) {
		if (n == 16) {
			CHECK(false, "the interrupt line stays high (core 0x%x hub 0x%x)",
			      g.core[V3D_CTL_0_INT_STS / 4] & ~g.core_mask, g.hub[V3D_HUB_CTL_INT_STS / 4] & ~g.hub_mask);
			exit(1);
		}
		in_isr = true;
		isr(isr_arg);
		in_isr = false;
		CHECK(irq_off == 0, "the handler returned with a lock held");
	}
	late_left = late;
}

static bool fire_now(void)
{
	if (!fire.armed || g.stage != RENDER || g.cur != fire.job)
		return false;
	fire.armed = false;
	end_stage();
	return true;
}

/* A point at which the GPU and the interrupt may come. */
static void point(void)
{
	if (in_point)
		return;
	in_point = true;
	points++;
	if (guard.job && over(guard.job))
		guard.job = 0;
	if (guard.job && mem_used() < guard.used) {
		CHECK(false, "memory freed while job %d runs went back before its end", guard.job);
		guard.job = 0;
	}
	if (in_call && points >= fire.at && fire_now())
		sh->when = INSIDE;
	in_point = false;
	take_irq();
}

/* gcc's and clang's -fsanitize-coverage=trace-pc, in zephyr_v3d.c only */
void __sanitizer_cov_trace_pc(void);
void __sanitizer_cov_trace_pc(void)
{
	point();
}

static uint32_t *decode(mm_reg_t a, char *blk, uint32_t *off)
{
	const struct {
		mm_reg_t base;
		uint32_t *mem;
		size_t size;
		char name;
	} b[] = {
		{ BCM2711_V3D_HUB_BASE, g.hub, sizeof(g.hub), 'H' },
		{ BCM2711_V3D_CORE0_BASE, g.core, sizeof(g.core), 'C' },
		{ BCM2711_PM_BASE, g.pm, sizeof(g.pm), 'P' },
		{ BCM2711_V3D_ASB_BASE, g.asb, sizeof(g.asb), 'A' },
	};
	for (size_t i = 0; i < sizeof(b) / sizeof(b[0]); i++) {
		if (a >= b[i].base && a < b[i].base + b[i].size) {
			*blk = b[i].name;
			*off = (uint32_t)(a - b[i].base);
			return &b[i].mem[*off / 4];
		}
	}
	CHECK(false, "an access outside the V3D's blocks: 0x%lx", (unsigned long)a);
	exit(1);
}

uint32_t mock_read32(mm_reg_t a)
{
	char blk;
	uint32_t off;
	const uint32_t *p = decode(a, &blk, &off);

	point();
	return *p;
}

static void bin_starts(uint32_t bcl_end)
{
	const uint32_t bcl = g.core[V3D_CLE_0_CT0QBA / 4];
	const int want = g.bins + 1;

	CHECK(g.stage == NONE && !g.tfu, "a bin started beside other work (after: %s)", trace);
	CHECK(!g.dirty, "a bin started before the last render's clean (after: %s)", trace);
	CHECK(want <= njobs && bcl == jobs[want].k.bcl_start && bcl_end == jobs[want].k.bcl_end,
	      "the bin started is not job %d's, the next submitted (after: %s)", want, trace);
	for (int i = 1; i <= ntfus; i++)
		CHECK(tfus[i].after >= want || tfus[i].done || jobs[tfus[i].after].dead,
		      "job %d started before TFU job %d, queued behind job %d", want, i, (int)tfus[i].after);
	CHECK(tile_state_is(0), "job %d's tile state is not zero at its bin", want);
	memset(tile_state.cpu, TS_BUSY, TS_BYTES);
	g.bins = want <= njobs ? want : njobs;
	g.fed = 0;
	g.wants_memory = false;
	start_stage(BIN, g.bins);
	note("bin", g.bins);
}

static void render_starts(uint32_t rcl_end)
{
	const struct job *j = &jobs[g.cur];

	CHECK(g.stage == NONE && !g.tfu, "a render started beside other work (after: %s)", trace);
	CHECK(j->binned && !j->rendered && g.core[V3D_CLE_0_CT1QBA / 4] == j->k.rcl_start && rcl_end == j->k.rcl_end,
	      "the render started is not that of job %d, just binned (after: %s)", g.cur, trace);
	start_stage(RENDER, g.cur);
	note("render", g.cur);
}

static void tfu_starts(void)
{
	const int id = (int)(g.hub[V3D_TFU_IIA / 4] >> 12); /* queue_tfu's address */

	CHECK(g.stage == NONE && !g.tfu, "a TFU job started beside other work (after: %s)", trace);
	CHECK(!g.dirty, "a TFU job started before the last render's clean (after: %s)", trace);
	CHECK(id >= 1 && id <= ntfus && !tfus[id].started && (id == 1 || tfus[id - 1].started),
	      "TFU job %d started out of turn or twice (after: %s)", id, trace);
	if (id < 1 || id > ntfus)
		exit(1);
	tfus[id].started = true;
	g.tfu = id;
	g.t0 = spun;
	g.hub[V3D_TFU_CS / 4] |= V3D_TFU_CS_BUSY_SET;
	note("tfu", id);
}

/* The reset line asserted: what ran is lost, and the registers with it. */
static void gpu_reset(void)
{
	if (g.cur && !jobs[g.cur].cleaned)
		jobs[g.cur].dead = true;
	g.stage = NONE;
	g.wants_memory = g.dirty = false;
	g.tfu = 0;
	g.core[V3D_CTL_0_INT_STS / 4] = g.hub[V3D_HUB_CTL_INT_STS / 4] = 0;
	g.resets++;
	note("reset", 0);
}

static void core_write(uint32_t off, uint32_t v)
{
	uint32_t *const sts = &g.core[V3D_CTL_0_INT_STS / 4];

	switch (off) {
	case V3D_CTL_0_INT_CLR:
		*sts &= ~v;
		return;
	case V3D_CTL_0_INT_MSK_SET:
		g.core_mask |= v;
		return;
	case V3D_CTL_0_INT_MSK_CLR:
		g.core_mask &= ~v;
		return;
	case V3D_CTL_0_L2TCACTL: /* each operation ends at once: the bits read 0 */
		if (v & V3D_CTL_0_L2TCACTL_TMUWCF_SET)
			g.tmu_out = true;
		if (v == (V3D_CTL_0_L2TCACTL_L2TFLS_SET | (2u << V3D_CTL_0_L2TCACTL_L2TFLM_LSB)) && g.tmu_out && g.dirty) {
			g.dirty = false;
			jobs[g.cur].cleaned = true;
			note("clean", g.cur);
		}
		return;
	default:
		break;
	}
	g.core[off / 4] = v;
	if (off == V3D_CLE_0_CT0QEA)
		bin_starts(v);
	if (off == V3D_CLE_0_CT1QEA)
		render_starts(v);
	if (off == V3D_PTB_0_BPOS && v && g.stage == BIN) {
		CHECK(g.wants_memory && v == OVERFLOW_BYTES && g.core[V3D_PTB_0_BPOA / 4],
		      "an overflow block (0x%x, %u bytes) the binner did not ask for", g.core[V3D_PTB_0_BPOA / 4], v);
		g.wants_memory = false;
		g.fed++;
		g.t0 = spun;
		note("fed", g.cur);
	}
}

static void hub_write(uint32_t off, uint32_t v)
{
	switch (off) {
	case V3D_HUB_CTL_INT_CLR:
		g.hub[V3D_HUB_CTL_INT_STS / 4] &= ~v;
		return;
	case V3D_HUB_CTL_INT_MSK_SET:
		g.hub_mask |= v;
		return;
	case V3D_HUB_CTL_INT_MSK_CLR:
		g.hub_mask &= ~v;
		return;
	case V3D_MMU0_CACHE_CTL: /* a flush and a TLB clear end at once */
		v &= ~V3D_MMU0_CACHE_CTL_FLUSHING_SET;
		break;
	case V3D_MMU0_CTL:
		v &= ~V3D_MMU0_CTL_TLB_CLEARING_SET;
		break;
	default:
		break;
	}
	g.hub[off / 4] = v;
	if (off == V3D_TFU_ICFG)
		tfu_starts();
}

void mock_write32(uint32_t v, mm_reg_t a)
{
	char blk;
	uint32_t off;
	uint32_t *p = decode(a, &blk, &off);

	point();
	if (blk == 'C') {
		core_write(off, v);
	} else if (blk == 'H') {
		hub_write(off, v);
	} else if (blk == 'A') { /* the bridge acknowledges at once */
		*p = v & ~(BCM2711_PM_WRITE_KEY | BCM2711_ASB_CTL_STOP_ACK_SET);
		if (v & BCM2711_ASB_CTL_STOP_REQUEST_SET)
			*p |= BCM2711_ASB_CTL_STOP_ACK_SET;
	} else {
		const bool ran = *p & BCM2711_PM_GRAPHICS_V3D_RESET_N_SET;

		*p = v & ~BCM2711_PM_WRITE_KEY;
		if (off == BCM2711_PM_GRAPHICS_CTL && ran && !(v & BCM2711_PM_GRAPHICS_V3D_RESET_N_SET))
			gpu_reset();
	}
	point();
}

/* ---- the Zephyr stand-ins ------------------------------------------------- */
void mock_busy_wait(uint32_t us)
{
	clock_us += us;
	spun += us;
	call_spun += us;
	if (call_spun > SPIN_LIMIT) {
		CHECK(false, "the call never returns: %u s spent waiting (GPU: %s)", call_spun / 1000000u, trace);
		exit(1);
	}
	if (spun - g.t0 >= STAGE_US) {
		if (g.tfu)
			end_tfu();
		else
			end_stage();
	}
	point();
}

uint32_t mock_cycles(void)
{
	point();
	return clock_us++;
}

unsigned int mock_irq_lock(void)
{
	point();
	irq_off++;
	return irq_off;
}

void mock_irq_unlock(unsigned int key)
{
	if (key != irq_off)
		CHECK(false, "the locks are released out of order");
	irq_off--;
	point();
}

k_spinlock_key_t mock_spin_lock(struct k_spinlock *l)
{
	const k_spinlock_key_t key = { mock_irq_lock() };

	if (l->held) {
		CHECK(false, "a spinlock taken twice: a deadlock");
		exit(1);
	}
	l->held = true;
	return key;
}

void mock_spin_unlock(struct k_spinlock *l, k_spinlock_key_t key)
{
	l->held = false;
	mock_irq_unlock(key.key);
}

void mock_irq_connect(unsigned int irq, void (*fn)(const void *), const void *arg)
{
	isr_irq = irq;
	isr = fn;
	isr_arg = arg;
}

void mock_irq_enable(unsigned int irq)
{
	CHECK(isr && irq == isr_irq && irq == 74 + 32, "IRQ %u enabled, %u connected (the V3D's is SPI 74)", irq, isr_irq);
	irq_on = true;
}

void mock_device_map(mm_reg_t *va, uint64_t phys)
{
	*va = (mm_reg_t)phys; /* the model decodes the ARM addresses */
}

/* the carve-out: a fixed physical address, and back */
#define CARVE_PHYS 0x10000000u
static uint8_t *carve_cpu;

uintptr_t mock_phys_addr(void *p)
{
	carve_cpu = p;
	return CARVE_PHYS;
}

void mock_map_phys(uint8_t **virt, uintptr_t phys)
{
	*virt = carve_cpu + (phys - CARVE_PHYS);
}

int mock_printk(const char *fmt, ...)
{
	char line[512];
	va_list ap;

	va_start(ap, fmt);
	vsnprintf(line, sizeof(line), fmt, ap);
	va_end(ap);
	const int n = snprintf(said + said_n, sizeof(said) - said_n, "%s", line);

	if (n > 0)
		said_n = MIN(said_n + (size_t)n, sizeof(said) - 1);
	point();
	return 0;
}

void *mock_current(void)
{
	static int t;

	return &t;
}

/* what the rest of the library and the image give the OSAL */
bool v3d_job_pack_skip;
void v3d_job_pack_totals(struct v3d_job_pack_counts *out, uint32_t *n)
{
	memset(out, 0, sizeof(*out));
	*n = 0;
}

static const struct osal_ops *registered;
void osal_set_ops(const struct osal_ops *ops)
{
	registered = ops;
}

int osal_zephyr_timing_query(uint32_t what, void *out, size_t out_sz)
{
	(void)what;
	(void)out;
	(void)out_sz;
	return -ENOTSUP;
}

void yakogl_log_repeats_report(char *buf, size_t cap)
{
	snprintf(buf, cap, "no repeats");
}

static int clock_set(void *ctx, bool on)
{
	(void)ctx;
	(void)on;
	return 0;
}

/* ---- what the scenarios are made of --------------------------------------- */

/* An OSAL call, the chosen render end before, inside or after it. */
static void call_begin(void)
{
	points = 0;
	call_spun = 0;
	if (fire.armed && fire.at == 0) {
		CHECK(fire_now(), "job %d's render does not run before the call", fire.job);
		sh->when = BEFORE;
		take_irq();
	}
	in_call = true;
}

static void call_end(void)
{
	in_call = false;
	CHECK(irq_off == 0, "the call returned with a lock held");
	if (fire.armed) {
		/* not inside the call: after it, unless the render ended of itself */
		sh->when = AFTER;
		(void)fire_now();
		fire.armed = false;
		take_irq();
	}
}

#define CALL(expr)                        \
	({                                \
		call_begin();             \
		const int64_t r_ = (expr); \
		call_end();               \
		r_;                       \
	})

/* The stage that runs ends, with no OSAL call: the handler alone follows. */
static void gpu_step(void)
{
	if (g.tfu)
		end_tfu();
	else
		end_stage();
	for (unsigned i = 0; i <= late + 1; i++)
		take_irq();
}

/* The GPU and its interrupt as far as they get with no OSAL call. */
static void gpu_alone(void)
{
	for (int i = 0; i < 64 && (g.stage != NONE || g.tfu || line_high()); i++)
		gpu_step();
	CHECK(g.stage == NONE && !g.tfu, "the GPU does not come to rest (%s)", trace);
}

static void open_osal(void)
{
	static const struct osal_zephyr_v3d_init init = { .clock_set = clock_set };

	g.hub[V3D_HUB_CTL_IDENT1 / 4] = V3D_HUB_CTL_IDENT1_WITH_TFU_SET | (1u << 8) | (2u << 4) | 4u;
	g.hub[V3D_HUB_CTL_IDENT2 / 4] = V3D_HUB_CTL_IDENT2_WITH_MMU_SET;
	g.core[V3D_CTL_0_IDENT1 / 4] = (8u << 28) | (4u << 8) | (2u << 4);
	g.asb[BCM2711_ASB_ID / 4] = BCM2711_ASB_ID_VALUE;
	osal_zephyr_register();
	CHECK(registered == o, "osal_zephyr_register registers osal_zephyr_ops");
	CHECK(o->init((void *)&init) == 0, "init");
	CHECK(o->gpu_alloc(0, 64 * 1024, 0, &lists) == 0 && o->gpu_alloc(0, 64 * 1024, 0, &pool) == 0 &&
		      o->gpu_alloc(0, TS_BYTES, 0, &tile_state) == 0,
	      "the jobs' memory");
	if (first)
		mock_start_at(first);
}

/* The next job, its lists its own, the tile memory every job's. */
static struct job *next_job(void)
{
	struct job *j = &jobs[njobs + 1];
	const uint32_t at = (uint32_t)lists.gpu + (uint32_t)njobs * 0x1000u;

	j->k = (struct v3d_kick){
		.magic = V3D_KICK_MAGIC,
		.bcl_start = at, .bcl_end = at + 0x40,
		.rcl_start = at + 0x800, .rcl_end = at + 0x880,
		.tile_alloc = (uint32_t)pool.gpu, .tile_alloc_size = 64 * 1024,
		.tile_state = (uint32_t)tile_state.gpu, .tile_state_size = TS_BYTES,
	};
	return j;
}

static int submit(void)
{
	struct job *j = next_job();

	if (njobs == 0)
		memset(tile_state.cpu, 0xff, TS_BYTES); /* the OSAL clears it */
	njobs++;
	const int64_t f = CALL(o->submit(&j->k, sizeof(j->k)));

	CHECK(f == first + njobs, "submit %d returned fence %lld", njobs, (long long)f);
	return njobs;
}

/* wait and completed never say a job is over that is not, nor miss one that
 * was over before they were called. */
static int wait_for(int f, int64_t timeout)
{
	const bool was = over(f) && !late;
	const int rc = (int)CALL(o->wait(first + f, timeout));

	CHECK(rc == 1 || over(f), "wait(%d) answered %d before the job's end (%s)", f, rc, trace);
	CHECK(rc != 1 || (timeout == 0 && !was), "wait(%d) answered 1 (%s)", f, trace);
	return rc;
}

static int completed(void)
{
	const bool was_over = !late;
	int was = 0;

	while (was < njobs && over(was + 1))
		was++;
	const int f = (int)(CALL(o->completed()) - first);

	CHECK(f >= 0 && f <= njobs, "completed() is %d of %d jobs", f, njobs);
	for (int i = 1; i <= f && i <= njobs; i++)
		CHECK(over(i), "completed() is %d before job %d's end (%s)", f, i, trace);
	CHECK(!was_over || f >= was, "completed() is %d, job %d was over (%s)", f, was, trace);
	return f;
}

/* A TFU job behind the newest job submitted; the fence it goes with. */
static int queue_tfu(void)
{
	const int id = ++ntfus;
	struct osal_v3d_tfu_queue q = { .tfu = { .iia = (uint32_t)id << 12, .ioa = 0x200000 }, .after = first + njobs };

	tfus[id].after = njobs;
	const int rc = (int)CALL(o->query(OSAL_QUERY_V3D_TFU_QUEUE, &q, sizeof(q)));

	CHECK(rc == 0 && q.tfu.rc == 0, "the TFU job queued: %d, its result %d", rc, q.tfu.rc);
	CHECK(q.fence == first + njobs || (q.fence == 0 && tfus[id].done && over(njobs)),
	      "TFU job %d is behind fence %lld, the newest is %lld (%s)", id, (long long)q.fence,
	      (long long)first + njobs, trace);
	return q.fence ? (int)(q.fence - first) : 0;
}

static void run_tfu(void)
{
	const int id = ++ntfus;
	const struct v3d_tfu_job j = { .iia = (uint32_t)id << 12, .ioa = 0x200000 };

	tfus[id].after = njobs;
	const int rc = (int)CALL(osal_v3d_tfu(&j, NULL));

	CHECK(rc == 0 && tfus[id].done && over(njobs), "a TFU job run at once: %d (%s)", rc, trace);
}

static void job_open(uint32_t open)
{
	CHECK(o->query(OSAL_QUERY_V3D_JOB_OPEN, &open, sizeof(open)) == 0, "the job-open query");
}

/* Memory freed that job f may read: point() watches it until f is over. */
static void free_for(struct osal_gpu_mem *m, int f)
{
	guard.used = mem_used();
	guard.job = f;
	CHECK(CALL(o->gpu_free(m)) == 0, "the free");
}

static void trace_is(const char *want)
{
	CHECK(strcmp(trace, want) == 0, "the GPU ran\n    %s\n  wanted\n    %s", trace, want);
}

/* Every job is waited for and was good: each ran once, its TFU jobs too. */
static void all_good(void)
{
	uint32_t failed_stages, refused;

	/* the newest first: an older fence still answers its own result */
	for (int f = njobs; f >= 1; f--)
		CHECK(wait_for(f, 1000000) == 0, "job %d's result (%s)", f, trace);
	CHECK(completed() == njobs, "every fence completed");
	for (int i = 1; i <= njobs; i++)
		CHECK(jobs[i].rendered && jobs[i].cleaned, "job %d did not run (%s)", i, trace);
	for (int i = 1; i <= ntfus; i++)
		CHECK(tfus[i].done, "TFU job %d did not run (%s)", i, trace);
	CHECK(g.stage == NONE && !g.tfu, "the GPU still runs (%s)", trace);
	osal_v3d_job_counts(NULL, &failed_stages, &refused);
	CHECK(failed_stages == 0 && refused == 0 && osal_v3d_recoveries() == 0 && g.resets == 0,
	      "%u stages failed, %u jobs refused, %u recoveries", failed_stages, refused, osal_v3d_recoveries());
}

/* ---- the scenarios ---------------------------------------------------------- */

/* 1. one job: submit, wait, the fence's result */
static void one_job(unsigned stepwise)
{
	const int f = submit();

	CHECK(g.stage == BIN, "submit returns with the bin running");
	CHECK(wait_for(f, 0) == 1 && completed() == 0, "nothing is over while the bin runs");
	if (stepwise) {
		gpu_step();
		CHECK(g.stage == RENDER, "the interrupt starts the render at the bin's end");
		CHECK(wait_for(f, 0) == 1 && completed() == 0, "nothing is over while the render runs");
		gpu_step();
		CHECK(completed() == f, "completed() sees the render's end");
	}
	CHECK(wait_for(f, 1000000) == 0, "the fence's result");
	CHECK(o->wait(first + f + 1, 0) == -EINVAL, "a fence nobody has");
	all_good();
	trace_is("bin1 render1 end1 clean1");

	struct osal_v3d_job_us us;

	osal_v3d_last_completed_job_us(&us);
	CHECK(us.jobs == fence32_of(first + 1), "the last completed job is %u", us.jobs);
}

/* 2. a job parked behind another starts after it, once, in order */
static void parked_job(unsigned how)
{
	(void)submit();
	(void)submit();
	trace_is("bin1");
	gpu_step();
	trace_is("bin1 render1");
	CHECK(wait_for(2, 0) == 1 && wait_for(1, 0) == 1, "neither is over");
	if (how == 0) {
		/* the end, then the OSAL looks */
		gpu_step();
		CHECK(completed() == 1, "the first is over, the second not");
		trace_is("bin1 render1 end1 clean1 bin2");
	} else if (how == 1) {
		/* a third submit finishes the first and parks behind the second */
		(void)submit();
		CHECK(jobs[1].cleaned && g.cur == 2 && !jobs[2].rendered, "the third waits for the second (%s)", trace);
	}
	/* how 2: the wait for the parked job does it all */
	all_good();
	trace_is(how == 1 ? "bin1 render1 end1 clean1 bin2 render2 end2 clean2 bin3 render3 end3 clean3"
			  : "bin1 render1 end1 clean1 bin2 render2 end2 clean2");
}

/* 2b. with self-start: the parked job starts and ends with no OSAL call */
static void parked_alone(unsigned with_tfu)
{
	(void)submit();
	if (with_tfu)
		CHECK(queue_tfu() == 1, "the TFU job waits for job 1");
	(void)submit();
	gpu_alone();
	trace_is(with_tfu ? "bin1 render1 end1 clean1 tfu1 bin2 render2 end2 clean2"
			  : "bin1 render1 end1 clean1 bin2 render2 end2 clean2");
	CHECK(completed() == 2, "both fences complete at the next look");
	all_good();
}

/* 3. TFU jobs queued between two renders run between them, in order */
static void tfu_between(unsigned render_runs)
{
	(void)submit();
	if (render_runs)
		gpu_step();
	CHECK(queue_tfu() == 1 && queue_tfu() == 1, "both wait for job 1");
	(void)submit();
	CHECK(queue_tfu() == 2, "the third waits for job 2");
	all_good();
	trace_is("bin1 render1 end1 clean1 tfu1 tfu2 bin2 render2 end2 clean2 tfu3");
}

/* 4. memory freed while a job runs goes back after that job, not before */
static void freed_memory(unsigned open)
{
	struct osal_gpu_mem a, b, c;
	const size_t size = 128 * 1024;
	uint32_t held;

	CHECK(o->gpu_alloc(0, size, 0, &a) == 0, "the block");
	const uint32_t used = mem_used();
	const uint64_t at = a.gpu;

	(void)submit();
	gpu_step(); /* the render may read it */
	if (open)
		job_open(1); /* and so may the job being recorded, 2 */
	free_for(&a, open ? 2 : 1);
	osal_v3d_frees_held(&held, NULL);
	CHECK(held == 1 && mem_used() == used, "held: %u frees, %u of %u bytes used", held, mem_used(), used);
	CHECK(o->gpu_alloc(0, size, 0, &b) == 0 && b.gpu != at, "an allocation does not get the held block");
	CHECK(wait_for(1, 1000000) == 0, "job 1");
	osal_v3d_frees_held(&held, NULL);
	CHECK(held == open, "%u frees held after job 1", held);
	if (open) {
		(void)submit();
		job_open(0);
		osal_v3d_frees_held(&held, NULL);
		CHECK(held == 1, "%u frees held while job 2 runs", held);
		CHECK(wait_for(2, 1000000) == 0, "job 2");
		osal_v3d_frees_held(&held, NULL);
		CHECK(held == 0, "%u frees held after job 2", held);
	}
	CHECK(mem_used() == used, "the block is back, its twin taken: %u of %u bytes used", mem_used(), used);
	CHECK(o->gpu_alloc(0, size, 0, &c) == 0 && c.gpu == at, "the next allocation gets the block");
	all_good();
}

/* 4b. the queue of held frees full (the script opts in to its wait): the next
 * free waits for the job they are held for, running or parked */
static void full_queue(unsigned parked)
{
	static struct osal_gpu_mem m[V3D_FREES_MAX + 1];
	const uint32_t used = mem_used();
	uint32_t held;
	bool got = true;

	for (unsigned i = 0; i <= V3D_FREES_MAX; i++)
		got = got && o->gpu_alloc(0, V3D_FREES_MAX, 0, &m[i]) == 0;
	CHECK(got, "the blocks");
	for (unsigned i = 0; i <= parked; i++)
		(void)submit();
	for (unsigned i = 0; i < V3D_FREES_MAX; i++)
		free_for(&m[i], njobs);
	osal_v3d_frees_held(&held, NULL);
	CHECK(held == V3D_FREES_MAX && !over(njobs), "%u frees held, job %d running or parked (%s)", held, njobs, trace);
	free_for(&m[V3D_FREES_MAX], njobs);
	CHECK(over(njobs), "the free into the full queue waited for job %d (%s)", njobs, trace);
	all_good();
	job_open(0);
	CHECK(mem_used() == used, "every block is back: %u of %u bytes used", mem_used(), used);
}

/* 5. the binner out of memory: fed from the pool; dry, the job fails */
static void binner_memory(unsigned more)
{
	struct osal_v3d_bin_pool bp;
	const unsigned blocks = more + 1;
	const unsigned have = CONFIG_YAKOGL_V3D_BIN_OVERFLOW_BLOCKS;

	jobs[1].oom = blocks;
	(void)submit();
	(void)submit();
	if (blocks <= have) {
		while (g.stage == BIN)
			gpu_step();
		CHECK(g.fed == blocks && g.stage == RENDER, "%u blocks fed, then the render", g.fed);
		CHECK(o->query(OSAL_QUERY_V3D_BIN_POOL, &bp, sizeof(bp)) == 0 && bp.overflow_used == blocks,
		      "the record says %u blocks used", bp.overflow_used);
		all_good();
		CHECK(osal_v3d_bin_oom_jobs() == 0, "no job ran the pool dry");
		trace_is(blocks == 1 ? "bin1 oom1 fed1 render1 end1 clean1 bin2 render2 end2 clean2"
				     : "bin1 oom1 fed1 oom1 fed1 render1 end1 clean1 bin2 render2 end2 clean2");
		return;
	}
	CHECK(wait_for(1, 1000000) == -ENOMEM, "the dry job's result");
	CHECK(osal_v3d_bin_oom_jobs() == 1 && osal_v3d_recoveries() == 1, "%u dry jobs, %u recoveries",
	      osal_v3d_bin_oom_jobs(), osal_v3d_recoveries());
	CHECK(wait_for(2, 1000000) == 0 && wait_for(1, 0) == -ENOMEM, "the next job runs, the first keeps its error");
	trace_is("bin1 oom1 fed1 oom1 fed1 oom1 reset bin2 render2 end2 clean2");
}

/* 6. a job that faults or hangs: the GPU is reset, the job's fence has the
 * error, the TFU job behind it does not run, and the next job does */
static void bad_job(unsigned which)
{
	const bool bin = which & 1;
	const enum bad bad = (enum bad)(FAULT + (which >> 1));
	const int want = bad == HANG ? -ETIMEDOUT : -EFAULT;
	uint32_t failed_stages;

	*(bin ? &jobs[1].bin_bad : &jobs[1].render_bad) = bad;
	(void)submit();
	CHECK(queue_tfu() == 1, "the TFU job waits for job 1");
	(void)submit();
	const int rc = wait_for(1, 1000000);

	CHECK(rc == want, "the bad job's result is %d, not %d", rc, want);
	osal_v3d_job_counts(NULL, &failed_stages, NULL);
	CHECK(osal_v3d_recoveries() == 1 && g.resets == 1 && failed_stages == 1 && !osal_v3d_hung() &&
		      osal_v3d_mmu_faults() == (bad != HANG),
	      "%u recoveries, %u resets, %u failed stages, %u faults, hung %d", osal_v3d_recoveries(), g.resets,
	      failed_stages, osal_v3d_mmu_faults(), osal_v3d_hung());
	CHECK(wait_for(2, 1000000) == 0, "the next job's result");
	CHECK(wait_for(1, 0) == want, "the bad job keeps its error");
	(void)submit();
	CHECK(wait_for(3, 1000000) == 0 && completed() == 3, "and the one after");
	/* a bin that faults and still ends: its render starts, and the job
	 * fails there */
	char want_trace[128];

	snprintf(want_trace, sizeof(want_trace), "bin1%s%s reset bin2 render2 end2 clean2 bin3 render3 end3 clean3",
		 bin && bad != FAULT_DONE ? "" : " render1", !bin && bad == FAULT_DONE ? " end1" : "");
	trace_is(want_trace);
}

/* 7. job 1's render ends at point `at` of one OSAL call */
enum op { SUBMIT, WAIT, WAIT_NEWEST, POLL, COMPLETED, ALLOC, ALLOC_FULL, FREE, TFU_QUEUE, TFU_RUN, OPS };
static const char *const op_name[OPS] = {
	"submit", "wait", "wait for the newest", "wait with timeout 0", "completed",
	"alloc", "alloc that needs a held free", "free", "TFU queued", "TFU run at once",
};

static void render_end_in(enum op op, bool parked, unsigned at, unsigned irq_late)
{
	struct osal_gpu_mem m, n;
	uint32_t longest;

	/* the block the call frees, or that an allocation finds held: for
	 * ALLOC_FULL the largest there is, so that nothing else fits */
	osal_v3d_mem_free_runs(&longest, NULL, NULL);
	const size_t size = op == ALLOC_FULL ? longest : 64 * 1024;

	CHECK(o->gpu_alloc(0, size, 0, &m) == 0, "the block");
	const uint32_t used = mem_used();

	(void)submit();
	if (parked) {
		CHECK(queue_tfu() == 1, "a TFU job behind job 1");
		(void)submit();
	}
	gpu_step(); /* job 1 renders */
	if (op == ALLOC || op == ALLOC_FULL)
		free_for(&m, njobs);
	CHECK(g.stage == RENDER && g.cur == 1, "job 1 renders before the call (%s)", trace);

	late = late_left = irq_late;
	fire.at = at;
	fire.job = 1;
	fire.armed = true;
	switch (op) {
	case SUBMIT:
		(void)submit();
		if (SELF_START) {
			/* wherever the end fell, no start is lost: the job
			 * submitted runs with no further OSAL call */
			gpu_alone();
			CHECK(over(njobs), "job %d did not run by itself (%s)", njobs, trace);
		}
		break;
	case WAIT:
		CHECK(wait_for(1, 1000000) == 0, "the wait");
		break;
	case WAIT_NEWEST:
		CHECK(wait_for(njobs, 1000000) == 0, "the wait");
		break;
	case POLL:
		(void)wait_for(1, 0);
		break;
	case COMPLETED:
		(void)completed();
		break;
	case ALLOC:
	case ALLOC_FULL:
		CHECK(CALL(o->gpu_alloc(0, size, 0, &n)) == 0, "the allocation");
		break;
	case FREE:
		free_for(&m, njobs);
		break;
	case TFU_QUEUE:
		(void)queue_tfu();
		break;
	default:
		run_tfu();
		break;
	}
	(void)submit(); /* and the OSAL goes on */
	all_good();
	const uint32_t left = op == ALLOC || op == ALLOC_FULL || op == FREE ? (uint32_t)size : 0;

	if (op == ALLOC || op == ALLOC_FULL)
		CHECK(mem_used() == used, "the freed block is back, the new one taken: %u of %u", mem_used(), used);
	else
		CHECK(mem_used() == used - left, "the memory at the end: %u, wanted %u", mem_used(), used - left);
}

/* ---- the runner -------------------------------------------------------------- */
struct arg {
	void (*fn)(unsigned);
	unsigned v;
	enum op op;
	bool parked;
	unsigned at, late;
};

/* One case in a child: its checks counted, a crash or an early exit a failure. */
static bool run(const struct arg *a)
{
	const unsigned failed = sh->failed;
	int st = 0;

	sh->finished = false;
	fflush(stdout);
	const pid_t pid = fork();

	if (pid < 0) {
		perror("osal42_mock: fork");
		exit(1);
	}
	if (pid == 0) {
		case_fails = 0;
		alarm(CASE_S);
		open_osal();
		if (a->fn)
			a->fn(a->v);
		else
			render_end_in(a->op, a->parked, a->at, a->late);
		sh->finished = true;
		if (sh->failed != failed)
			printf("  the OSAL's log of this case:\n%s", said);
		exit(0);
	}
	if (waitpid(pid, &st, 0) != pid || st != 0 || !sh->finished) {
		case_fails = 0; /* the runner itself goes on */
		CHECK(false, "the case did not run to its end (status 0x%x)", st);
	}
	return sh->failed == failed;
}

static unsigned bad_scenarios;

static const int64_t STARTS[] = { 0, UINT32_MAX - INT64_C(2), UINT32_MAX - INT64_C(1), UINT32_MAX };

static void scenario(const char *name, void (*fn)(unsigned), unsigned variants)
{
	const unsigned checks = sh->checks, failed = sh->failed;

	for (size_t i = 0; i < sizeof(STARTS) / sizeof(STARTS[0]); i++) {
		first = STARTS[i];
		for (unsigned v = 0; v < variants; v++) {
			snprintf(label, sizeof(label), "%s, variant %u, after fence %lld", name, v, (long long)first);
			run(&(struct arg){ .fn = fn, .v = v });
		}
	}
	first = 0;
	bad_scenarios += sh->failed != failed;
	printf("%s [%s] %s: %u checks\n", sh->failed == failed ? "ok  " : "FAIL", MODE, name, sh->checks - checks);
}

/* Every point of the call until the render's end falls behind it. */
static void sweep(enum op op, bool parked)
{
	const unsigned checks = sh->checks, failed = sh->failed;
	unsigned inside = 0, bad = 0;

	for (unsigned l = 0; l <= 3; l += 3) {
		bool before = false, after = false;

		for (unsigned at = 0; !after && bad < 3; at++) {
			snprintf(label, sizeof(label), "7. render end in %s, %s, point %u, interrupt %u points late",
				 op_name[op], parked ? "a job parked" : "one job", at, l);
			sh->when = 0;
			bad += !run(&(struct arg){ .op = op, .parked = parked, .at = at, .late = l });
			before |= sh->when == BEFORE;
			inside += sh->when == INSIDE;
			after = sh->when == AFTER;
			if (at > 100000) {
				CHECK(false, "the call has no end");
				break;
			}
		}
		if (bad < 3) /* stopped early otherwise: the failures say why */
			CHECK(before && inside && after, "the end fell before (%d), inside (%u) and after (%d) the call", before,
			      inside, after);
	}
	bad_scenarios += sh->failed != failed;
	printf("%s [%s] 7. render end in %s, %s: %u points inside, %u checks\n", sh->failed == failed ? "ok  " : "FAIL", MODE,
	       op_name[op], parked ? "a job parked" : "one job", inside, sh->checks - checks);
}

int main(void)
{
	sh = mmap(NULL, sizeof(*sh), PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
	if (sh == MAP_FAILED) {
		perror("osal42_mock: mmap");
		return 1;
	}
	g.core_mask = g.hub_mask = ~0u;

	scenario("1. one job", one_job, 2);
	scenario("2. a parked job", parked_job, 3);
	if (SELF_START)
		scenario("2b. a parked job starts with no OSAL call", parked_alone, 2);
	scenario("3. TFU jobs between two renders", tfu_between, 2);
	scenario("4. memory freed while a job runs", freed_memory, 2);
	scenario("4b. a free into a full queue", full_queue, 2);
	scenario("5. binner out of memory", binner_memory, CONFIG_YAKOGL_V3D_BIN_OVERFLOW_BLOCKS + 1);
	scenario("6. a faulted and a hung job", bad_job, 6);
	for (int op = 0; op < OPS; op++) {
		sweep((enum op)op, false);
		sweep((enum op)op, true);
	}
	printf("osal42_mock [%s]: %u checks, %u failed, in %u scenarios\n", MODE, sh->checks, sh->failed, bad_scenarios);
	return sh->failed ? 1 : 0;
}
