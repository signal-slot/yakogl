/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * gm_hwperf_scene.c - the glmark2 image's HWPerf drains around one named
 * scene and its switch for the re-ring knob (gm_hwperf_scene.h; compiled only
 * when one of the two options is on, CMakeLists.txt).
 *
 * The drains (CONFIG_GLMARK2_HWPERF_DRAIN) are gl_test case 216's, a frame at
 * a time: the driver's post ring holds 64 kicks and the buffer is 1 MiB, so a
 * whole scene list does not fit, a few frames of one scene do
 * (docs/notes/pvr-hwperf.md). Each frame prints, before its drain, one
 * "glmark2-hwperf:" line with the CPU counter (cntvct_el0) and RGX_CR_TIMER
 * at its start and its end and the driver's re-post total at both: a frame
 * whose fence was met only after the 20 ms re-post (pvr_render_reposts moved)
 * stands on the same clock as the firmware's events of its kicks
 * (docs/notes/am62p-slow-terrain.md, "Open").
 */
#include <zephyr/kernel.h>
#include <zephyr/sys/printk.h>

#include <stdbool.h>
#include <stdint.h>
#include <string.h>

#include <pvr_render.h> /* pvr_render_wait_rering, pvr_render_reposts, pvr_render_completed */

#include "gm_hwperf_scene.h"

#if defined(CONFIG_GLMARK2_HWPERF_DRAIN)
/* driver/src/pvr_drv.h, only under CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF (the
 * declarations of gl_test.c, which does not include that header either) */
struct pvr_hwperf_clock {
	uint64_t cpu_count;
	uint64_t cr_timer;
	uint32_t cpu_hz;
};
extern int pvr_fw_hwperf_drain(void);
extern void pvr_fw_hwperf_clock(struct pvr_hwperf_clock *c);
extern int pvr_fw_hwperf_drain_join(const struct pvr_hwperf_clock *c);

static struct {
	bool in_scene;   /* the running scene is the named one */
	bool in_frame;   /* frame_begin took this frame's stamps */
	uint32_t frames; /* the named scene's frames drained so far */
	struct pvr_hwperf_clock clk0;
	uint32_t reposts0, done0;
} s;
#endif

void gm_hwperf_scene_startup(void)
{
#if defined(CONFIG_GLMARK2_PVR_WAIT_RERING)
	/* read on every submit and wait (pvr_render.c, rr_sync_cfg) */
	pvr_render_wait_rering = true;
#endif
	printk("glmark2: options: hwperf_scene=\"%s\" hwperf_frames=%d (%s), pvr_render_wait_rering=%d "
	       "reattach_same_keeps=%d (a measurement, not a score)\n",
	       CONFIG_GLMARK2_HWPERF_SCENE, CONFIG_GLMARK2_HWPERF_FRAMES,
#if defined(CONFIG_GLMARK2_HWPERF_DRAIN)
	       "one HWPerf drain before the scene and one after each of these frames",
#elif defined(CONFIG_GLMARK2_HWPERF_SCENE_ASKED)
	       "no drain: the driver is built without CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF",
#else
	       "no scene named: no drain",
#endif
	       (int)pvr_render_wait_rering,
#if defined(CONFIG_GLMARK2_REATTACH_SAME_KEEPS)
	       1 /* main.cpp calls gl_set_reattach_same_keeps(1) */
#else
	       0
#endif
	       );
}

void gm_hwperf_scene_begin(const char *scene)
{
#if defined(CONFIG_GLMARK2_HWPERF_DRAIN)
	s.in_frame = false;
	s.frames = 0;
	s.in_scene = strcmp(scene, CONFIG_GLMARK2_HWPERF_SCENE) == 0;
	if (s.in_scene) {
		/* this call only moves the drain's start mark: what it prints is
		 * the stretch before the scene's frames, not a measurement */
		printk("glmark2-hwperf: scene %s: mark begin (the stretch before the scene's frames)\n", scene);
		const int w = pvr_fw_hwperf_drain();

		printk("glmark2-hwperf: scene %s: mark end widx=%d; %d frames follow, one drain a frame\n", scene, w,
		       CONFIG_GLMARK2_HWPERF_FRAMES);
	}
#else
	(void)scene;
#endif
}

void gm_hwperf_scene_frame_begin(void)
{
#if defined(CONFIG_GLMARK2_HWPERF_DRAIN)
	if (!s.in_scene || s.frames >= CONFIG_GLMARK2_HWPERF_FRAMES) {
		return;
	}
	s.in_frame = true;
	s.reposts0 = pvr_render_reposts;
	s.done0 = pvr_render_completed();
	/* the clock pair of this frame's drain, read last before its kicks */
	pvr_fw_hwperf_clock(&s.clk0);
#endif
}

void gm_hwperf_scene_frame_end(void)
{
#if defined(CONFIG_GLMARK2_HWPERF_DRAIN)
	struct pvr_hwperf_clock clk1;

	if (!s.in_frame) {
		return;
	}
	/* first: the frame's end on both clocks */
	pvr_fw_hwperf_clock(&clk1);
	const uint32_t reposts1 = pvr_render_reposts;
	const uint32_t done1 = pvr_render_completed();
	const uint64_t dcnt = clk1.cpu_count - s.clk0.cpu_count;
	const uint64_t us = s.clk0.cpu_hz ? dcnt * 1000000u / s.clk0.cpu_hz : 0u;

	s.in_frame = false;
	/* cr_timer: RGX_CR_TIMER's 48 bits, the tick of the pvr-hwperf lines'
	 * *_ticks; reposts and kicks_done are the driver's totals at the frame's
	 * start and end (the swap does not wait for the frame's own kicks: the
	 * ones not done yet end in the next frame's drain) */
	printk("glmark2-hwperf: frame %u: cntvct %llu..%llu cntfrq %u cr_timer %llu..%llu frame_us %llu "
	       "reposts %u..%u (+%u) kicks_done %u..%u (+%u)\n",
	       s.frames, (unsigned long long)s.clk0.cpu_count, (unsigned long long)clk1.cpu_count, s.clk0.cpu_hz,
	       (unsigned long long)s.clk0.cr_timer, (unsigned long long)clk1.cr_timer, (unsigned long long)us,
	       s.reposts0, reposts1, reposts1 - s.reposts0, s.done0, done1, done1 - s.done0);
	/* the frame's packets, each task joined to its own kick's post, on the
	 * clock pair of the frame's start (as case 216) */
	const int w = pvr_fw_hwperf_drain_join(&s.clk0);

	printk("glmark2-hwperf: frame %u: drain end widx=%d\n", s.frames, w);
	s.frames++;
#endif
}
