/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The board layer's common part (yakogl_board.h): "still making progress",
 * the GPU reset count and the end of a run, the same steps on every board.
 * What differs (the sink, the reset) is board_internal.h's per-board part.
 */
#include <zephyr/init.h>
#include <zephyr/kernel.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/printk-hooks.h>
#include <errno.h>
#include <string.h>

#include <gles_osal.h>

#include "yakogl_board.h"
#include "yakogl_record.h"
#include "board_internal.h"
#include "sample_glue.h"

#ifdef CONFIG_YAKOGL_MALI_BIFROST
#include <yakogl_drivers.h>
#endif
#ifdef CONFIG_YAKOGL_SHADERC_ONLINE
int shc_online_keep_stats(size_t *in_use, size_t *peak); /* gles_shaderc.h */
#endif
#ifdef CONFIG_YAKOGL
uint32_t yakogl_draws_refused(void); /* src/core/backend.rs */
#endif

/*
 * The OSAL's "show this buffer" (gles_osal.h, present; every Zephyr OSAL
 * takes it when it is linked, src/osal/osal_internal.h): a window surface's
 * finished colour buffer, shown the way board_show() shows a sample's
 * window. With it EGL double-buffers its window surfaces (EGL_BACK_BUFFER)
 * and no sample has to show anything itself. An image without this has no
 * display for EGL: its window surfaces are single-buffered.
 */
int yakogl_zephyr_present(const struct osal_gpu_mem *mem, uint32_t width, uint32_t height,
			  uint32_t stride_bytes, uint32_t format)
{
	if (mem == NULL || mem->phys == 0u) {
		return -EINVAL;
	}

	const struct board_window win = {
		.phys = (uintptr_t)mem->phys, .cpu = mem->cpu, .w = width, .h = height, .stride = stride_bytes,
		.format = format,
	};

	return board_show(&win);
}

#ifdef CONFIG_YAKOGL_BOARD_DISPLAY_BUSY
/*
 * The OSAL's "which of these buffers may the display still scan"
 * (gles_osal.h, display_busy; src/osal/zephyr.c and zephyr_mali.c take it
 * when it is linked):
 * board_display_busy(). Only on a board whose show does not wait; elsewhere
 * the symbol is absent, the op is NULL and EGL keeps its ring of three.
 */
uint32_t yakogl_zephyr_display_busy(const uint64_t *phys, size_t n)
{
	return board_display_busy(phys, n);
}
#endif

/* Uptime in ms of the last board_watchdog_feed(); -1 until the first call.
 * One 64-bit store, read by the feeders' timer handlers. */
static volatile int64_t s_alive_ms = -1;
static volatile bool s_released;

__weak void board_alive_hook(void)
{
}

void board_watchdog_feed(void)
{
	s_alive_ms = k_uptime_get();
	board_alive_hook();
}

bool board_wdog_alive(void)
{
	int64_t at = s_alive_ms;

	if (s_released) {
		return false;
	}
	return at < 0 || k_uptime_get() - at <= (int64_t)CONFIG_YAKOGL_BOARD_ALIVE_S * MSEC_PER_SEC;
}

void board_wdog_release(void)
{
	s_released = true;
}

#if defined(CONFIG_LOG_PRINTK) && defined(CONFIG_LOG_MODE_DEFERRED)
/*
 * In deferred log mode printk() is a message in the log buffer, printed by
 * the log thread. That thread cannot run before every SYS_INIT function has
 * returned, so the boot lines of the board, the OSAL and the drivers all
 * wait in the buffer, and a small one drops most of them: the Pi 4's
 * slint-three image (1024 bytes) printed "--- 58 messages dropped ---" and
 * none of its board lines (issue #29112). With a 16 KiB buffer the same
 * image dropped nothing. Writing at once (CONFIG_LOG_MODE_MINIMAL, as every
 * YakoGL example sets, or IMMEDIATE) keeps every line too, but stalls the
 * caller while the UART sends: that image's frame rate fell from 59.3 to
 * 56.0 fps with IMMEDIATE. So both ways are named. This line is written
 * straight to the console's character output (as record.c writes the
 * record line), where the buffer cannot drop it.
 */
static int board_log_mode_note(void)
{
	static const char note[] = "board: deferred log mode: boot lines wait in the log buffer (CONFIG_LOG_BUFFER_SIZE="
				   STRINGIFY(CONFIG_LOG_BUFFER_SIZE) ") until the log thread runs and are dropped when "
				   "it is full; a larger buffer keeps them, or CONFIG_LOG_MODE_MINIMAL=y prints at "
				   "once (and waits for the UART)\n";
	printk_hook_fn_t out = __printk_get_hook();

	if (out != NULL) {
		for (size_t i = 0; i + 1 < sizeof(note); i++) {
			out(note[i]);
		}
	}
	return 0;
}

/* After the UART console's hook (PRE_KERNEL_1), before any boot line. */
SYS_INIT(board_log_mode_note, PRE_KERNEL_2, 0);
#endif

#ifdef CONFIG_YAKOGL_BOARD_BOOT_TIME
void board_boot_time(const char *where)
{
	/* The architected counter, read directly: k_uptime starts at this
	 * image's own boot, the counter at the boot loader's start of it. */
	uint64_t cnt, frq;

	__asm__ volatile("isb; mrs %0, cntpct_el0" : "=r"(cnt));
	__asm__ volatile("mrs %0, cntfrq_el0" : "=r"(frq));
	printk("boot time: system counter at %s: %llu us (%llu ticks at %llu Hz)\n", where,
	       (unsigned long long)(frq >= 1000000u ? cnt / (frq / 1000000u) : 0u),
	       (unsigned long long)cnt, (unsigned long long)frq);
}

static int board_boot_time_init(void)
{
	board_boot_time("application init");
	return 0;
}

SYS_INIT(board_boot_time_init, APPLICATION, 0);

void board_first_frame(void)
{
	static bool marked;

	if (!marked) {
		marked = true;
		board_boot_time("the first frame");
	}
}
#endif

static uint32_t s_show_copies;

void board_show_copied(uint32_t w, uint32_t h, const char *why)
{
	/* each different reason once: a later one is not hidden by the first
	 * (a board has a handful; one past the table is counted, not printed) */
	static const char *printed[8];

	s_show_copies++;
	for (unsigned int i = 0; i < ARRAY_SIZE(printed); i++) {
		if (printed[i] == NULL) {
			printed[i] = why;
			printk("board: board_show copies the %ux%u window to the screen (%s); "
			       "every copy is counted\n", w, h, why);
			return;
		}
		if (strcmp(printed[i], why) == 0) {
			return;
		}
	}
}

uint32_t board_show_copies(void)
{
	return s_show_copies;
}

#ifdef CONFIG_YAKOGL_DRV_GPU_VIVANTE
/* The Vivante driver's recovery count (src/vivante/gc_render.h). */
uint32_t gc_render_resets(void);
#elif defined(CONFIG_YAKOGL_DRV_GPU_PVR)
/* The PowerVR firmware's recoveries since the render service started (its
 * HWR counter), and the render service's stop (driver/src/pvr_render.h). */
uint32_t pvr_render_hwr_recoveries(void);
typedef void (*pvr_render_stop_fn)(uint32_t cause, uint32_t fence, uint32_t recoveries,
				   uint32_t fl_id, uint32_t kib);
void pvr_render_set_stop_handler(pvr_render_stop_fn fn);
#endif

uint32_t board_gpu_resets(void)
{
#ifdef CONFIG_YAKOGL_DRV_GPU_VIVANTE
	return gc_render_resets();
#elif defined(CONFIG_YAKOGL_DRV_GPU_PVR)
	/* The firmware recovers a hung data master itself (HWR) and counts
	 * it; a run that recovered is never a clean pass. */
	return pvr_render_hwr_recoveries();
#elif defined(CONFIG_YAKOGL_MALI_BIFROST)
	/* The job-manager Mali's OSAL restarts the GPU after a lost kick. */
	struct yd_h618_osal_counts c = {0};

	/* the job interrupt writes the counts: interrupts locked, as the entry says */
	unsigned int key = irq_lock();

	(void)yd_h618_osal_counts(&c);
	irq_unlock(key);
	return (uint32_t)MIN(c.lost, UINT32_MAX);
#else
	/* The V3D driver does not recover a wedged GPU: a hang ends the run
	 * at the watchdog instead. */
	return 0;
#endif
}

#if defined(CONFIG_YAKOGL) && defined(CONFIG_YAKOGL_GPU_POWERVR)
/* The PowerVR OSAL's run-end record (src/osal/zephyr.c): the pending-free
 * queue, the render pool's summary and the depth/stencil line. */
void osal_zephyr_diag_print(void);
#endif

/* The hold and the reset after a run's verdict. */
static FUNC_NORETURN void board_hold_and_reset(int hold)
{
	/* The display's counters around the hold, and the diagnosis knobs of
	 * the AM62P (the known-colour fill, the register dump): sample_glue.c,
	 * the same lines pvr_sample_finish prints; nothing on the other boards. */
	pvr_sample_before_hold();
	printk("board: holding %d s, then the reset\n", hold);
	/* The watchdog feeders are timers: they feed through the hold, up to
	 * CONFIG_YAKOGL_BOARD_LIFETIME_S, while this says it is alive. */
	for (int s = 0; s < hold; s++) {
		board_watchdog_feed();
		k_sleep(K_SECONDS(1));
	}
	pvr_sample_after_hold();
	board_reset();
}

#ifdef CONFIG_YAKOGL_DRV_GPU_PVR
/* The PowerVR render service stopped taking kicks (pvr_render.h): the run
 * ends here, with the GPU_STOP record as its verdict. Called inside the
 * sample's GL call, so the OSAL's run-end lines (the GL side's owners, the
 * backend's) are not printed; the driver printed its own before this. */
static void board_pvr_stopped(uint32_t cause, uint32_t fence, uint32_t recoveries, uint32_t fl_id,
			      uint32_t kib)
{
	printk("board: FAIL the GPU driver stopped the run (cause %u, fence %u, list %u, %u KiB, GPU recoveries %u); the GL side's run-end lines are not printed\n",
	       cause, fence, fl_id, kib, recoveries);
	board_result_tag(YK_RECORD_KIND_GPU_STOP, (uint8_t)cause, fence, recoveries,
			 (fl_id << 24) | (kib > 0xffffffu ? 0xffffffu : kib));
	board_hold_and_reset(CONFIG_YAKOGL_BOARD_HOLD_FAIL_S);
}

static int board_pvr_stop_init(void)
{
	pvr_render_set_stop_handler(board_pvr_stopped);
	return 0;
}

SYS_INIT(board_pvr_stop_init, APPLICATION, 0);
#endif

__weak void board_finish_record(bool pass)
{
	ARG_UNUSED(pass);
}

__weak void board_last_lines(void)
{
}

FUNC_NORETURN void board_finish(const char *name, int rc)
{
	uint32_t resets = board_gpu_resets();

#if defined(CONFIG_YAKOGL) && defined(CONFIG_YAKOGL_GPU_POWERVR)
	/* every run that ends here prints the pool's state (glmark2's terrain,
	 * docs/notes/pvr-render-pool.md); gl_test ends
	 * elsewhere and prints its own */
	osal_zephyr_diag_print();
#endif
#ifdef CONFIG_YAKOGL_SHADERC_ONLINE
	/* every arena prints its high-water every run (CLAUDE.md): the online
	 * compiler's keep region, which refuses a compile when it is full */
	{
		size_t keep_now = 0, keep_peak = 0;

		(void)shc_online_keep_stats(&keep_now, &keep_peak);
		printk("shaderc: keep high-water %zu of %u bytes (%zu held now)\n", keep_peak,
		       (unsigned int)CONFIG_YAKOGL_SHADERC_KEEP_BYTES, keep_now);
	}
#endif
#ifdef CONFIG_YAKOGL
	printk("yakogl: draws refused %u\n", yakogl_draws_refused());
#endif
	bool pass = rc == 0 && resets == 0u;
	int hold = pass ? CONFIG_YAKOGL_BOARD_HOLD_S : CONFIG_YAKOGL_BOARD_HOLD_FAIL_S;

	if (name == NULL) {
		name = "sample";
	}
	if (pass) {
		printk("%s: PASS\n", name);
	} else if (rc == 0) {
		printk("%s: FAIL the GPU was reset %u time(s): a recovered hang, not a clean run\n",
		       name, resets);
	} else {
		printk("%s: FAIL rc=%d\n", name, rc);
	}
	/* The sample's own result record is its verdict, with the detail; the
	 * APP record is written when there is none, and over it when the GPU
	 * was reset (a reset is never a clean pass). */
	if (!board_record_have_result() || resets != 0u) {
		board_result(YK_RECORD_KIND_APP,
			     (pass ? YK_RECORD_STATUS_PASS : YK_RECORD_STATUS_FAIL) |
				     (s_show_copies != 0u ? YK_RECORD_APP_SHOWN_BY_COPY : 0u),
			     0u, resets);
	}
	board_finish_record(pass);
	board_hold_and_reset(hold);
}
