/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * fault_scene.h -- the frames opi_gl_fault gives the GPU to fail on
 * (fault_scene.c), without the board, for the image and for
 * tools/mali/panfrost's test on the host. They are drawn beside opi_gl_spin's
 * program (spin_scene.h), with its window, its context and its vertices, and
 * leave its GL state as it was.
 */
#ifndef OPI_FAULT_SCENE_H
#define OPI_FAULT_SCENE_H

#include <stdint.h>

enum fault_frame {
	/* opi_gl_spin's frame 0 */
	FAULT_ORDINARY,
	/* FAULT_LAYERS squares as large as the screen: more tiler memory than
	 * one page */
	FAULT_MANY,
	/* a fragment shader whose loop takes longer than any chain may */
	FAULT_FRAGMENT_HANGS,
	/* a vertex shader the same */
	FAULT_VERTEX_HANGS,
	/* the vertex shader with fault_scene_slow()'s rounds, so that the next
	 * frame is submitted while it runs */
	FAULT_VERTEX_SLOW,
};

#define FAULT_LAYERS      2000u
#define FAULT_HANG_ROUNDS 2000000000
#define FAULT_SLOW_FIRST  20000 /* the rounds the image measures a slow frame with */

/* After spin_scene_open(): the programs. 0, or -1 with the reason in a line. */
int fault_scene_open(void (*line)(const char *text), void (*alive)(void));
void fault_scene_slow(int32_t rounds);
/* One frame drawn, not submitted. */
void fault_scene_draw(enum fault_frame f);

#endif /* OPI_FAULT_SCENE_H */
