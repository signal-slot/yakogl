/*
 * SPDX-License-Identifier: Apache-2.0
 * SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
 *
 * gl_test_pvr_tq.h -- what gl_test's case 252 (tqprobe, gl_test.c) and the
 * TQ_3D command body (gl_test_pvr_tq.c) share. Only with
 * CONFIG_GL_TEST_PVR_TQ; <stdint.h> and <stddef.h> only, because the body's
 * file includes Mesa's csbgen headers, which do not mix with Zephyr's.
 */
#ifndef GL_TEST_PVR_TQ_H
#define GL_TEST_PVR_TQ_H

#include <stddef.h>
#include <stdint.h>

/* One blit: linear RGBA8 surfaces, pitch w * 4, rows in memory order (row 0
 * is the texture's t = 0 row, as glTexImage2D takes it). All three are in
 * the transfer context's parameter block. */
struct gl_test_tq_blit {
	uint64_t src_gpu, dst_gpu, isp_gpu;
	uint8_t *src_cpu, *dst_cpu, *isp_cpu;
	uint32_t src_w, src_h, dst_w, dst_h;
	uint32_t isp_bytes;
};

/* The bytes of the DDK 25.2 firmware's TQ_3D command (RGXFWIF_CMDTRANSFER). */
#define GL_TEST_TQ_BODY_BYTES 160u

/* The colour the fill stage (CONFIG_GL_TEST_PVR_TQ_FILL) writes, as the
 * destination's bytes R, G, B, A: 0x40, 0x80, 0xc0, 0xff. */
#define GL_TEST_TQ_FILL_RGBA 0xffc08040u

/* Write the TQ_3D command body of `b` (a 2x box-downsample, src to dst) into
 * `cmd` (at most `max_bytes`) and everything the body points at. Returns the
 * body's bytes, 0 for none. gl_test.c has the weak default, which writes
 * nothing; gl_test_pvr_tq.c the body. */
uint32_t gl_test_pvr_tq_body(const struct gl_test_tq_blit *b, uint32_t *cmd, uint32_t max_bytes);

/* gl_test.c's, for the body's file: clean `n` bytes at `p` to memory, and
 * print `n` words as "tq-body: <name>: ..." lines, eight a line. */
void gl_test_tq_clean(void *p, size_t n);
void gl_test_tq_words(const char *name, const uint32_t *w, uint32_t n);

#endif /* GL_TEST_PVR_TQ_H */
