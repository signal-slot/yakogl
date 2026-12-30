/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * zephyr_mali_jm.c - Zephyr OSAL backend for YakoGL on a job-manager Mali
 * (arch 7, Bifrost: the Orange Pi Zero 2W's Mali-G31). zephyr_mali.c is the
 * one for the Malis with a CSF firmware; the build compiles one of the two
 * (CONFIG_YAKOGL_MALI_BIFROST).
 *
 * The logic is Rust (driver/rust, board::orangepi_zero2w_osal, through the
 * yd_h618_osal_* entries of yakogl_drivers.h, which say what each op does);
 * this file holds what is the image's: the GPU's memory, the delay, the log
 * and the table. The GPU's power and its interrupt line are the board's
 * (zephyr_mali_jm_board.h).
 * docs/notes/orange-pi-zero-2w-gl.md has the design.
 *
 * Kicks: submit returns with the kick running or waiting behind the one that
 * does; the job interrupt starts what comes next. Every entry of the Rust side
 * is called with interrupts locked, the interrupt's among them, so they never
 * meet. A wait looks at the GPU itself every WAIT_POLL_US, with the lock taken
 * for each look only, so it ends with or without the interrupt; the first
 * look past a chain's 500 ms stops it and restarts the GPU.
 *
 * Memory: one .noinit block, 2 MiB aligned, made Normal non-cacheable in
 * place as zephyr_mali.c's (its comment says why it is done so): the page
 * tables, the tiler heap, the carve-out, whose last bytes are the window.
 */

#include <errno.h>
#include <stdarg.h>
#include <stdbool.h>
#include <string.h>

#include <zephyr/cache.h>
#include <zephyr/kernel.h>
#include <zephyr/kernel/internal/mm.h>
#include <zephyr/kernel/mm.h>
#include <zephyr/linker/section_tags.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/util.h>

#include "gles_osal.h"
#include "osal_internal.h"
#include "osal_log.h"
#include "zephyr_mali_jm_board.h"
#include <yakogl_drivers.h>

#define PAGE         4096u
#define JM_BLOCK     (2u * 1024u * 1024u)
#define JM_HEAP      CONFIG_YAKOGL_MALI_JM_HEAP_BYTES
#define JM_CARVE     CONFIG_YAKOGL_MALI_CARVEOUT_BYTES
#define JM_WINDOW    CONFIG_YAKOGL_MALI_WINDOW_BYTES
#define JM_TABLES    YD_H618_OSAL_TABLE_PAGES(JM_HEAP, JM_CARVE)
/* the heap and the carve-out at 2 MiB boundaries, the tables after them */
#define OFF_HEAP     ((size_t)0)
#define OFF_CARVE    (OFF_HEAP + JM_HEAP)
#define OFF_TABLES   (OFF_CARVE + (size_t)JM_CARVE)
#define JM_MEM_BYTES ROUND_UP(OFF_TABLES + JM_TABLES * PAGE, JM_BLOCK)

BUILD_ASSERT(JM_HEAP % JM_BLOCK == 0 && JM_HEAP <= YD_H618_OSAL_HEAP_MAX,
	     "the tiler heap is whole 2 MiB blocks");
BUILD_ASSERT(JM_CARVE % PAGE == 0 && JM_CARVE <= YD_H618_OSAL_CARVE_MAX,
	     "the carve-out is whole pages");
BUILD_ASSERT(JM_WINDOW % PAGE == 0 && JM_WINDOW < JM_CARVE,
	     "the window is whole pages at the carve-out's end, not all of it");

static uint8_t jm_mem[JM_MEM_BYTES] __noinit __aligned(JM_BLOCK);

#define WAIT_POLL_US 10u

static struct {
	bool inited;
	bool uncached;
	uint64_t waited_us; /* in wait and for room, by the application */
} s;

static int mem_uncache(void)
{
	int rc;

	if (s.uncached) {
		return 0;
	}
	memset(jm_mem, 0, sizeof(jm_mem));
	rc = sys_cache_data_flush_and_invd_range(jm_mem, sizeof(jm_mem));
	if (rc == 0) {
		rc = k_mem_update_flags(jm_mem, sizeof(jm_mem),
					K_MEM_PERM_RW | K_MEM_ARM_NORMAL_NC);
	}
	s.uncached = rc == 0;
	return rc;
}

int osal_zephyr_mali_window_mem(uintptr_t *phys, void **cpu, size_t *bytes)
{
	uint8_t *at = jm_mem + OFF_CARVE + JM_CARVE - JM_WINDOW;
	int rc;

	*phys = 0;
	*cpu = NULL;
	*bytes = 0;
	if (JM_WINDOW == 0) {
		return -ENOTSUP;
	}
	rc = mem_uncache();
	if (rc != 0) {
		return rc;
	}
	*phys = k_mem_phys_addr(at);
	*cpu = at;
	*bytes = JM_WINDOW;
	return 0;
}

static void delay_us(uint32_t us)
{
	k_busy_wait(us);
}

static uint64_t now_us(void)
{
	return k_cyc_to_us_floor64(k_cycle_get_64());
}

/* ---- lifecycle ---------------------------------------------------------- */

static int z_init(void *platform_arg)
{
	struct yd_h618_osal_mem mem = {
		.tables = jm_mem + OFF_TABLES,
		.table_pages = JM_TABLES,
		.heap_bytes = JM_HEAP,
		.carve = jm_mem + OFF_CARVE,
		.carve_bytes = JM_CARVE,
		.window_bytes = JM_WINDOW,
	};
	static struct yd_h618_osal_up o;
	uint32_t *trace = NULL;
	uintptr_t gpu = 0;
	int rc;

	ARG_UNUSED(platform_arg);
	if (s.inited) {
		return 0;
	}
	rc = mem_uncache();
	if (rc != 0) {
		printk("osal(mali-jm): the GPU's memory was not made uncached: rc %d\n", rc);
		return rc;
	}
	mem.tables_pa = k_mem_phys_addr(jm_mem + OFF_TABLES);
	mem.heap_pa = k_mem_phys_addr(jm_mem + OFF_HEAP);
	mem.carve_pa = k_mem_phys_addr(jm_mem + OFF_CARVE);
	rc = osal_zephyr_mali_jm_board_up(&gpu, &trace);
	if (rc != 0) {
		return rc;
	}
	rc = yd_h618_osal_up(gpu, &mem, delay_us, now_us, trace, &o);
	printk("osal(mali-jm): up rc %d stop %u detail 0x%x: GPU_ID 0x%08x; probe stop %u refusal %u "
	       "detail 0x%08x%08x, READY L2 0x%x SHADER 0x%x TILER 0x%x\n",
	       rc, o.stop, o.detail, o.probe.ident.gpu_id, o.probe.stop, o.probe.refusal,
	       o.probe.detail[1], o.probe.detail[0], o.probe.ready[0], o.probe.ready[1],
	       o.probe.ready[2]);
	if (rc != 0) {
		return rc;
	}
	printk("osal(mali-jm): memory at 0x%llx: heap %u KiB, carve-out %u KiB (the last %u the "
	       "window), %u table pages\n",
	       (unsigned long long)mem.heap_pa, (unsigned int)(JM_HEAP / 1024u),
	       (unsigned int)(JM_CARVE / 1024u), (unsigned int)(JM_WINDOW / 1024u),
	       (unsigned int)JM_TABLES);
	unsigned int key = irq_lock();

	yd_h618_osal_irq_on();
	osal_zephyr_mali_jm_board_irq_on();
	irq_unlock(key);
	s.inited = true;
	return 0;
}

bool osal_zephyr_mali_jm_isr(void)
{
	return yd_h618_osal_irq() != 0u;
}

static void counts(struct yd_h618_osal_counts *c)
{
	unsigned int key = irq_lock();

	(void)yd_h618_osal_counts(c);
	irq_unlock(key);
}

uint64_t osal_mali_waited_us(void)
{
	return s.waited_us;
}

void osal_mali_diag_print(void)
{
	struct yd_h618_osal_counts c;

	counts(&c);
	printk("osal(mali-jm): kicks %llu, lost %llu, restarts %u%s; vertex/tiler chains %u in %llu us "
	       "(the last %u), fragment %u in %llu us (the last %u)\n",
	       (unsigned long long)c.kicks, (unsigned long long)c.lost, c.restarts,
	       c.dead != 0u ? ", DEAD" : "", c.chains[1], (unsigned long long)c.total_us[1],
	       c.last_us[1], c.chains[0], (unsigned long long)c.total_us[0], c.last_us[0]);
	printk("osal(mali-jm): %u pages in use of %u (high-water %u), %u held, frees refused %u\n",
	       c.live_pages, (unsigned int)((JM_CARVE - JM_WINDOW) / PAGE), c.live_pages_high,
	       c.held_pages, c.refused_frees);
	printk("osal(mali-jm): %u kicks submitted while another ran; the GPU without a kick %llu us, "
	       "the CPU waiting for it %llu us\n",
	       c.overlapped, (unsigned long long)c.idle_us, (unsigned long long)s.waited_us);
	printk("osal(mali-jm): the ends of %u chains seen by the interrupt, %u by a wait; %u interrupts "
	       "with nothing to do%s\n",
	       c.ends_irq, c.ends_poll, c.spurious,
	       s.inited && c.irq_on == 0u ? ", the interrupt GIVEN UP" : "");
}

void osal_mem_line(char *buf, size_t n)
{
	struct yd_h618_osal_counts c;

	counts(&c);
	snprintk(buf, n, "osal(mali-jm) mem: %u KiB in use of %u (high-water %u), %u held",
		 c.live_pages * 4u, (unsigned int)((JM_CARVE - JM_WINDOW) / 1024u),
		 c.live_pages_high * 4u, c.held_pages * 4u);
}

/* the entries that read the shared state, with interrupts locked as their
 * contract says: the job interrupt writes it */
static int64_t oldest_locked(void)
{
	unsigned int key = irq_lock();
	int64_t last = yd_h618_osal_oldest();

	irq_unlock(key);
	return last;
}

/* The last kick lost, once. */
static void fault_print(void)
{
	static uint64_t told;
	struct yd_h618_osal_counts c;
	struct yd_h618_osal_fault f;

	unsigned int key = irq_lock();
	int frc = yd_h618_osal_fault(&f);

	irq_unlock(key);
	/* a kick is lost inside a call for another fence, too */
	if (frc != 0 || f.kick == 0u || f.kick == told) {
		return;
	}
	counts(&c);
	told = f.kick;
	printk("osal(mali-jm): kick %llu LOST: slot %u (%s)%s after %u us, JS_STATUS 0x%08x, head "
	       "0x%llx, tail 0x%llx, JS_COMMAND_NEXT 0x%x\n",
	       (unsigned long long)f.kick, f.slot, f.slot == 1u ? "vertex/tiler" : "fragment",
	       f.timed_out != 0u ? " timed out" : "", f.waited_us, f.js_status,
	       (unsigned long long)f.head, (unsigned long long)f.tail, f.busy);
	printk("osal(mali-jm):   MMU_INT_RAWSTAT 0x%x, AS_FAULTSTATUS 0x%08x, address 0x%llx\n",
	       f.mmu_raw, f.mmu_status, (unsigned long long)f.mmu_address);
	printk("osal(mali-jm):   header %08x %08x %08x %08x %08x %08x %08x %08x\n", f.header[0],
	       f.header[1], f.header[2], f.header[3], f.header[4], f.header[5], f.header[6],
	       f.header[7]);
	printk("osal(mali-jm):   the GPU was %s (restart %u)\n",
	       c.dead != 0u ? "NOT restarted: every later kick is -EIO" : "restarted", c.restarts);
}

/* The op `wait`: 0 the kick ran, 1 the time is over, -EIO the kick was lost. */
static int wait_for(int64_t fence, int64_t timeout_us)
{
	const uint64_t t0 = now_us();
	int rc;

	for (;;) {
		unsigned int key = irq_lock();

		rc = yd_h618_osal_poll(fence);
		irq_unlock(key);
		if (rc != 1 || (timeout_us >= 0 && now_us() - t0 >= (uint64_t)timeout_us)) {
			break;
		}
		k_busy_wait(WAIT_POLL_US);
	}
	s.waited_us += now_us() - t0;
	fault_print();
	return rc;
}

static void z_shutdown(void)
{
	unsigned int key;
	int64_t last;
	int rc;

	/* bounded: a kick that hangs is stopped and lost */
	while ((last = oldest_locked()) != 0) {
		(void)wait_for(last, -1);
	}
	key = irq_lock();
	rc = yd_h618_osal_shutdown();
	irq_unlock(key);
	s.inited = false;
	printk("osal(mali-jm): shutdown rc %d\n", rc);
	osal_mali_diag_print();
}

/* ---- GPU memory --------------------------------------------------------- */

static int z_gpu_alloc(uint64_t heap_base, size_t size, uint32_t flags, struct osal_gpu_mem *out)
{
	unsigned int key;
	int64_t kick;
	int rc;

	ARG_UNUSED(heap_base);
	for (;;) {
		key = irq_lock();
		rc = yd_h618_osal_alloc(size, flags & OSAL_MEM_GPU_EXEC, out);
		kick = yd_h618_osal_oldest();
		irq_unlock(key);
		if (rc != -ENOMEM || kick == 0) {
			return rc;
		}
		/* what the kick holds comes back with it */
		(void)wait_for(kick, -1);
	}
}

static int z_gpu_free(struct osal_gpu_mem *mem)
{
	unsigned int key = irq_lock();
	int rc = yd_h618_osal_free(mem);

	irq_unlock(key);
	return rc;
}

static int z_map_phys(uint64_t heap_base, uint64_t phys, size_t size, uint32_t flags,
		      struct osal_gpu_mem *out)
{
	ARG_UNUSED(heap_base);
	ARG_UNUSED(flags);
	unsigned int key = irq_lock();
	int rc = yd_h618_osal_map_phys(phys, size, out);

	irq_unlock(key);
	return rc;
}

/* the CPU's mapping is uncached; a job cleans the GPU's caches at its ends */
static void z_cache_nop(void *cpu, size_t n)
{
	ARG_UNUSED(cpu);
	ARG_UNUSED(n);
}

/* ---- submit + completion ------------------------------------------------ */

static int64_t z_submit(const void *kick_desc, size_t kick_desc_len)
{
	const struct osal_mali_job_kick *k = kick_desc;
	int64_t fence;

	if (k == NULL || kick_desc_len != sizeof(*k)) {
		return -EINVAL;
	}
	for (;;) {
		unsigned int key = irq_lock();

		fence = yd_h618_osal_submit(k->vertex_tiler, k->fragment);
		irq_unlock(key);
		if (fence != -EAGAIN) {
			break;
		}
		(void)wait_for(oldest_locked(), -1);
	}
	fault_print();
	return fence;
}

static int64_t z_completed(void)
{
	unsigned int key = irq_lock();
	int64_t done = yd_h618_osal_completed();

	irq_unlock(key);
	fault_print();
	return done;
}

static int z_query(uint32_t what, void *out, size_t out_sz)
{
	unsigned int key;
	int rc;

	if (out == NULL) {
		return -EINVAL;
	}
	switch (what) {
	case OSAL_QUERY_MALI_GPU: {
		struct osal_mali_gpu *g = out;
		uint32_t w[3];

		if (out_sz != sizeof(*g)) {
			return -EINVAL;
		}
		key = irq_lock();
		rc = yd_h618_osal_gpu(w, NULL);
		irq_unlock(key);
		if (rc != 0) {
			return -EINVAL;
		}
		*g = (struct osal_mali_gpu){
			.gpu_id = w[0], .tiler_features = w[1], .core_features = w[2]};
		return 0;
	}
	case OSAL_QUERY_MALI_THREADS: {
		struct yd_h618_osal_threads t;

		BUILD_ASSERT(sizeof(t) == sizeof(struct osal_mali_threads));
		if (out_sz != sizeof(t)) {
			return -EINVAL;
		}
		key = irq_lock();
		rc = yd_h618_osal_gpu(NULL, &t);
		irq_unlock(key);
		if (rc != 0) {
			return -EINVAL;
		}
		memcpy(out, &t, sizeof(t));
		return 0;
	}
	case OSAL_QUERY_MALI_JM_HEAP: {
		struct osal_mali_jm_heap *h = out;

		if (out_sz != sizeof(*h)) {
			return -EINVAL;
		}
		key = irq_lock();
		rc = yd_h618_osal_heap(&h->gpu, &h->size);
		irq_unlock(key);
		return rc;
	}
	case OSAL_QUERY_MALI_FRAME_OPEN:
		if (out_sz != sizeof(uint32_t)) {
			return -EINVAL;
		}
		key = irq_lock();
		yd_h618_osal_frame_open(*(const uint32_t *)out);
		irq_unlock(key);
		return 0;
	case OSAL_QUERY_CLOCK_NS:
	case OSAL_QUERY_CYCLES:
	case OSAL_QUERY_DRAW_STATS:
		return osal_zephyr_timing_query(what, out, out_sz);
	default:
		return -ENOTSUP;
	}
}

/* ---- diagnostics, threads ------------------------------------------------ */

static void z_log(const char *fmt, ...)
{
	struct osal_log_line line;
	const char *text;
	va_list ap;

	va_start(ap, fmt);
	text = osal_log_format(&line, osal_vsnprintk, fmt, ap);
	va_end(ap);
	printk("%s\n", text);
}

/* the board layer's, weak: NULL without it (zephyr_mali.c) */
extern uint32_t yakogl_zephyr_display_busy(const uint64_t *phys, size_t n) __attribute__((weak));

static uint32_t z_thread_id(void)
{
	uintptr_t t = (uintptr_t)k_current_get();

	return (uint32_t)(t ^ (t >> 16 >> 16));
}

const struct osal_ops osal_zephyr_ops = {
	.init         = z_init,
	.shutdown     = z_shutdown,
	.gpu_alloc    = z_gpu_alloc,
	.gpu_free     = z_gpu_free,
	.map_phys     = z_map_phys,
	.cache_flush  = z_cache_nop,
	.cache_invd   = z_cache_nop,
	.submit       = z_submit,
	.wait         = wait_for,
	.completed    = z_completed,
	.query        = z_query,
	.log          = z_log,
	.thread_id    = z_thread_id,
	.present      = yakogl_zephyr_present,
	.display_busy = yakogl_zephyr_display_busy,
};

void osal_zephyr_register(void)
{
	osal_set_ops(&osal_zephyr_ops);
}
