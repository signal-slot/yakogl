/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * dk_pool.c - GM2_DK_POOL=1: the GPU memory of the STM32MP257F-DK's glmark2
 * image on the host, so that every buffer has the address it has on the board
 * (README.md, "The STM32MP257F-DK's addresses").
 *
 * No placement rule is written here. dk-build.sh compiles, unchanged, what
 * the image allocates with: driver/src/vivante/gc_render.c (the carve-out's
 * layout, its pool gc_render_pool.h), src/osal/zephyr_gc.c (the alignment,
 * the deferred frees gc_frees.h) and, in dk_board.c, the board layer's
 * board_stm32mp2.c (the window's buffers, taken before EGL's). This file is
 * the GPU under them and the table over them:
 *   - the carve-out is host memory at the address and size of the image's
 *     overlay (GM2_DK_CARVEOUT_PHYS and _BYTES, from dk-build.sh);
 *   - a submitted kick has completed when the submit returns;
 *   - the library calls zephyr_gc.c's table, with linux.c's log, lock,
 *     clocks and start-up (YAKOGL_ERROR_LOG) in it.
 *
 * On stderr, in the words of the board's console where it has the line:
 *   glmark2-kick: NAME: f=F n=N id=ID to=... slot=S cmd=... arena=... ring=0
 *       vs=... fs=... no retire record
 *     per kick, by gm_kick_series.h's own formatter. NAME is "(set-up)" for
 *     the kicks outside a scene's frames, which the board does not log.
 *   glmark2-mem: entry I WHEN: osal(gc) mem: ...
 *     at a scene's start and end (osal_mem_line)
 *   gm2: dk-alloc gpu=0xADDR bytes=B align=A call=ENTRY for=OBJECT
 *     per allocation the library makes; shim.c names ENTRY and OBJECT
 */
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>

#include <zephyr/kernel.h>

#include "gc_internal.h"
#include "gles_osal.h"
#include "osal_internal.h"

/* one kick at a time through the board's formatter */
#define GM_KICK_SERIES_KICKS 1u
#include "gm_kick_series.h"

#include "shim.h"

/* ---- the shim's clock, log and mapping (host/shim/zephyr/kernel.h) -------- */

int64_t model_us;
unsigned int model_log_errors;
bool model_log_quiet;

int64_t model_advance(int64_t until_us, struct k_sem *sem)
{
	(void)sem;
	return until_us == INT64_MAX ? model_us : until_us;
}

/* The carve-out is the only region the service maps. Untouched pages cost
 * nothing. */
void k_mem_map_phys_bare(uint8_t **virt, uintptr_t phys, size_t size, uint32_t flags)
{
	void *p = mmap(NULL, size, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0);

	(void)phys;
	(void)flags;
	*virt = p == MAP_FAILED ? NULL : p;
}

void printk(const char *fmt, ...)
{
	va_list ap;

	va_start(ap, fmt);
	vfprintf(stderr, fmt, ap);
	va_end(ap);
}

/* ---- the GPU: a kick has completed when its submit returns ---------------- */

const struct device gm2_dk_gpu = { "gpu" };

bool gc_alive(const struct device *dev)
{
	return dev != NULL; /* dk_board.c and zephyr_gc.c each name their own */
}

int gc_ring_submit(struct gc_dev *g, const struct gc_submit *s, uint32_t event, uint32_t fence)
{
	(void)s;
	(void)event;
	g->fence_done = fence;
	return 0;
}

int gc_event_alloc(struct gc_dev *g, uint32_t fence, uint32_t timeout_ms)
{
	(void)g;
	(void)fence;
	(void)timeout_ms;
	return 0;
}

/* No registers, page tables or interrupt: their place in the carve-out
 * (GC_OFF_POOL) is gc_render.c's. */
int gc_bringup_reset(mm_reg_t regs, const struct gc_identity *idp) { (void)regs; (void)idp; return 0; }
int gc_hw_init(struct gc_dev *g) { (void)g; return 0; }
int gc_mmu_init(struct gc_dev *g) { (void)g; return 0; }
int gc_mmu_map(struct gc_dev *g, uint32_t va, uint64_t phys, size_t n)
{
	(void)g; (void)va; (void)phys; (void)n;
	return 0;
}
int gc_mmu_enable(struct gc_dev *g) { (void)g; return 0; }
int gc_ring_init(struct gc_dev *g) { (void)g; return 0; }
void gc_irq_connect(struct gc_dev *g) { (void)g; }
bool gc_irq_handle(struct gc_dev *g) { (void)g; return false; }
void gc_irq_dump(struct gc_dev *g) { (void)g; }
void gc_mmu_dump(struct gc_dev *g) { (void)g; }
void gc_ring_dump(struct gc_dev *g) { (void)g; }
void gc_idle_state_decode(uint32_t idle) { (void)idle; }

/* ---- the OSAL table ------------------------------------------------------- */

extern const struct osal_ops osal_zephyr_ops; /* zephyr_gc.c */
static const struct osal_ops *dk_linux;       /* linux.c's */
static struct osal_ops dk_ops;

/* zephyr_timing.c's: the host's clock and the draw steps are linux.c's */
int osal_zephyr_timing_query(uint32_t what, void *out, size_t out_sz)
{
	return dk_linux->query(what, out, out_sz);
}

static int dk_init(void *platform_arg)
{
	int rc = dk_linux->init(platform_arg);

	return rc ? rc : osal_zephyr_ops.init(platform_arg);
}

static int dk_alloc(uint64_t heap_base, size_t size, uint32_t flags, struct osal_gpu_mem *out)
{
	const int rc = osal_zephyr_ops.gpu_alloc(heap_base, size, flags, out);
	char what[160];

	gm2_dk_what(what, sizeof(what));
	if (rc)
		fprintf(stderr, "gm2: dk-alloc refused (%d) bytes=%zu %s\n", rc, size, what);
	else
		fprintf(stderr, "gm2: dk-alloc gpu=0x%08llx bytes=%zu align=%zu %s\n",
			(unsigned long long)out->gpu, size, osal_mem_align(flags), what);
	return rc;
}

/* ---- the scenes and the kicks --------------------------------------------- */

static struct gm_kick_series dk_kick; /* the frame count, and the kick being printed */
static char dk_scene[256];            /* empty outside a scene's frames */

void gm2_dk_mem(unsigned int entry, const char *when)
{
	char line[256];

	osal_mem_line(line, sizeof(line));
	fprintf(stderr, "glmark2-mem: entry %u %s: %s\n", entry, when, line);
}

void gm2_dk_scene(const char *name)
{
	snprintf(dk_scene, sizeof(dk_scene), "%s", name);
	gm_kick_series_reset(&dk_kick);
}

void gm2_dk_frame(void)
{
	gm_kick_series_frame(&dk_kick);
}

static void dk_submitted(const struct gc_kick_log *k)
{
	char line[GM_KICK_SERIES_LINE];

	dk_kick.submits = 0;
	gm_kick_series_submit(&dk_kick, k, gc_render_ring_pos());
	if (gm_kick_series_line(line, sizeof(line), dk_scene[0] ? dk_scene : "(set-up)", &dk_kick, 0) == 0)
		fprintf(stderr, "%s\n", line);
}

/* Before the library's first call, and before shim.c's gccost_init (a
 * constructor of the default priority), which then chains on this table. */
__attribute__((constructor(200))) static void dk_start(void)
{
	static const struct gc_identity id; /* read by the reset only */

	if (!g_osal)
		abort();
	gc_dev_publish(&gm2_dk_gpu, (mm_reg_t)4096, GM2_DK_CARVEOUT_PHYS, GM2_DK_CARVEOUT_BYTES, &id);
	dk_linux = g_osal;
	dk_ops = osal_zephyr_ops;
	dk_ops.init = dk_init;
	dk_ops.gpu_alloc = dk_alloc;
	dk_ops.present = gm2_dk_present;
	dk_ops.log = dk_linux->log;
	dk_ops.lock = dk_linux->lock;
	dk_ops.unlock = dk_linux->unlock;
	dk_ops.thread_id = dk_linux->thread_id;
	osal_set_ops(&dk_ops);
	gc_debug_set_kick_log(dk_submitted);
}
