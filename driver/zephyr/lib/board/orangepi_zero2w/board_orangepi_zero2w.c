/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The board layer on the Orange Pi Zero 2W (yakogl_board.h):
 *   window   the Mali OSAL's window memory (CONFIG_YAKOGL_MALI_WINDOW_BYTES),
 *            given out from its start in whole pages, a part per call, until
 *            it is used up. Uncached.
 *   screen   HDMI at 1280x720, 60 Hz. The first board_window() turns it on,
 *            black: before eglInitialize(), so that the run's end turns the
 *            display off before the GPU. A window smaller than the screen is
 *            in the middle. board_show() waits for the vertical blanking and
 *            gives the display engine the window's address in it; nothing is
 *            copied.
 *   record   the console's line (common/record.c), which noua.c keeps in RAM,
 *            and noua's verdict
 *   watchdog fed by the main loop, not by a timer: board_watchdog_feed(),
 *            board_progress() and board_show() call orangepi_zero2w_alive()
 *   reset    orangepi_zero2w_end(): the display and the GPU off, halted, and
 *            the watchdog resets the SoC
 *
 * No tearing: the address is written within 100 us of the blanking's start,
 * and the display engine starts to read more than 400 us after it
 * (soc::h618_display_chain::flip). Whether the engine takes a new address at
 * once or at its next frame is not documented; if at the next frame, it could
 * read the old buffer for one frame more. With three buffers in turn neither
 * matters: a buffer is drawn into again two shows after it left the screen's
 * turn. EGL's own ring has three (src/gl/egl.rs); an application that swaps
 * windows of its own takes three, or four when it records a frame while two
 * are on the GPU (examples/slint/src/main.c, SLINT_PIPELINE).
 * docs/notes/orange-pi-zero-2w-hdmi.md, "An animated picture".
 */
#include <errno.h>
#include <string.h>

#include <zephyr/kernel.h>
#include <zephyr/kernel/mm.h>
#include <zephyr/sys/device_mmio.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/util.h>

#include <EGL/eglplatform.h>
#include <yakogl_drivers.h>

#include "board_internal.h"
#include "noua.h"
#include "orangepi_zero2w.h"
#include "osal_internal.h" /* osal_mali_diag_print */
#include "yakogl_board.h"
#include "zephyr_mali_jm_board.h"

#define PAGE 4096u

/* The status word's steps of the display's stages: 121 to 134, as the probes'
 * that also have a GPU (disp_run.h). The application's are its own marks. */
#define STEP_CHAIN 120

/* Three frames: a blanking that does not come in this time never will. */
#define FLIP_TIMEOUT_US 50000u

/* The timer's own rate is too coarse for the blanking (a tick is 100 us). */
BUILD_ASSERT(IS_ENABLED(CONFIG_TIMER_HAS_64BIT_CYCLE_COUNTER), "board_show() needs the counter");

static struct yd_h618_disp s_disp;
static enum { DISP_OFF, DISP_UP, DISP_FAILED } s_state;
static size_t s_given; /* of the window memory */

/* What the shows were like since the last line, and in the whole run. */
static struct {
	uint64_t since_us;                /* the last line */
	uint64_t shown_us;                /* the last show's return; 0: none yet */
	uint32_t frames, late;            /* since it */
	uint32_t worst_us, worst_work_us; /* from show to show; without the wait */
	uint32_t first_line, last_line;   /* the TCON's lines at the writes */
	uint32_t total, total_late, total_worst_us;
} s_pace;

static uint64_t now_us(void)
{
	return k_cyc_to_us_floor64(k_cycle_get_64());
}

static void stage(uint32_t n)
{
	noua_step((uint8_t)(STEP_CHAIN + n));
}

static void line(const char *text)
{
	printk("display: %s\n", text);
}

static void delay_us(uint32_t us)
{
	k_busy_wait(us);
}

static int map_display(void)
{
	static const struct {
		uintptr_t phys;
		size_t len;
	} pages[] = {YD_H618_DISP_PAGES};

	for (size_t i = 0; i < ARRAY_SIZE(pages); i++) {
		mm_reg_t v;

		device_map(&v, pages[i].phys, pages[i].len, K_MEM_CACHE_NONE);
		if (v != pages[i].phys) {
			printk("display: 0x%lx is mapped at 0x%lx\n", (unsigned long)pages[i].phys,
			       (unsigned long)v);
			return -EFAULT;
		}
	}
	return 0;
}

static int display_up(void)
{
	struct yd_h618_disp_report r = {0};
	int rc = map_display();

	if (rc != 0) {
		return rc;
	}
	s_disp = (struct yd_h618_disp){
		.mode = YD_H618_DISP_720P,
		.show = YD_H618_DISP_BACKGROUND,
		.stage = stage,
		.line = line,
		.delay_us = delay_us,
		.trace = noua_trace(),
	};
	orangepi_zero2w_disp_guard(&s_disp);
	rc = yd_h618_disp_up(&s_disp, &r);
	if (rc != 0) {
		printk("display: stage %u failed, rc %d\n", r.failed_stage, rc);
		(void)yd_h618_disp_census(&s_disp);
		return rc;
	}
	printk("display: UP at %lld ms: 1280x720, black, PHY lock %u, HPD %u, RX_SENSE 0x%x\n",
	       (long long)k_uptime_get(), r.phy_lock, r.hpd, r.rx_sense);
	return 0;
}

int board_window(uint32_t w, uint32_t h, struct board_window *out)
{
	uintptr_t phys;
	size_t have, want;
	void *cpu;
	int rc;

	memset(out, 0, sizeof(*out));
	if (w == 0u || h == 0u || h > CONFIG_YAKOGL_MALI_WINDOW_BYTES / 4u / w) {
		return -EINVAL;
	}
	rc = osal_zephyr_mali_window_mem(&phys, &cpu, &have);
	if (rc != 0) {
		return rc;
	}
	want = ROUND_UP((size_t)w * h * 4u, PAGE);
	if (want > have - s_given) {
		return -ENOMEM;
	}
	if (s_state == DISP_OFF) {
		/* a failure is board_show()'s to say: the run may go on without */
		s_state = display_up() == 0 ? DISP_UP : DISP_FAILED;
		orangepi_zero2w_alive();
	}
	*out = (struct board_window){
		.phys = phys + s_given,
		.cpu = (uint8_t *)cpu + s_given,
		.w = w,
		.h = h,
		.stride = w * 4u,
		.format = GLES_NATIVE_FORMAT_RGBA8888,
	};
	s_given += want;
	printk("board: window %ux%u at 0x%lx, %zu KiB of the window memory left\n", w, h,
	       (unsigned long)out->phys, (have - s_given) / 1024u);
	return 0;
}

/* Until the window is on the screen: at most FLIP_TIMEOUT_US. */
static int flip(bool whole, struct yd_h618_disp_blanking *b)
{
	const uint64_t t0 = now_us();
	int rc = yd_h618_disp_flip_wait(&s_disp, t0, b);

	while (rc == 0) {
		unsigned int key = irq_lock();
		const uint64_t t = now_us();

		rc = yd_h618_disp_flip(&s_disp, t, whole, b);
		irq_unlock(key);
		if (rc != -EAGAIN) {
			return rc;
		}
		rc = t - t0 < FLIP_TIMEOUT_US ? 0 : -EIO;
	}
	return rc;
}

/* One line in CONFIG_YAKOGL_BOARD_ORANGEPI_ZERO2W_PACE_S, never one a frame: the
 * log's zone is finite (noua). */
static void pace(uint64_t enter, const struct yd_h618_disp_blanking *b)
{
	const uint64_t t = now_us();

	if (s_pace.shown_us == 0u) {
		printk("board: the first frame is on the screen at %lld ms, written at line %u\n",
		       (long long)k_uptime_get(), b->line);
		s_pace.since_us = t;
		s_pace.first_line = UINT32_MAX;
		s_pace.shown_us = t;
		return;
	}
	s_pace.worst_us = MAX(s_pace.worst_us, (uint32_t)(t - s_pace.shown_us));
	s_pace.worst_work_us = MAX(s_pace.worst_work_us, (uint32_t)(enter - s_pace.shown_us));
	s_pace.first_line = MIN(s_pace.first_line, b->line);
	s_pace.last_line = MAX(s_pace.last_line, b->line);
	s_pace.late += b->late;
	s_pace.frames++;
	s_pace.shown_us = t;
	s_pace.total++;
	s_pace.total_late += b->late;
	s_pace.total_worst_us = MAX(s_pace.total_worst_us, s_pace.worst_us);
	if (t - s_pace.since_us < CONFIG_YAKOGL_BOARD_ORANGEPI_ZERO2W_PACE_S * (uint64_t)USEC_PER_SEC) {
		return;
	}
	printk("board: %lld s: %u frames, worst %u us, work %u us, lines %u-%u, late %u\n",
	       (long long)(k_uptime_get() / MSEC_PER_SEC), s_pace.frames, s_pace.worst_us,
	       s_pace.worst_work_us, s_pace.first_line, s_pace.last_line, s_pace.late);
	s_pace.frames = 0;
	s_pace.late = 0;
	s_pace.worst_us = 0;
	s_pace.worst_work_us = 0;
	s_pace.first_line = UINT32_MAX;
	s_pace.last_line = 0;
	s_pace.since_us = t;
}

int board_show(const struct board_window *win)
{
	const struct yd_h618_disp was = s_disp;
	const uint64_t enter = now_us();
	struct yd_h618_disp_blanking b = {0};
	bool whole;
	int rc;

	board_first_frame();
	orangepi_zero2w_alive();
	if (s_state != DISP_UP) {
		return -ENODEV;
	}
	switch (win->format & ~GLES_NATIVE_WINDOW_PIPELINED) {
	case GLES_NATIVE_FORMAT_RGBA8888:
		s_disp.format = YD_H618_DISP_XBGR8888;
		break;
	case GLES_NATIVE_FORMAT_XRGB8888:
		s_disp.format = YD_H618_DISP_XRGB8888;
		break;
	default:
		return -ENOTSUP;
	}
	s_disp.show = YD_H618_DISP_WINDOW;
	s_disp.fb_pa = (uint32_t)win->phys;
	s_disp.width = win->w;
	s_disp.height = win->h;
	s_disp.pitch = win->stride;
	whole = was.show != s_disp.show || was.width != s_disp.width ||
		was.height != s_disp.height || was.pitch != s_disp.pitch ||
		was.format != s_disp.format;
	rc = flip(whole, &b);
	if (rc != 0) {
		/* what is on the screen is what was */
		s_disp = was;
		return rc == -EINVAL ? -ENOTSUP : rc;
	}
	pace(enter, &b);
	return 0;
}

void board_alive_hook(void)
{
	orangepi_zero2w_alive();
}

void board_progress_hook(uint32_t where)
{
	noua_step((uint8_t)where);
	orangepi_zero2w_alive();
}

int board_selector(void)
{
	return -1;
}

void board_sink_store(const uint32_t w[4])
{
	ARG_UNUSED(w); /* the console's line is the sink */
}

void board_finish_record(bool pass)
{
	const bool screen = s_state == DISP_UP && s_pace.shown_us != 0u;

	osal_mali_diag_print();
	printk("board: %u frames after the first, the worst %u us, %u blankings missed by a "
	       "late look%s\n",
	       s_pace.total, s_pace.total_worst_us, s_pace.total_late,
	       screen ? "" : "; NOTHING ON THE SCREEN");
	noua_verdict(pass && screen ? NOUA_VERDICT_PASS : NOUA_VERDICT_FAIL);
}

FUNC_NORETURN void board_reset(void)
{
	orangepi_zero2w_end("the run is over");
}
