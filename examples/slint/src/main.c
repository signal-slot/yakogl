/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * slint: the one Slint sample, the same source on the Raspberry Pi 4 (V3D),
 * the Verdin AM62P (PowerVR) and the Verdin iMX8M Plus (GC7000)
 * (driver/docs/one-method.md, section 5, step 1). The board is chosen by
 * the Zephyr board only; everything that differs per board is behind
 * yakogl_board.h.
 *
 * This file is the thin part: the window from the board layer, EGL/GL
 * through YakoGL, the swaps, the screen and the records. The frames, the
 * vehicle and the check are Rust (rust/src/lib.rs, check/src/lib.rs):
 *
 *   board_window(1024, 600 + guard rows)  sentinel window, guard rows
 *   EGL up (RGBA8888 + stencil, ES 2)     the window's 1024x600 only
 *   slint_sample_first_frame()            demo_vehicle at t = 0, 2 frames
 *   eglSwapBuffers, board_show()
 *   slint_sample_check()                  the one check (5 points at
 *                                         tolerance 1, sentinel, alpha,
 *                                         guard rows, glReadPixels)
 *   CONFIG_YAKOGL_BOARD_ANIMATE_S of demo_vehicle frames, each shown
 *   board_result(FINGERPRINT), board_result_tag(PROBES)
 *   board_finish()
 *
 * The records are stored after the animation, not after the check: a run
 * that dies in the animation must not leave a PASS as its last record, and
 * board_progress() is dropped once a result was stored. PROBES is stored
 * last because the last record of a run is its verdict; FINGERPRINT is a
 * fingerprint, not a verdict. PROBES' status is the whole run's (the check
 * and the animation).
 */
#include <zephyr/kernel.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/sys_heap.h>
#include <errno.h>
#include <stdint.h>
#include <string.h>

#include <EGL/egl.h>
#include <GLES2/gl2.h>
#if defined(CONFIG_YAKOGL_BOARD_IMX8MP_ROUTE3) && CONFIG_SLINT_WINDOW_BUFFERS == 2
#include <GLES3/gl3.h> /* glFenceSync, glClientWaitSync */
/*
 * Route 3 with two windows overlaps the CPU and the GPU: frame N + 1 is
 * recorded while the GPU draws N. The order, per frame k (animate()):
 *   record k into its window (CPU only: the GPU writes a window only when
 *     the swap submits it; YakoGL's GC backend submits a frame early only
 *     on a new render target, a full stream or arena);
 *   wait for k - 1's fence (glClientWaitSync, which submits nothing,
 *     gc_wait_kick); publish k - 1; wait until the M7 has it on the panel,
 *     so k's window, which held k - 2, is free (board_route3_wait_shown);
 *   swap k (GLES_NATIVE_WINDOW_PIPELINED: submits, waits only for k - 1).
 * Before: record, swap waiting for the GPU, publish, wait for the panel, in
 * series -- 35 ms a frame on 2026-11-04 (draw 8.5, GPU 11, panel 14).
 */
#define R3_PIPELINE 1
#else
#define R3_PIPELINE 0
#endif
#ifdef CONFIG_SLINT_PIPELINE
#include <GLES3/gl3.h> /* glFenceSync, glClientWaitSync */
/*
 * The screen flips to a window by address (SLINT_PIPELINE): per frame k,
 *   record k into its window; swap k, which submits it behind k - 1 and
 *   returns; wait for k - 1's fence; show k - 1, which waits for the blanking.
 * So the GPU draws k - 1 and k while the CPU waits and records k + 1. A frame
 * is shown only after its fence, one frame later than without.
 * Four windows: k + 1 is recorded once k - 1 is shown, into the window of
 * k - 3, which k - 2 replaced on the screen a period earlier. With three it
 * would be k - 2's, just replaced, and a display that takes an address only at
 * its next frame would still read it.
 */
#define PIPELINE 1
BUILD_ASSERT(CONFIG_SLINT_WINDOW_BUFFERS == 4, "recorded, on the GPU, on the screen, just off it");
#else
#define PIPELINE 0
#endif

#include <yakogl_board.h>
#include <yakogl_record.h>
#ifdef CONFIG_SLINT_FRAME_PROFILE
#include "frame_profile.h"
#endif
#ifdef CONFIG_SLINT_SOAK
#include "soak.h"
#endif
#ifdef CONFIG_YAKOGL_BOARD_IMX8MP_ROUTE3
/* Route 3 on the Verdin iMX8MP direct image: the M7 shows the frames
 * and publishes the vehicle state (docs/notes/imx8mp-direct-boot.md) */
#include <board_imx8mp_route3.h>
#endif

/* The window (Kconfig SLINT_WINDOW_*): the AM62P's 1024x600 by default,
 * which the other panels also fit; a board sets its panel's size in its conf. */
#define WIN_W CONFIG_SLINT_WINDOW_WIDTH
#define WIN_H CONFIG_SLINT_WINDOW_HEIGHT
/* check/src/lib.rs: GUARD_ROWS, SENTINEL */
#define GUARD_ROWS 8u
#define SENTINEL   0x00000001u
/* The guard rows as they were before the first frame: read, never painted
 * (in a view they are on the screen, CONFIG_YAKOGL_BOARD_SCANOUT_VIEW). */
static uint32_t s_guard_before[GUARD_ROWS * WIN_W];

/* The first frame is checked at the design size only (first_frame_and_check). */
#define FRAME_CHECKED (WIN_W == 1024u && WIN_H == 600u)

/* Where a run that died stopped (kind PROGRESS, YK_RECORD_WHERE_STAGE | n). */
enum stage {
	STAGE_WINDOW = 1,
	STAGE_EGL,
	STAGE_FIRST_FRAME,
	STAGE_SWAPPED,
	STAGE_CHECKED,
	STAGE_ANIMATING,
	STAGE_ANIMATED,
	STAGE_BUILT,    /* route 3: the component built, the car at rest set */
	STAGE_RENDERED, /* route 3: frame 1 rendered (the GPU may still run) */
};

/* ---- what the Rust archive needs from C ---------------------------------- */

/* The UI heap (Slint, femtovg, the glyph textures): gl_slint's 48 MiB, a
 * sys_heap over a static arena. */
#define UI_HEAP_BYTES (48u * 1024u * 1024u)
static uint8_t s_ui_heap_mem[UI_HEAP_BYTES] __noinit __aligned(64);
static struct sys_heap s_ui_heap;

void *slint_heap_alloc(size_t alignment, size_t size)
{
	return sys_heap_aligned_alloc(&s_ui_heap, alignment, size);
}

void slint_heap_free(void *ptr)
{
	sys_heap_free(&s_ui_heap, ptr);
}

/* rust/src/lib.rs */
typedef const void *(*slint_get_proc_fn)(const char *name);
struct slint_sample_result {
	uint32_t status; /* YK_RECORD_STATUS_PASS / _FAIL */
	uint32_t probes[3];
	uint32_t fingerprint[3];
};
BUILD_ASSERT(sizeof(struct slint_sample_result) == 28, "rust/src/lib.rs SampleResult");
const char *slint_sample_build_inputs(void);
int slint_sample_first_frame(slint_get_proc_fn get_proc, uint32_t w, uint32_t h);
int slint_sample_route3_build(slint_get_proc_fn get_proc, uint32_t w, uint32_t h);
int slint_sample_route3_render(slint_get_proc_fn get_proc, uint32_t w, uint32_t h);
int slint_sample_animate_frame(slint_get_proc_fn get_proc, uint32_t w, uint32_t h, uint32_t t_ms,
			       uint32_t frame);
int slint_sample_check(const uint32_t *cpu, uint32_t w, uint32_t h, uint32_t stride, uint32_t guard_rows,
		       const uint32_t *guard_before, uint32_t format, struct slint_sample_result *out);
#ifdef CONFIG_YAKOGL_BOARD_IMX8MP_ROUTE3
void slint_sample_route3(bool on);
int slint_sample_animate_frame_m7(slint_get_proc_fn get_proc, uint32_t w, uint32_t h, uint32_t t_ms,
				  uint32_t frame, const struct cluster_vehicle_state *v);

/* The frame's vehicle in route 3: the M7's newest (the last one read when a
 * read races its write; zeros before its first), or NULL for the demo drive
 * when the M7 is absent (the picture then moves without the safe core's
 * elements, which is how the panel says the M7 did not come up). */
static const struct cluster_vehicle_state *route3_vehicle(void)
{
	static struct cluster_vehicle_state last;
	static bool have;
	struct cluster_vehicle_state v;
	int64_t t0 = k_uptime_get();

	/* Until the M7's first publish, wait for it (bounded by the time the
	 * board layer gives the M7 to come up): a frame drawn from no data
	 * would put zeros under the M7's own values for a frame or two
	 * (2026-10-22, the first frames wrong). */
	while (!have && board_route3_state() != BOARD_ROUTE3_ABSENT &&
	       k_uptime_get() - t0 < CONFIG_YAKOGL_BOARD_IMX8MP_ROUTE3_M7_WAIT_MS) {
		if (board_route3_vehicle(&v)) {
			last = v;
			have = true;
			printk("slint: route 3: the M7's vehicle state after %lld ms\n",
			       (long long)(k_uptime_get() - t0));
			break;
		}
		board_watchdog_feed();
		k_sleep(K_MSEC(1));
	}
	if (board_route3_state() == BOARD_ROUTE3_ABSENT)
		return NULL;
	if (board_route3_vehicle(&v)) {
		last = v;
		have = true;
	}
	return &last;
}
#endif

/*
 * The first frame links every program of the renderer in one call into the
 * Rust archive. Where the compiler runs at the link (the Mali-G31), that is
 * longer than a watchdog period of 16 s; a link that returned is progress, and
 * one that hangs is still the watchdog's.
 */
static void GL_APIENTRY link_program(GLuint program)
{
	glLinkProgram(program);
	board_watchdog_feed();
}

static const void *get_proc(const char *name)
{
	if (strcmp(name, "glLinkProgram") == 0)
		return (const void *)link_program;
	return (const void *)eglGetProcAddress(name);
}

/* ---- the run ------------------------------------------------------------- */

/* The windows (Kconfig SLINT_WINDOW_BUFFERS): one on a board whose board
 * layer copies or pans; two or three where the screen flips to a window by
 * address and in place (the i.MX8MP at the panel's size), so that the frame
 * being drawn is never the one scanned. s_win and s_surf are the current
 * ones; next_window() advances before each animated frame. */
#define WINDOWS CONFIG_SLINT_WINDOW_BUFFERS
static struct board_window s_wins[WINDOWS];
static EGLSurface s_surfs[WINDOWS];
static unsigned int s_cur;
static struct board_window s_win; /* the window as EGL and the screen see it */
static EGLDisplay s_dpy;
static EGLSurface s_surf;
static EGLContext s_ctx;
static struct slint_sample_result s_result;
static bool s_checked;

/* Each EGL call is checked on its own: eglGetError reports the LAST call. */
static int egl_fail(const char *call)
{
	printk("slint: %s failed: EGL error 0x%x\n", call, eglGetError());
	return -EIO;
}

static int egl_up(void)
{
	/* EGL_SINGLE_BUFFER: this sample shows the window itself (board_show
	 * after the swap) and reads it back as memory, so the window is
	 * rendered in place and complete at every swap; the default,
	 * EGL_BACK_BUFFER, would have EGL show its own buffers (gles_osal.h,
	 * present). */
	static const EGLint single_buffer[] = { EGL_RENDER_BUFFER, EGL_SINGLE_BUFFER, EGL_NONE };
	/* femtovg fills concave paths and strokes through the stencil */
	static const EGLint cfg_attribs[] = {
		EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8,
		EGL_STENCIL_SIZE, 8, EGL_SURFACE_TYPE, EGL_WINDOW_BIT,
		EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_NONE,
	};
	static const EGLint ctx_attribs[] = { EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE };
	static struct gles_native_window nw[WINDOWS];
	EGLConfig cfg;
	EGLint n = 0;

	for (unsigned int i = 0; i < WINDOWS; i++) {
		nw[i] = (struct gles_native_window){
			.phys = s_wins[i].phys, .width = s_wins[i].w, .height = s_wins[i].h,
			.stride_bytes = s_wins[i].stride, .format = s_wins[i].format,
		};
#if R3_PIPELINE || PIPELINE
		nw[i].format |= GLES_NATIVE_WINDOW_PIPELINED;
#endif
	}
	/* every board: the Pi 4 board layer gives the V3D OSAL its clock
	 * switch through the OSAL's default-platform hook (db659a88) */
	s_dpy = eglGetDisplay(EGL_DEFAULT_DISPLAY);
	if (!eglInitialize(s_dpy, NULL, NULL))
		return egl_fail("eglInitialize");
	if (!eglChooseConfig(s_dpy, cfg_attribs, &cfg, 1, &n))
		return egl_fail("eglChooseConfig");
	if (n != 1) {
		printk("slint: eglChooseConfig: %d configs for RGBA8888 + stencil 8\n", n);
		return -ENOENT;
	}
	for (unsigned int i = 0; i < WINDOWS; i++) {
		s_surfs[i] = eglCreateWindowSurface(s_dpy, cfg, &nw[i], single_buffer);
		if (s_surfs[i] == EGL_NO_SURFACE)
			return egl_fail("eglCreateWindowSurface");
	}
	s_surf = s_surfs[0];
	s_ctx = eglCreateContext(s_dpy, cfg, EGL_NO_CONTEXT, ctx_attribs);
	if (s_ctx == EGL_NO_CONTEXT)
		return egl_fail("eglCreateContext");
	if (!eglMakeCurrent(s_dpy, s_surf, s_surf, s_ctx))
		return egl_fail("eglMakeCurrent");
	printk("slint: GL_RENDERER %s, GL_VERSION %s\n", (const char *)glGetString(GL_RENDERER),
	       (const char *)glGetString(GL_VERSION));
	return 0;
}

/* eglSwapBuffers submits the frame and waits for it (a pipelined window's
 * swap only submits it); a GL error during the
 * frame is a failure (a refused draw logs its reason). */
static int swap(void)
{
	if (!eglSwapBuffers(s_dpy, s_surf))
		return egl_fail("eglSwapBuffers");
	GLenum err = glGetError();
	if (err != GL_NO_ERROR) {
		printk("slint: GL error 0x%x during the frame\n", err);
		return -EIO;
	}
	return 0;
}

static int window_one(unsigned int i);

static int window(void)
{
	for (unsigned int i = 0; i < WINDOWS; i++) {
		int ret = window_one(i);

		if (ret)
			return ret;
	}
	s_cur = 0;
	s_win = s_wins[0];
	return 0;
}

/* The next window, before an animated frame: the GPU draws into it while
 * the screen still scans the one shown last (one window: a no-op). */
static int next_window(void)
{
	if (WINDOWS == 1)
		return 0;
	s_cur = (s_cur + 1) % WINDOWS;
	s_win = s_wins[s_cur];
	s_surf = s_surfs[s_cur];
	if (!eglMakeCurrent(s_dpy, s_surf, s_surf, s_ctx))
		return egl_fail("eglMakeCurrent (next window)");
	return 0;
}

static int window_one(unsigned int i)
{
	struct board_window full;
	int ret = board_window(WIN_W, WIN_H + GUARD_ROWS, &full);

	if (ret) {
		printk("slint: board_window(%u, %u) = %d\n", WIN_W, WIN_H + GUARD_ROWS, ret);
		return ret;
	}
	/* w * 4, or the scan-out buffer's pitch when the window is a view into
	 * it (CONFIG_YAKOGL_BOARD_SCANOUT_VIEW): handed to EGL as is */
	if (full.stride < WIN_W * 4u || full.stride % 4u != 0u) {
		printk("slint: board_window gave stride %u, not whole pixels of at least %u\n", full.stride,
		       WIN_W * 4u);
		return -EINVAL;
	}
	/* The window's rows start with the sentinel (near black, alpha 0:
	 * nothing a user sees in a view), WIN_W pixels a row at the stride; the
	 * guard rows after them are read into s_guard_before and never
	 * written, and a view's padding is the screen's and never touched.
	 * The snapshot is taken here: after board_window() returned, which is
	 * after every write the board layer makes to that memory (the i.MX8MP
	 * view's zeroing and the Pi 4 view's console move happen inside it; the
	 * AM62P and the copy paths write nothing there), and before egl_up()
	 * and the first GL frame. A console printk after this point goes beside
	 * the window on the Pi 4 view, never into these rows.
	 * Through the CPU's view (Normal non-cacheable on every board,
	 * yakogl_board.h: no cache maintenance).
	 * Only for the check, which runs at the design size alone (below):
	 * elsewhere the two 1280x800 windows' fill through that view was
	 * 10 ms on the way to the Verdin iMX8MP's first picture (2026-10-29,
	 * route-3 timeline), for nothing. */
	for (uint32_t y = 0; FRAME_CHECKED && y < WIN_H + GUARD_ROWS; y++) {
		uint32_t *row = (uint32_t *)((uint8_t *)full.cpu + (size_t)y * full.stride);

		if (y < WIN_H) {
			for (uint32_t x = 0; x < WIN_W; x++)
				row[x] = SENTINEL;
		} else if (i == 0) {
			/* the guard rows of the checked window (the first frame's) */
			memcpy(&s_guard_before[(y - WIN_H) * WIN_W], row, WIN_W * 4u);
		}
	}
	s_wins[i] = full;
	s_wins[i].h = WIN_H; /* EGL and the screen get the window, not the guard rows */
	printk("slint: window %u: %ux%u at phys 0x%lx, stride %u, format 0x%x, %u guard rows\n", i,
	       s_wins[i].w, s_wins[i].h, (unsigned long)s_wins[i].phys, s_wins[i].stride,
	       s_wins[i].format, GUARD_ROWS);
	return 0;
}

static void show(const struct board_window *win)
{
	static bool reported;
	int ret = board_show(win);

	/* the check reads the window, not the screen: go on, say it once */
	if (ret && !reported) {
		printk("slint: board_show = %d (the window is not on the screen)\n", ret);
		reported = true;
	}
}

/* CONFIG_SLINT_CLEAR_FIRST: a frame starts from a clear, so that a tile GPU
 * does not load the window's last picture, which the UI then covers whole. */
static void clear_first(void)
{
	if (IS_ENABLED(CONFIG_SLINT_CLEAR_FIRST)) {
		glClearColor(0.0f, 0.0f, 0.0f, 1.0f);
		glClear(GL_COLOR_BUFFER_BIT);
	}
}

#if PIPELINE
/* The frame submitted last: its window and its fence. */
static struct {
	struct board_window win;
	GLsync fence; /* NULL: none */
} s_sent;

/* The frame of s_sent, when there is one: waited for, then shown. `*waited`:
 * between the two. A frame the GPU lost is not shown. */
static void show_sent(uint32_t *waited)
{
	const GLsync fence = s_sent.fence;

	if (fence == NULL)
		return;
	s_sent.fence = NULL;
	const GLenum r = glClientWaitSync(fence, 0, GL_TIMEOUT_IGNORED);

	glDeleteSync(fence);
	*waited = k_cycle_get_32();
	if (r == GL_WAIT_FAILED)
		printk("slint: a frame was lost and is not shown\n");
	else
		show(&s_sent.win);
}
#endif

static int first_frame_and_check(void)
{
	int ret;

	board_progress(YK_RECORD_WHERE_STAGE | STAGE_FIRST_FRAME);
#ifdef CONFIG_YAKOGL_BOARD_IMX8MP_ROUTE3
	/* One draw: no check here, and this frame is the panel's first. */
	ret = slint_sample_route3_build(get_proc, WIN_W, WIN_H);
	if (ret)
		return ret;
	board_progress(YK_RECORD_WHERE_STAGE | STAGE_BUILT);
	ret = slint_sample_route3_render(get_proc, WIN_W, WIN_H);
	if (ret)
		return ret;
	board_progress(YK_RECORD_WHERE_STAGE | STAGE_RENDERED);
#else
	clear_first();
	ret = slint_sample_first_frame(get_proc, WIN_W, WIN_H);
	if (ret)
		return ret;
#endif
	ret = swap();
	if (ret)
		return ret;
#if R3_PIPELINE || PIPELINE
	glFinish(); /* a pipelined swap returns with the frame still drawing */
#endif
	board_progress(YK_RECORD_WHERE_STAGE | STAGE_SWAPPED);
	show(&s_win);
	/* The check's reference points (check/src/lib.rs REFERENCE) are pixel
	 * positions and colours of the 1024x600 design, and the check reads
	 * the whole window back through the CPU: on another window size the
	 * points land elsewhere, so the verdict would be about the wrong
	 * pixels, and the read-back of a 1280x800 window in non-cacheable
	 * memory held the picture still for about two seconds on the Verdin
	 * iMX8MP (2026-10-22). So the check runs only at the design size;
	 * elsewhere the frame is shown and the run goes on unchecked. */
	if (FRAME_CHECKED) {
		ret = slint_sample_check(s_win.cpu, WIN_W, WIN_H, s_win.stride / 4u, GUARD_ROWS,
					 s_guard_before, s_win.format, &s_result);
		s_checked = ret >= 0;
	} else {
		printk("slint: first-frame check skipped: the reference points are the 1024x600 "
		       "design's, this window is %ux%u\n", WIN_W, WIN_H);
		s_checked = false;
		ret = 0;
	}
	board_progress(YK_RECORD_WHERE_STAGE | STAGE_CHECKED);
	return ret;
}

/* One "slint-frame: frames=N ms_per_frame=X.XX" line per FPS_WINDOW frames and
 * a final one for the rest. The time is k_uptime across the window's frames,
 * so it counts the whole frame (draw, swap, show); the first frame (the
 * checked one) is outside it. Integer math: printk has no floats. */
#define FPS_WINDOW 120u

static void fps_line(uint32_t frames, int64_t ms)
{
	if (!frames)
		return;
	uint32_t centi = (uint32_t)((ms * 100 + frames / 2) / frames);

	printk("slint-frame: frames=%u ms_per_frame=%u.%02u\n", frames, centi / 100u, centi % 100u);
}

#ifdef CONFIG_SLINT_FRAME_REPORT
/*
 * Where a frame's time goes, per FPS_WINDOW frames, on the timeline UART
 * (CONFIG_SLINT_FRAME_REPORT, a measurement; without it nothing below is
 * built, timed or printed):
 *   A53F frames <n> ms <window> draw <avg>/<max> swap <avg>/<max>
 *        show <avg>/<max> (us)
 * draw: Slint's update and the GL calls (the CPU); swap: eglSwapBuffers,
 * which submits and waits for the GPU; show: board_show, which publishes the
 * frame and waits until the M7 has it on the panel.
 */
#define PHASE_REPORT 1
/* YakoGL's own counters (src/osal/osal_internal.h, driver/src/vivante/
 * gc_render.h): the CPU time inside glDraw* by step, and the GPU's. */
#define OSAL_DRAW_STEPS 12u
bool osal_draw_stats(uint64_t ns[OSAL_DRAW_STEPS], uint32_t *untimed);
void osal_gc_gpu_stats(uint64_t *submit_us, uint64_t *gpu_busy_us, uint32_t *kicks);
struct gc_render_perf {
	uint64_t gpu_busy_ns;
	uint64_t wait_ns;
	uint32_t kicks_done;
	uint32_t waits;
	uint32_t wait_sleeps;
	uint32_t hi_total_cycles;
	uint32_t hi_idle_cycles;
	uint32_t hi_read_bytes8;
	uint32_t hi_write_bytes8;
	uint32_t mc_pe;
	uint32_t mc_sh;
	uint32_t mc_ra;
};
void gc_render_perf(struct gc_render_perf *out);
int yakogl_gl_timing_row(int i, const char **name, uint32_t *calls, uint64_t *us);
void slint_sample_phase_ticks(uint64_t *out);
#define GLT_ROWS 128
static uint32_t glt_calls_prev[GLT_ROWS];
static uint64_t glt_us_prev[GLT_ROWS];
static uint64_t glt_total_prev;

/* A third line: every GL entry point's CPU time (gl/timing.rs), the total
 * and the five largest, us and calls per frame; and the Rust side's phases. */
static int glcalls_line(uint32_t frames, char *b, size_t bsz)
{
	static uint64_t us[GLT_ROWS];
	static uint32_t calls[GLT_ROWS];
	static const char *name[GLT_ROWS];
	uint64_t tot = 0, ph[3] = {0};
	int n;

	memset(name, 0, sizeof(name));

	for (int i = 0; i < GLT_ROWS; i++) {
		uint32_t c = 0;
		uint64_t u = 0;

		if (yakogl_gl_timing_row(i, &name[i], &c, &u) != 0)
			break;
		calls[i] = c - glt_calls_prev[i];
		us[i] = u - glt_us_prev[i];
		glt_calls_prev[i] = c;
		glt_us_prev[i] = u;
	}
	(void)yakogl_gl_timing_row(-1, NULL, NULL, &tot);
	slint_sample_phase_ticks(ph);
	n = snprintk(b, bsz, "A53G gl_us %llu | rust set %llu timers %llu render %llu |",
		     (tot - glt_total_prev) / frames, ph[0] / 8u / frames, ph[1] / 8u / frames,
		     ph[2] / 8u / frames);
	glt_total_prev = tot;
	for (int k = 0; k < 6; k++) {
		int best = -1;

		for (int i = 0; i < GLT_ROWS; i++) {
			if (name[i] != NULL && (best < 0 || us[i] > us[best]))
				best = i;
		}
		if (best < 0 || us[best] == 0)
			break;
		n += snprintk(b + n, bsz - n, " %s %llu/%u", name[best], us[best] / frames,
			      calls[best] / frames);
		us[best] = 0;
	}
	n += snprintk(b + n, bsz - n, "\n");
	return n;
}
static const char *const step_names[OSAL_DRAW_STEPS] = {
	"prog", "unif", "attr", "tex", "state", "berest", "beds", "betex", "beframe",
	"beunif", "bevtx", "beemit"};
static uint64_t st_prev[OSAL_DRAW_STEPS];
static struct gc_render_perf gp_prev;
static bool gp_have;

/* A second line: the draw steps (us per frame, the four largest and the
 * sum), the GPU's busy share from its own cycle counters, kicks per frame
 * and bytes per frame. */
static void yakogl_line(uint32_t frames, char *b, size_t bsz)
{
	uint64_t ns[OSAL_DRAW_STEPS] = {0};
	uint32_t untimed = 0;
	struct gc_render_perf p;
	uint64_t d[OSAL_DRAW_STEPS], sum = 0;
	int n;

	(void)osal_draw_stats(ns, &untimed);
	gc_render_perf(&p);
	for (unsigned int i = 0; i < OSAL_DRAW_STEPS; i++) {
		d[i] = ns[i] - st_prev[i];
		st_prev[i] = ns[i];
		sum += d[i];
	}
	n = snprintk(b, bsz, "A53Y glsteps_us %llu:", sum / 1000u / frames);
	for (unsigned int k = 0; k < 5u; k++) {
		unsigned int best = 0;

		for (unsigned int i = 1; i < OSAL_DRAW_STEPS; i++) {
			if (d[i] > d[best])
				best = i;
		}
		n += snprintk(b + n, bsz - n, " %s %llu", step_names[best],
			      d[best] / 1000u / frames);
		d[best] = 0;
	}
	if (gp_have) {
		const uint32_t tot = p.hi_total_cycles - gp_prev.hi_total_cycles;
		const uint32_t idle = p.hi_idle_cycles - gp_prev.hi_idle_cycles;

		n += snprintk(b + n, bsz - n,
			      " | gpu busy %u%% cyc/f %u kicks/f %u.%02u rd_kb/f %u wr_kb/f %u",
			      tot ? (uint32_t)((uint64_t)(tot - idle) * 100u / tot) : 0u,
			      (tot - idle) / frames,
			      (p.kicks_done - gp_prev.kicks_done) / frames,
			      ((p.kicks_done - gp_prev.kicks_done) * 100u / frames) % 100u,
			      (p.hi_read_bytes8 - gp_prev.hi_read_bytes8) / 128u / frames,
			      (p.hi_write_bytes8 - gp_prev.hi_write_bytes8) / 128u / frames);
	}
	snprintk(b + n, bsz - n, "\n");
	gp_prev = p;
	gp_have = true;
}

struct phase {
	uint64_t sum;
	uint32_t max;
};
static struct phase ph_draw, ph_swap, ph_show, ph_gpu;

static void phase_add(struct phase *p, uint32_t c0, uint32_t c1)
{
	uint32_t us = (uint32_t)k_cyc_to_us_floor64(c1 - c0);

	p->sum += us;
	p->max = MAX(p->max, us);
}

static void phase_line(uint32_t frames, int64_t ms)
{
	char b[600];
	int n;

	if (!frames)
		return;
	n = snprintk(b, sizeof(b),
		 "A53F frames %u ms %lld draw %llu/%u gpu %llu/%u show %llu/%u swap %llu/%u\n",
		 frames, (long long)ms, ph_draw.sum / frames, ph_draw.max, ph_gpu.sum / frames,
		 ph_gpu.max, ph_show.sum / frames, ph_show.max, ph_swap.sum / frames, ph_swap.max);
	n += glcalls_line(frames, b + n, sizeof(b) - n);
	yakogl_line(frames, b + n, sizeof(b) - n);
	board_route3_report_line(b);
	ph_draw = (struct phase){0};
	ph_swap = (struct phase){0};
	ph_show = (struct phase){0};
	ph_gpu = (struct phase){0};
}
#else
#define PHASE_REPORT 0
#endif

static int animate(void)
{
	const int64_t bound_ms = (int64_t)CONFIG_YAKOGL_BOARD_ANIMATE_S * 1000;
	int64_t t0 = k_uptime_get(), now;
	uint32_t frame = 1, win_frames = 0;
	int64_t win_t0 = t0;
	int ret = 0;
#if R3_PIPELINE
	GLsync prev_fence = NULL;
	struct board_window prev_win;
	bool have_prev = false;

	board_route3_defer_wait(true);
#endif

	board_progress(YK_RECORD_WHERE_STAGE | STAGE_ANIMATING);
#ifdef CONFIG_SLINT_FRAME_PROFILE
	frame_profile_start(s_win.cpu);
#endif
#ifdef CONFIG_SLINT_SOAK
	soak_start(&s_ui_heap);
#endif
	while ((now = k_uptime_get() - t0) < bound_ms || IS_ENABLED(CONFIG_SLINT_ANIMATE_FOREVER)) {
		ret = next_window();
		uint32_t c0 = k_cycle_get_32();
#ifdef CONFIG_YAKOGL_BOARD_IMX8MP_ROUTE3
		if (ret == 0)
			ret = slint_sample_animate_frame_m7(get_proc, WIN_W, WIN_H, (uint32_t)now, frame,
							    route3_vehicle());
#else
		if (ret == 0) {
			clear_first();
			ret = slint_sample_animate_frame(get_proc, WIN_W, WIN_H, (uint32_t)now, frame);
		}
#endif
		uint32_t c1 = k_cycle_get_32();
#if R3_PIPELINE
		/* the frame before: finished, published, on the panel */
		uint32_t cg = c1, cs = c1;

		if (ret == 0 && have_prev) {
			if (glClientWaitSync(prev_fence, 0, GL_TIMEOUT_IGNORED) == GL_WAIT_FAILED) {
				printk("slint: glClientWaitSync failed\n");
			}
			glDeleteSync(prev_fence);
			have_prev = false;
			cg = k_cycle_get_32();
			ret = board_show(&prev_win);
			if (ret == 0)
				ret = board_route3_wait_shown();
			if (ret) {
				printk("slint: route 3 show = %d\n", ret);
				ret = 0; /* as show() does: say it, go on */
			}
			cs = k_cycle_get_32();
		}
		if (ret == 0)
			ret = swap();
		uint32_t c3 = k_cycle_get_32();
		if (ret)
			break;
		prev_fence = glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0);
		prev_win = s_win;
		have_prev = prev_fence != NULL;
#if PHASE_REPORT
		phase_add(&ph_draw, c0, c1);
		phase_add(&ph_gpu, c1, cg);
		phase_add(&ph_show, cg, cs);
		phase_add(&ph_swap, cs, c3);
#endif
#else
		if (ret == 0)
			ret = swap();
		uint32_t c2 = k_cycle_get_32();
		if (ret)
			break;
		uint32_t cw = c2; /* the wait's end */
#if PIPELINE
		const GLsync fence = glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0);

		show_sent(&cw);
		s_sent.win = s_win;
		s_sent.fence = fence;
#else
		show(&s_win);
#endif
		uint32_t c3 = k_cycle_get_32();
#endif
#if PHASE_REPORT && !R3_PIPELINE
		phase_add(&ph_draw, c0, c1);
		phase_add(&ph_swap, c1, c2);
		phase_add(&ph_show, c2, c3);
		ARG_UNUSED(cw);
#elif defined(CONFIG_SLINT_FRAME_PROFILE)
		frame_profile_frame(c0, c1, c2, cw, c3);
#elif !PHASE_REPORT
		ARG_UNUSED(c0);
		ARG_UNUSED(c1);
		ARG_UNUSED(c3);
#if R3_PIPELINE
		ARG_UNUSED(cg);
		ARG_UNUSED(cs);
#else
		ARG_UNUSED(c2);
		ARG_UNUSED(cw);
#endif
#endif
		board_watchdog_feed();
#ifdef CONFIG_SLINT_SOAK
		soak_frame(frame);
#endif
		frame++;
		if (++win_frames == FPS_WINDOW) {
			int64_t t = k_uptime_get();

			if (!IS_ENABLED(CONFIG_SLINT_SOAK)) {
				fps_line(win_frames, t - win_t0);
			}
#if PHASE_REPORT
			phase_line(win_frames, t - win_t0);
#endif
			win_t0 = t;
			win_frames = 0;
		}
	}
#if PIPELINE
	uint32_t cw;

	show_sent(&cw);
#endif
	fps_line(win_frames, k_uptime_get() - win_t0);
#ifdef CONFIG_SLINT_SOAK
	soak_end(frame - 1u);
#endif
	now = k_uptime_get() - t0;
	printk("slint: animation: %u frames in %lld ms%s\n", frame - 1, (long long)now,
	       ret ? " (stopped by a failure)" : "");
	board_progress(YK_RECORD_WHERE_STAGE | STAGE_ANIMATED);
	return ret;
}

int main(void)
{
	int rc;

	sys_heap_init(&s_ui_heap, s_ui_heap_mem, sizeof(s_ui_heap_mem));
#ifdef CONFIG_YAKOGL_BOARD_IMX8MP_ROUTE3
	slint_sample_route3(true);
	printk("slint: route 3: the M7 composites and shows the frames\n");
#endif
	printk("slint-build: %s\n", slint_sample_build_inputs());
	printk("slint: the cluster at %ux%u, then %d s of animation\n", WIN_W, WIN_H,
	       CONFIG_YAKOGL_BOARD_ANIMATE_S);
	board_progress(YK_RECORD_WHERE_STAGE | STAGE_WINDOW);
	rc = window();
	if (rc == 0) {
		board_progress(YK_RECORD_WHERE_STAGE | STAGE_EGL);
		rc = egl_up();
	}
	if (rc == 0)
		rc = first_frame_and_check();
	if (rc == 0)
		rc = animate();
	if (s_checked) {
		board_result(YK_RECORD_KIND_FINGERPRINT, s_result.fingerprint[0],
			     s_result.fingerprint[1], s_result.fingerprint[2]);
		board_result_tag(YK_RECORD_KIND_PROBES,
				 rc == 0 ? YK_RECORD_STATUS_PASS : YK_RECORD_STATUS_FAIL,
				 s_result.probes[0], s_result.probes[1], s_result.probes[2]);
	}
	board_finish("slint", rc);
}
