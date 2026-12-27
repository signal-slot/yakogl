/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * A long run on the Orange Pi Zero 2W (CONFIG_SLINT_SOAK): what would show a
 * leak or a drift, one line a minute. The board layer's line for the same
 * minute (YAKOGL_BOARD_ORANGEPI_ZERO2W_PACE_S) has the worst frame and the
 * late blankings.
 *
 *   soak: N min: frames, kicks lost, GPU restarts, kicks and draws the GL
 *         library gave up; then KiB: now/the most there was
 *           gl    the GPU memory's pages (the back end's arenas, textures,
 *                 buffers); `held`: freed, a kick may still read them
 *           keep  the shader compiler's results
 *           c     the C heap, and its free bytes
 *           ui    Slint's heap, and its free bytes
 *
 * The line has 200 characters at most: with the board layer's, two hours of
 * both fit into the console's zone in RAM (tools/probes/orangepi_zero2w/noua,
 * noua_selftest.py).
 */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include <zephyr/kernel.h>
#include <zephyr/sys/mem_stats.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/sys_heap.h>

#include <yakogl_drivers.h>

#include "orangepi_zero2w.h"
#include "soak.h"
#include "zephyr_mali_jm_board.h"

int malloc_runtime_stats_get(struct sys_memory_stats *stats); /* zephyr/lib/libc/common */
int shc_online_keep_stats(size_t *in_use, size_t *peak);      /* src/shaderc/online/store.rs */
uint32_t yakogl_gpu_work_lost(void);                          /* src/core/backend.rs */
uint32_t yakogl_draws_refused(void);

#define KIB(bytes) ((uint32_t)((bytes) / 1024u))

struct state {
	struct yd_h618_osal_counts gpu;
	struct sys_memory_stats c, ui;
	size_t keep, keep_peak;
};

static struct sys_heap *s_ui;
static int64_t s_t0;
static uint32_t s_minute; /* the last one told */
static struct state s_first; /* after the first minute: the caches are full */

static void look(struct state *s)
{
	unsigned int key = irq_lock();

	(void)yd_h618_osal_counts(&s->gpu);
	irq_unlock(key);
	(void)malloc_runtime_stats_get(&s->c);
	(void)sys_heap_runtime_stats_get(s_ui, &s->ui);
	(void)shc_online_keep_stats(&s->keep, &s->keep_peak);
}

static void line(const struct state *s, uint32_t frames)
{
	printk("soak: %u min: %u frames, lost %u restarts %u gl-lost %u refused %u; KiB: gl %u/%u held %u, "
	       "keep %u/%u, c %u/%u free %u, ui %u/%u free %u\n",
	       s_minute, frames, (uint32_t)s->gpu.lost, s->gpu.restarts, yakogl_gpu_work_lost(),
	       yakogl_draws_refused(), s->gpu.live_pages * 4u, s->gpu.live_pages_high * 4u,
	       s->gpu.held_pages * 4u, KIB(s->keep), KIB(s->keep_peak), KIB(s->c.allocated_bytes),
	       KIB(s->c.max_allocated_bytes), KIB(s->c.free_bytes), KIB(s->ui.allocated_bytes),
	       KIB(s->ui.max_allocated_bytes), KIB(s->ui.free_bytes));
}

void soak_start(struct sys_heap *ui)
{
	s_ui = ui;
	s_t0 = k_uptime_get();
	s_minute = 0;
	printk("soak: starts at %lld ms of uptime\n", (long long)s_t0);
	(void)orangepi_zero2w_gpu_rail();
}

void soak_frame(uint32_t frames)
{
	const uint32_t minute = (uint32_t)((k_uptime_get() - s_t0) / (60 * MSEC_PER_SEC));
	struct state s;

	if (minute == s_minute) {
		return;
	}
	look(&s);
	if (s_minute == 0u) {
		s_first = s;
	}
	s_minute = minute;
	line(&s, frames);
}

void soak_end(uint32_t frames)
{
	struct state s;

	const bool compare = s_minute != 0u;

	look(&s);
	s_minute = (uint32_t)((k_uptime_get() - s_t0 + 30 * MSEC_PER_SEC) / (60 * MSEC_PER_SEC));
	line(&s, frames);
	if (compare) {
		printk("soak: since the first minute, in bytes: gl %d, keep %d, c %d, ui %d\n",
		       (int)(s.gpu.live_pages - s_first.gpu.live_pages) * 4096,
		       (int)(s.keep - s_first.keep),
		       (int)(s.c.allocated_bytes - s_first.c.allocated_bytes),
		       (int)(s.ui.allocated_bytes - s_first.ui.allocated_bytes));
	}
	printk("soak: the tiler heap: at most %u of %u KiB used by a frame\n",
	       KIB(osal_zephyr_mali_jm_heap_high()), KIB(CONFIG_YAKOGL_MALI_JM_HEAP_BYTES));
	(void)orangepi_zero2w_gpu_rail();
	printk("soak: ends at %lld ms of uptime\n", (long long)k_uptime_get());
}
