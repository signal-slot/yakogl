/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The result record's writer on every board (yakogl_board.h). The format and
 * the rules (the sequence number, breadcrumbs dropped once a result was
 * stored) are driver/rust/src/board/record.rs, reached through yd_record_*.
 * This file keeps the image's one writer, hands each record to the board's
 * sink (board_sink_store) and prints it as the yk-record console line.
 */
#include <zephyr/kernel.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/printk-hooks.h>
#include <zephyr/logging/log_ctrl.h>

#include <yakogl_drivers.h>
#include "yakogl_board.h"
#include "yakogl_record.h"
#include "board_internal.h"

static struct yd_record_writer s_writer;

/*
 * The yk-record console line. printk() reaches the console at once, unless
 * the image logs in deferred mode with CONFIG_LOG_PRINTK (its default):
 * then printk() is a message in the log buffer, and a full buffer drops it
 * ("--- N messages dropped ---"). The AM62P load test of 2026-12-16 lost its
 * result line so, at the end of a run that logged much, and board.sh found
 * no record (verdict=no_record). In that mode the line goes to the
 * console's own character output instead, the routine printk() writes with
 * when it does not log (printk-hooks.h).
 *
 * The log thread writes to the same console, on any CPU. Written while it
 * was printing, the line came out mixed with a log line, character by
 * character ("osayk-l(record: 594b0zep201 ...", the same board, the next
 * run), and was no record either. So the queued messages are printed first
 * (log_flush(): it returns once the log thread has none left), and the line
 * is written with interrupts locked, so that nothing on this CPU cuts into
 * it.
 *
 * log_flush() sleeps until the log thread has emptied the buffer, so it is
 * called only where that can happen (log_flush_possible()). A record is also
 * written in PRE_KERNEL_1 (the i.MX8MP's progress mark and watchdog
 * breadcrumb), before any thread exists: there k_sleep() went into the
 * scheduler with no idle thread, and the Armadillo-X2 faulted in next_up()
 * before its first console line (issue #29811). Before the log thread starts
 * nothing else writes to the console, so the line cannot be mixed.
 */
#if defined(CONFIG_LOG_PRINTK) && defined(CONFIG_LOG_MODE_DEFERRED)
/* Set once enable_logger() (log_core.c, POST_KERNEL at
 * CONFIG_LOG_CORE_INIT_PRIORITY) has created the log thread. */
static bool s_log_thread_up;

static int record_log_thread_up(void)
{
	s_log_thread_up = true;
	return 0;
}
BUILD_ASSERT(CONFIG_LOG_CORE_INIT_PRIORITY < 99, "runs after enable_logger()");
SYS_INIT(record_log_thread_up, POST_KERNEL, CONFIG_LOG_CORE_INIT_PRIORITY + 1);

/* log_flush() may sleep here: the log thread exists, this is a thread and
 * the caller did not lock interrupts. Not in an interrupt, and not in the
 * fatal handler, which runs with interrupts locked (z_fatal_error()). */
static bool log_flush_possible(unsigned int key)
{
	return s_log_thread_up && !k_is_in_isr() && arch_irq_unlocked(key);
}
#endif

static void print_line(const uint32_t w[4])
{
#if defined(CONFIG_LOG_PRINTK) && defined(CONFIG_LOG_MODE_DEFERRED)
	char line[sizeof(YK_RECORD_LINE_PREFIX) + 4 * 9 + 1];
	printk_hook_fn_t out = __printk_get_hook();
	int n = snprintk(line, sizeof(line), YK_RECORD_LINE_FMT, w[0], w[1], w[2], w[3]);

	if (out != NULL && n > 0 && (size_t)n < sizeof(line)) {
		unsigned int key = irq_lock();

		if (log_flush_possible(key)) {
			irq_unlock(key);
			log_flush();
			key = irq_lock();
		}

		for (int i = 0; i < n; i++) {
			out(line[i]);
		}
		irq_unlock(key);
		return;
	}
#endif
	printk(YK_RECORD_LINE_FMT, w[0], w[1], w[2], w[3]);
}

/*
 * Interrupts are locked around the writer and the sink, not a spinlock: the
 * fatal handler stores a record too, and it may have interrupted a store.
 * The line is printed after the lock (print_line), where no log level or
 * log buffer can drop it.
 */
static void emit(int store, const uint32_t w[4], unsigned int key)
{
	if (store) {
		board_sink_store(w);
	}
	irq_unlock(key);
	if (store) {
		print_line(w);
	}
}

void board_result(unsigned int kind, uint32_t w1, uint32_t w2, uint32_t w3)
{
	uint32_t w[4];
	unsigned int key = irq_lock();

	emit(yd_record_result(&s_writer, kind, w1, w2, w3, w), w, key);
}

void board_result_tag(unsigned int kind, uint8_t tag, uint32_t w1, uint32_t w2, uint32_t w3)
{
	uint32_t w[4];
	unsigned int key = irq_lock();

	emit(yd_record_result_tag(&s_writer, kind, tag, w1, w2, w3, w), w, key);
}

/* A board that wants the marks for itself (a timeline) overrides this. */
__weak void board_progress_hook(uint32_t where)
{
	ARG_UNUSED(where);
}

void board_progress(uint32_t where)
{
	uint32_t w[4];
	unsigned int key = irq_lock();

	emit(yd_record_progress(&s_writer, where, k_uptime_get_32(), w), w, key);
	board_progress_hook(where);
}

void board_record_breadcrumb(unsigned int kind, uint8_t tag, uint32_t w1, uint32_t w2,
			     uint32_t w3)
{
	uint32_t w[4];
	unsigned int key = irq_lock();

	emit(yd_record_breadcrumb(&s_writer, kind, tag, w1, w2, w3, w), w, key);
}

bool board_record_have_result(void)
{
	return s_writer.have_result != 0u;
}
