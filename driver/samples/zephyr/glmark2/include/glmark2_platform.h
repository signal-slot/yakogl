/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * glmark2_platform.h -- what glmark2's patched libmatrix/util.cc
 * (patches/libmatrix-util-zephyr.patch) asks of the image: the data files
 * linked in by CMakeLists.txt (glmark2_assets.S), the CPU count and the
 * pinned scene clock. Implemented in src/platform.c.
 */
#ifndef GLMARK2_PLATFORM_H
#define GLMARK2_PLATFORM_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The data file at `path` (e.g. "/glmark2/textures/crate-base.png"):
 * 0 and *data, *size; -1 when the image holds no such file. */
int glmark2_asset_find(const char *path, const void **data, size_t *size);

/* The number of linked-in files, and the path of file i (< count). */
size_t glmark2_asset_count(void);
const char *glmark2_asset_name(size_t i);

/* The CPUs Zephyr runs on (arch_num_cpus()). */
unsigned int glmark2_num_cpus(void);

/* Util::get_timestamp_us(), which every scene's clock reads: this value in
 * us while it is 0 or more; the running clock while it is negative, as it is
 * for every timed frame (main.cpp, FixedFrameLoop). */
extern int64_t glmark2_scene_clock_us;

#ifdef __cplusplus
}
#endif

#endif /* GLMARK2_PLATFORM_H */
