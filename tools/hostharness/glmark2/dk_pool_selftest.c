/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * dk_pool_selftest.c - dk-pool-selftest.sh's program: GM2_DK_POOL's objects
 * without glmark2 and the library. It is the library here: it takes the
 * board's window, allocates, frees and submits through the table dk_pool.c
 * installs, and checks where the blocks lie.
 */
#include <stdio.h>
#include <string.h>

#include <EGL/eglplatform.h>
#include <gles_osal.h>

#include "gc_kick.h"
#include "gc_kick_log.h"
#include "osal_internal.h"
#include "shim.h"

/* ---- what the library and shim.c give dk_pool.c --------------------------- */

static int l_init(void *arg) { (void)arg; return 0; }
static int l_query(uint32_t what, void *out, size_t n) { (void)what; (void)out; (void)n; return -95; }
static const struct osal_ops linux_ops = { .init = l_init, .query = l_query };
const struct osal_ops *g_osal = &linux_ops;
void osal_set_ops(const struct osal_ops *ops) { g_osal = ops; }

static gc_kick_log_sink sink;
void gc_debug_set_kick_log(gc_kick_log_sink s) { sink = s; }
void yakogl_log_repeats_report(char *buf, size_t cap) { snprintf(buf, cap, "none"); }
void gm2_dk_what(char *buf, size_t n) { snprintf(buf, n, "call=selftest for=-"); }

/* ---- the checks ----------------------------------------------------------- */

static int failed;

static void check(int ok, const char *what)
{
	printf("%s %s\n", ok ? "ok  " : "FAIL", what);
	failed += !ok;
}

static struct osal_gpu_mem take(size_t size, unsigned int log2_align)
{
	struct osal_gpu_mem m = { 0 };

	if (g_osal->gpu_alloc(0, size, log2_align << OSAL_MEM_ALIGN_SHIFT, &m) != 0)
		check(0, "an allocation that fits");
	return m;
}

static void frame_open(uint32_t open)
{
	g_osal->query(OSAL_QUERY_GC_FRAME_OPEN, &open, sizeof(open));
}

int main(void)
{
	struct gles_native_window win;
	const size_t win_bytes = 800u * 600u * 4u;

	check(gm2_dk_window(800, 600, &win) == 0, "the board gives a window");
	check(g_osal->init(NULL) == 0, "the OSAL starts after it");
	check(g_osal->present != NULL, "the display shows buffers (EGL double-buffers)");

	struct osal_gpu_mem view = { 0 };
	check(g_osal->map_phys(0, win.phys, win_bytes, 0, &view) == 0 && view.gpu == win.phys && view.cpu,
	      "the window's GPU address is its own, with a CPU view");

	struct osal_gpu_mem a = take(100, 0), b = take(100, 0), c = take(100, 12);
	check(a.gpu >= win.phys + 2 * win_bytes, "the board's second buffer lies before the library's blocks");
	check(a.gpu % 64 == 0 && b.gpu == a.gpu + 128, "blocks follow each other on 64 bytes");
	check(c.gpu % 4096 == 0, "an alignment asked for is given");
	memset(a.cpu, 0xff, 100);

	/* freed while a frame is recorded: held until that frame's kick */
	const uint64_t was = a.gpu;
	struct gc_kick kick = { .magic = GC_KICK_MAGIC, .stream_bytes = 8, .stream_gpu = c.gpu };
	frame_open(1);
	g_osal->gpu_free(&a);
	struct osal_gpu_mem d = take(100, 0);
	check(d.gpu != was, "a block freed in an open frame is not handed out before its kick");
	const int64_t fence = g_osal->submit(&kick, sizeof(kick));
	check(fence > 0 && g_osal->completed() == fence, "a kick has completed when its submit returns");
	frame_open(0);
	struct osal_gpu_mem e = take(100, 0);
	check(e.gpu == was, "after the kick it is");
	check(((uint8_t *)e.cpu)[0] == 0, "and it is zeroed");

	struct gc_kick_log k = { .fence = fence, .kick_id = 7, .target_gpu = (uint32_t)win.phys,
				 .target_w = 800, .target_h = 600 };
	check(sink != NULL, "the kick log is on");
	gm2_dk_scene("[selftest] <default>");
	gm2_dk_frame();
	sink(&k);
	gm2_dk_frame();
	sink(&k);
	gm2_dk_scene("");
	gm2_dk_mem(0, "end");
	printf("%s\n", failed ? "dk_pool_selftest: FAILED" : "dk_pool_selftest: ok");
	return failed != 0;
}
