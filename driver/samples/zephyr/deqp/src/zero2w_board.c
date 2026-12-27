/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * dEQP on the Orange Pi Zero 2W (Mali-G31): the board's part of the image. No
 * UART: the record is the console's copy in RAM, which Linux reads after the
 * reset (tools/probes/orangepi_zero2w/deqp has the driver of a whole tree,
 * deqp_log.c the records, DEQP_ROW_RECORD).
 *
 * The watchdog is fed by a thread of its own, unlike in the board's other
 * images (orangepi_zero2w.h): dEQP compares its pictures on the CPU for longer
 * than the watchdog's 16 s in one call. What it must not hide, a case that does
 * not end, the thread bounds itself: a case has CONFIG_DEQP_ZERO2W_CASE_S,
 * then the run is ended with that case on record. A hang with the interrupts
 * off, or a bus that stops, stops the thread, too.
 *
 * A case ends when the GPU has: what it submitted is waited for, and what of it
 * was lost stands in its own record (zero2w_deqp_lost()). The GL library
 * withholds the first read after a loss (yakogl_gpu_work_lost()); that read is
 * made here, so that it is not the next case's.
 *
 * No record is ever overwritten: what a case prints beyond CASE_LOG is dropped
 * and counted, and the row ends while the log still has room for one more case
 * and for the row's end. The cases left run in the next row.
 *
 * A GPU that no restart brought back ends the row at the end of the case: every
 * case after it would fail for nothing.
 */
#include <zephyr/init.h>
#include <zephyr/kernel.h>
#include <zephyr/sys/mem_stats.h>
#include <zephyr/sys/printk.h>

#include <GLES2/gl2.h>
#include <yakogl_drivers.h>

#include "noua.h"
#include "orangepi_zero2w.h"
#include "osal_internal.h"     /* osal_mali_diag_print */
#include "sample_glue.h"       /* pvr_sample_finish */
#include "zephyr_mali_board.h" /* osal_zephyr_mali_board_feed */
#include "zephyr_mali_jm_board.h"

int malloc_runtime_stats_get(struct sys_memory_stats *stats); /* zephyr/lib/libc/common */
uint32_t yakogl_gpu_work_lost(void);                          /* src/core/backend.rs */

#ifndef ZERO2W_DEQP_BUILD
#define ZERO2W_DEQP_BUILD "unknown"
#endif

/* Bytes of console: what one case may print, and what is kept for the row's end
 * (its lines, some 1300) or a fatal error's dump. */
#define CASE_LOG 4096u
#define END_LOG  4096u

static atomic_t s_since_s; /* the uptime of the last case's start or end */
static size_t s_c_high;    /* the C heap's high-water mark at the last case's end */

static struct yd_h618_osal_counts counts(void)
{
	struct yd_h618_osal_counts c = {0};
	unsigned int key = irq_lock();

	(void)yd_h618_osal_counts(&c);
	irq_unlock(key);
	return c;
}

/* deqp_log.c, before a case's first record and before its result: how much of
 * the GPU's work was lost since the last call. Afterwards no work is under way
 * and the next read is not withheld. */
uint32_t zero2w_deqp_lost(void)
{
	static uint32_t told;
	struct sys_memory_stats m;
	uint32_t lost;

	glFinish();
	lost = yakogl_gpu_work_lost() - told;
	if (lost != 0u) {
		uint8_t px[4];

		glReadPixels(0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px);
		/* the read's own error is no error of the next case */
		for (int i = 0; i < 8 && glGetError() != GL_NO_ERROR; i++) {
		}
		told += lost;
	}
	if (malloc_runtime_stats_get(&m) == 0) {
		s_c_high = m.max_allocated_bytes;
	}
	return lost;
}

/* deqp_log.c: a case's start is on record, what follows is the case's */
void zero2w_deqp_case_console(void)
{
	(void)noua_log_limit(CASE_LOG);
}

/* before the lines of the row itself */
void zero2w_deqp_row_console(void)
{
	const uint32_t dropped = noua_log_limit(NOUA_LOG_ALL);

	if (dropped != 0u) {
		printk("\ndeqp: %u more bytes of the case's console dropped\n", dropped);
	}
}

/* a case's result is on record */
void zero2w_deqp_room(void)
{
	if (noua_log_room() < CASE_LOG + END_LOG) {
		orangepi_zero2w_end("the log is full, the row is over");
	}
}

/* However the row ends: how much memory it needed. No lock is taken here: the
 * end may have come while the main thread held the C heap's. */
static void marks(void)
{
	printk("deqp: marks: GPU memory %u of %u KiB, C heap %u of %u KiB, tiler heap %u of %u KiB\n",
	       counts().live_pages_high * 4u, CONFIG_YAKOGL_MALI_CARVEOUT_BYTES / 1024,
	       (uint32_t)(s_c_high / 1024u), CONFIG_COMMON_LIBC_MALLOC_ARENA_SIZE / 1024,
	       (uint32_t)(osal_zephyr_mali_jm_heap_high() / 1024u),
	       CONFIG_YAKOGL_MALI_JM_HEAP_BYTES / 1024);
}

/* deqp_log.c: a case begins or has ended */
void osal_zephyr_mali_board_feed(void)
{
	if (counts().dead != 0u) {
		orangepi_zero2w_end("the GPU is dead, the row is over");
	}
	atomic_set(&s_since_s, (atomic_val_t)(k_uptime_get() / MSEC_PER_SEC));
}

static void watch(void *a, void *b, void *c)
{
	ARG_UNUSED(a);
	ARG_UNUSED(b);
	ARG_UNUSED(c);
	for (;;) {
		const int64_t s = k_uptime_get() / MSEC_PER_SEC - atomic_get(&s_since_s);

		if (s > CONFIG_DEQP_ZERO2W_CASE_S) {
			zero2w_deqp_row_console();
			printk("\ndeqp: the case took more than %d s\n", CONFIG_DEQP_ZERO2W_CASE_S);
			orangepi_zero2w_end("a case that does not end");
		}
		orangepi_zero2w_alive();
		k_sleep(K_SECONDS(1));
	}
}
/* above the main thread */
K_THREAD_DEFINE(deqp_watch, 4096, watch, NULL, NULL, NULL, K_PRIO_COOP(2), 0, 0);

static int zero2w_deqp_report(void)
{
	printk("zero2w_deqp: build %s\n", ZERO2W_DEQP_BUILD);
	orangepi_zero2w_at_end(marks);
	return 0;
}
SYS_INIT(zero2w_deqp_report, APPLICATION, 1);

int pvr_sample_finish(int rc)
{
	osal_mali_diag_print();
	printk("deqp: %s (rc=%d)\n", rc ? "FAILED" : "OK", rc);
	noua_verdict(rc != 0 ? NOUA_VERDICT_FAIL : NOUA_VERDICT_PASS);
	orangepi_zero2w_end("the row is over");
}
