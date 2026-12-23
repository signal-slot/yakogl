/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * gm_hwperf_scene.h - two measurement options of the glmark2 image on the
 * PowerVR (Kconfig; docs/notes/am62p-board-runbook.md, "HWPerf arm"):
 *
 *   CONFIG_GLMARK2_HWPERF_SCENE / _FRAMES  the firmware's HWPerf buffer is
 *       drained around the first frames of one named scene
 *       (CONFIG_GLMARK2_HWPERF_DRAIN: the scene is named and the driver has
 *       CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF);
 *   CONFIG_GLMARK2_PVR_WAIT_RERING         pvr_render_wait_rering = true;
 *   CONFIG_GLMARK2_REATTACH_SAME_KEEPS     only the options line names it (main.cpp sets the guard).
 *
 * With none of them, GM_HWPERF_SCENE is not defined, gm_hwperf_scene.c is not
 * compiled and main.cpp has none of the calls: the image is the one of before
 * the options.
 */
#ifndef GM_HWPERF_SCENE_H
#define GM_HWPERF_SCENE_H

#if defined(CONFIG_GLMARK2_HWPERF_SCENE_ASKED) || defined(CONFIG_GLMARK2_PVR_WAIT_RERING) || \
    defined(CONFIG_GLMARK2_REATTACH_SAME_KEEPS)
#define GM_HWPERF_SCENE 1

#ifdef __cplusplus
extern "C" {
#endif

/* Once, before the first scene: sets the re-ring knob when its option is on
 * and prints the one line that names both options (the record's arm). */
void gm_hwperf_scene_startup(void);
/* A scene has set up and its frames start: when it is the named one, moves
 * the drain's start mark (the boot, the set-up) and arms the frame drains. */
void gm_hwperf_scene_begin(const char *scene);
/* Around one frame (its GL calls and its swap) of the running scene. Both do
 * nothing outside the named scene's first CONFIG_GLMARK2_HWPERF_FRAMES
 * frames. */
void gm_hwperf_scene_frame_begin(void);
void gm_hwperf_scene_frame_end(void);

#ifdef __cplusplus
}
#endif

#endif /* an option is on */
#endif /* GM_HWPERF_SCENE_H */
