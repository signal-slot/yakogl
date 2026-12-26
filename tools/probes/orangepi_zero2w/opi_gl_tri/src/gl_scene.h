/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * gl_scene.h -- opi_gl_tri's OpenGL ES 2.0 program (gl_scene.c) without the
 * board: EGL on a window in memory, a program
 * compiled in process from GLSL ES 1.00, two indexed draws. The image runs it, and so does
 * tools/mali/panfrost on the host's mock GPU and on the board under Linux
 * (`pf_gl --opi`).
 *
 * The picture, 1280x720, as a viewer sees it:
 *
 *   everywhere    dark teal (0, 64, 72), the clear
 *   a rectangle   x 128-1151, y 72-647 from the top, a colour at each corner
 *                 blended between them: top left blue, top right yellow,
 *                 bottom left red, bottom right green
 *   on it         an orange capital F on a black square, x 272-527, y 104-359
 *
 * An F that reads as an F says that the picture is neither upside down nor
 * mirrored.
 */
#ifndef OPI_GL_SCENE_H
#define OPI_GL_SCENE_H

#include <stdint.h>
#include <EGL/egl.h>

#define GL_SCENE_WIDTH  1280u
#define GL_SCENE_HEIGHT 720u
#define GL_SCENE_BYTES  (GL_SCENE_WIDTH * GL_SCENE_HEIGHT * 4u)

/* gl_scene_run's steps, each told before it runs. */
#define GL_SCENE_STEP_EGL     1 /* eglInitialize (the OSAL and the back end come up), the surface */
#define GL_SCENE_STEP_COMPILE 2 /* the two shaders */
#define GL_SCENE_STEP_LINK    3 /* the link: on this GPU the code is made here */
#define GL_SCENE_STEP_SETUP   4 /* the uniforms, the buffers, the textures */
#define GL_SCENE_STEP_DRAW    5 /* the clear and the two draws, to eglSwapBuffers' return */
#define GL_SCENE_STEP_FINISH  6 /* glFinish and glGetError */

struct gl_scene_host {
	void (*step)(uint32_t step);
	void (*line)(const char *text); /* without its end of line */
	uint64_t (*now_us)(void);
};

/* The frame drawn into `win` (GL_SCENE_WIDTH x GL_SCENE_HEIGHT, R, G, B, A in
 * memory). 0, or the step that failed, its reason in the lines. */
int gl_scene_run(const struct gles_native_window *win, const struct gl_scene_host *h);

/* The window's memory, its first line the screen's top one, held to the
 * picture above at points of every part of it: how many are wrong, each told in
 * a line; and `*crc`, the CRC-32 (IEEE) of its GL_SCENE_BYTES. */
uint32_t gl_scene_check(const uint8_t *px, uint32_t *crc, const struct gl_scene_host *h);

#endif /* OPI_GL_SCENE_H */
