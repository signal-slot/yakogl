/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * spin_scene.h -- opi_gl_spin's OpenGL ES 2.0 program (spin_scene.c) without
 * the board, for the image and for tools/mali/panfrost's test on the host. Its
 * window is double-buffered (EGL_BACK_BUFFER), its picture a function of the
 * frame's number.
 *
 * The picture, 1280x720, on dark teal (0, 64, 72):
 *   a square of 400 pixels in the middle with opi_gl_tri's letter F, turning
 *     anticlockwise by 360/SPIN_TURN degrees a frame, a turn in 4 s at 60
 *     frames a second. The letter is bright, the ground a quarter as bright,
 *     both blended between the corners: at frame 0 red bottom left, green
 *     bottom right, blue top left, yellow top right;
 *   a white bar, 32 pixels wide and as high as the screen, that moves
 *     SPIN_BAR_STEP pixels to the right a frame and starts again at the left.
 *
 * A frame made of two is a bar with a step in it.
 */
#ifndef OPI_SPIN_SCENE_H
#define OPI_SPIN_SCENE_H

#include <stdint.h>
#include <EGL/egl.h>

#define SPIN_WIDTH    1280u
#define SPIN_HEIGHT   720u
#define SPIN_TURN     240u
#define SPIN_BAR_STEP 8u

/* EGL on `win` and the program made. 0, or -1 with the reason in a line given
 * to `line` (no end of line in it). `alive` is called between the steps. */
int spin_scene_open(const struct gles_native_window *win, void (*line)(const char *text),
		    void (*alive)(void));
/* Frame n drawn, no swap. */
void spin_scene_draw(uint32_t n);
/* eglSwapBuffers: 0, or -1 with the reason in a line. */
int spin_scene_swap(void);
/* The picture of frame 0, just drawn and not swapped, read back at points of
 * every part of it: how many are wrong, each told in a line; and glGetError. */
uint32_t spin_scene_check(void);

#endif /* OPI_SPIN_SCENE_H */
