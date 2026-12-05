/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * gl_layout.h: the sizes of rpi5_gl_scanout's buffers and of its GPU VA
 * window, plain C (no Zephyr), shared by src/gl_frame.c and the host check
 * test/layout_test.c (layout_selftest.sh), which also recomputes the frame's
 * tiling and tile memory with the driver's v3d_frame.c (note section 7).
 */
#ifndef RPI5_GL_SCANOUT_GL_LAYOUT_H
#define RPI5_GL_SCANOUT_GL_LAYOUT_H

/* The firmware's mode (docs/notes/rpi5-display.md, Q6): the plane's size. */
#define GLF_W     1920u
#define GLF_H     1080u
#define GLF_PITCH (GLF_W * 4u)

#define GLF_PAGE 4096u

/* The GPU's view (note section 4, "Open — the GPU VA window", settled here):
 * one page table of GLF_PT_ENTRIES 4 KiB pages from VA 0, 32 MiB, with every
 * buffer mapped once from GLF_VA_FIRST (VA 0 is never mapped, so a null GPU
 * address faults). rpi5_triangle's 4096 entries (16 MiB) cannot hold the two
 * plane buffers. */
#define GLF_PT_ENTRIES 8192u
#define GLF_VA_FIRST   0x00100000u

/* Buffers A and B: GLF_GUARD_TOP rows, the 1080 picture rows, GLF_GUARD_BOT
 * rows. 8 rows of 7680 bytes are 15 pages, so row 0 (the plane's fetch
 * address) is page aligned; the last tile row's 8 rows past the picture
 * (1088 - 1080) stay inside the bottom guard. */
#define GLF_GUARD_TOP 8u
#define GLF_GUARD_BOT 16u
#define GLF_FB_ROWS   (GLF_GUARD_TOP + GLF_H + GLF_GUARD_BOT)
#define GLF_FB_BYTES  (GLF_FB_ROWS * GLF_PITCH)

/* The job's other buffers. The RCL holds one SUPERTILE_COORDINATES per
 * supertile (135 at 1920x1080); the host build of the frame (layout_test)
 * writes BCL 126, RCL 498 and indirect 187 bytes, and each list gets 16 KiB. */
#define GLF_CL_BYTES         (16u * 1024u)
#define GLF_CODE_BYTES       GLF_PAGE
#define GLF_VERTEX_BYTES     GLF_PAGE
#define GLF_TILE_ALLOC_BYTES (256u * 1024u)
#define GLF_TILE_STATE_BYTES (256u * 1024u)
#define GLF_OVERFLOW_BYTES   (256u * 1024u)

/* The end of the mapped VA: gl_frame.c maps, in this order, the three lists,
 * the code, the vertices, the tile allocation, the tile state, the overflow
 * block and the two buffers, each at the next page. */
#define GLF_VA_END                                                                                  \
	(GLF_VA_FIRST + 3u * GLF_CL_BYTES + GLF_CODE_BYTES + GLF_VERTEX_BYTES +                     \
	 GLF_TILE_ALLOC_BYTES + GLF_TILE_STATE_BYTES + GLF_OVERFLOW_BYTES + 2u * GLF_FB_BYTES)

_Static_assert((GLF_GUARD_TOP * GLF_PITCH) % GLF_PAGE == 0, "row 0 of a buffer must be page aligned");
_Static_assert(GLF_FB_BYTES % GLF_PAGE == 0, "a buffer is whole pages");
_Static_assert(GLF_CL_BYTES % GLF_PAGE == 0 && GLF_TILE_ALLOC_BYTES % GLF_PAGE == 0 &&
		       GLF_TILE_STATE_BYTES % GLF_PAGE == 0 && GLF_OVERFLOW_BYTES % GLF_PAGE == 0,
	       "every mapped buffer is whole pages");
_Static_assert(GLF_VA_END <= GLF_PT_ENTRIES * GLF_PAGE, "the mapped buffers fit the GPU VA window");

#endif
