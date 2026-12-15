/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * gl_frame.h: the V3D 7.1 half of rpi5_gl_scanout (G2 of
 * docs/notes/rpi5-gl-scanout.md): the GPU brought up as rpi5_triangle does,
 * the two 32 bpp buffers A and B with their guard rows, and one full-screen
 * frame (rpi5_triangle's clear-then-triangle job at 1920x1080, Mesa's
 * shaders, the y0_top viewport; or, built with RPI5_GL_SCANOUT_FRAME=textured,
 * rpi5_tex's textured quad, gl_frame.c's header) rendered into one of them
 * and read back.
 */
#ifndef RPI5_GL_SCANOUT_GL_FRAME_H
#define RPI5_GL_SCANOUT_GL_FRAME_H

#include <stdbool.h>
#include <stdint.h>

#include "gl_layout.h" /* GLF_W, GLF_H, GLF_PITCH and the buffer sizes */

enum glf_result {
	GLF_OK = 0,        /* job done, every pixel and guard byte as expected */
	GLF_WRONG = 1,     /* job done, the read-back differs: may be shown, FAIL */
	GLF_NOT_DONE = -1, /* no finished frame in the buffer: never shown */
};

/* M1 (mailbox, power-on, identity) and M2 (page table, MMU), the programs
 * placed, the frame sizes computed and checked against the static arrays.
 * One line per step; 0 when every step passed. */
int glf_init(void);

/* The ARM physical address of buffer b's row 0 (the plane's fetch address
 * before bcm2712_arm_to_bus), 0 before glf_init passed. */
uint64_t glf_row0_phys(unsigned int b);

/* Frame n (1, 2, ...) into buffer b (0 = A, 1 = B): the buffer pre-filled
 * (guard rows, sentinel), one bin + render, the V3D caches cleaned, the
 * buffer invalidated and read back. Prints the frame's job, read-back,
 * pixel and orientation lines. */
enum glf_result glf_frame(unsigned int n, unsigned int b);

#endif
