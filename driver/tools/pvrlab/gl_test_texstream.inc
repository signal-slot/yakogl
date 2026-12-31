// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
/* ---- case 269: what streaming texture updates cost the CPU (texstream) ----
 * Included by gl_test.c after the other .inc cases (it uses that file's static
 * helpers and is built wherever gl_test.c is, with no build-file change).
 *
 * A user interface with a glyph atlas updates a texture every frame (issue
 * #34069). Three loads, TS_FRAMES frames each, every frame ended by glFinish,
 * drawing into a 64x64 RGBA8 framebuffer object:
 *
 *   atlas-32      a 1024x1024 RGBA8 atlas: one 32x32 glTexSubImage2D (a new
 *                 cell), then a draw of that cell
 *   full-512      a 512x512 RGBA8 texture: the whole of it updated, then a
 *                 draw of a 64x64 window of it
 *   atlas-midframe  the atlas: a draw of the cell the frame before added, the
 *                 update of a new cell, then a draw of the new cell
 *
 * One line a load:
 *   gl_test: texstream: <load>: N frames, cpu C us/frame, gpu wait W us/frame (K waits), frame F us
 * F is the time from the frame's first GL call of the load to the return of
 * glFinish, W the part of it spent waiting for the GPU (the OSAL's or the
 * back end's wait counters, those of glmark2's "glmark2-counters:" line) and
 * C the rest. Where the back end has no wait time (PowerVR, a host build, the
 * Mali job-manager OSAL) both read "absent". Making the texels of an update is
 * not timed. No limit is set on any time.
 *
 * Each update's texels say which update wrote them. After the last frame the
 * last frame's picture is read back, then every texel any frame wrote is
 * drawn one to one and compared, so a lost update fails the case.
 *
 * PASS: the program links, the target is complete, no GL error and no texel
 * off by more than 1. Every GPU. Not in the set; by number.
 * ------------------------------------------------------------------------- */
#ifndef __ZEPHYR__
#include <time.h>
#endif

#define TS_FRAMES 60u
#define TS_CELL   32u
#define TS_ATLAS  1024u
#define TS_FULL   512u
#define TS_PER_ROW (TS_ATLAS / TS_CELL)
#define TS_BG     0x40ffaa55u /* the atlas before any update */

/* The texels of one update, and of the atlas's first fill: the whole of the
 * 512x512 load's update. */
static uint32_t s_ts_src[TS_FULL * TS_FULL];

static uint64_t ts_us(void)
{
#ifdef __ZEPHYR__
	return k_cyc_to_us_floor64(k_cycle_get_64());
#else
	struct timespec ts;

	clock_gettime(CLOCK_MONOTONIC, &ts);
	return (uint64_t)ts.tv_sec * 1000000u + (uint64_t)ts.tv_nsec / 1000u;
#endif
}

struct ts_wait {
	uint32_t waits, untimed;
	uint64_t ns;
};

#if defined(GL_TEST_V3D) && !defined(CONFIG_YAKOGL_GPU_V3D71)
/* src/v3d/backend.rs; no C header declares them */
void v3d_counters(uint32_t *kicks, uint32_t *waits);
void v3d_wait_time(uint64_t *ns, uint32_t *untimed);
#endif

/* The CPU's waits for the GPU so far; false where the back end keeps no time. */
static bool ts_wait_read(struct ts_wait *w)
{
	memset(w, 0, sizeof(*w));
#if defined(GL_TEST_V3D) && !defined(CONFIG_YAKOGL_GPU_V3D71)
	{
		uint32_t kicks;

		v3d_counters(&kicks, &w->waits);
		v3d_wait_time(&w->ns, &w->untimed);
		return true;
	}
#elif defined(GL_TEST_V3D) && defined(__ZEPHYR__)
	osal_v3d71_wait_stats(&w->waits, &w->ns);
	return true;
#elif defined(GL_TEST_VIVANTE) && defined(__ZEPHYR__)
	{
		uint64_t us = 0;

		osal_gc_wait_stats(&w->waits, NULL, &us, NULL);
		w->ns = us * 1000u;
		return true;
	}
#elif defined(GL_TEST_MALI) && defined(__ZEPHYR__) && !defined(CONFIG_YAKOGL_MALI_BIFROST)
	osal_mali_wait_stats(&w->waits, &w->ns);
	return true;
#else
	return false;
#endif
}

static const char ts_vs[] =
	"attribute vec2 a_pos;\n"
	"uniform vec4 u_rect;\n" /* uv origin, uv size */
	"varying vec2 v_uv;\n"
	"void main() {\n"
	"    gl_Position = vec4(a_pos * 2.0 - 1.0, 0.0, 1.0);\n"
	"    v_uv = u_rect.xy + a_pos * u_rect.zw;\n"
	"}\n";

static const char ts_fs[] =
	"#ifdef GL_FRAGMENT_PRECISION_HIGH\n"
	"precision highp float;\n"
	"#else\n"
	"precision mediump float;\n"
	"#endif\n"
	"uniform sampler2D u_tex;\n"
	"varying vec2 v_uv;\n"
	"void main() {\n"
	"    gl_FragColor = texture2D(u_tex, v_uv);\n"
	"}\n";

/* The atlas cell of update i: 97 is coprime with the 1024 cells, so the cells
 * of TS_FRAMES updates are all different and spread over the atlas. */
static void ts_cell_xy(uint32_t i, uint32_t *x, uint32_t *y)
{
	const uint32_t k = (i * 97u) % (TS_PER_ROW * TS_PER_ROW);

	*x = (k % TS_PER_ROW) * TS_CELL;
	*y = (k / TS_PER_ROW) * TS_CELL;
}

static uint32_t ts_cell_texel(uint32_t i, uint32_t x, uint32_t y)
{
	return rgba_u32((uint8_t)(x * 8u), (uint8_t)(y * 8u), (uint8_t)(i * 4u), 0xff);
}

static uint32_t ts_full_texel(uint32_t f, uint32_t x, uint32_t y)
{
	return rgba_u32((uint8_t)x, (uint8_t)y, (uint8_t)(f * 4u), (uint8_t)(0x80u + (x >> 8) * 16u + (y >> 8) * 32u));
}

/* Draw the w x h texels at (tx, ty) of a size x size texture one to one at
 * (dx, dy) of the target. */
static void ts_draw(GLint u_rect, uint32_t size, uint32_t tx, uint32_t ty, uint32_t dx, uint32_t dy,
		    uint32_t w, uint32_t h)
{
	const float s = 1.0f / (float)size;

	glViewport((GLint)dx, (GLint)dy, (GLsizei)w, (GLsizei)h);
	glUniform4f(u_rect, (float)tx * s, (float)ty * s, (float)w * s, (float)h * s);
	glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
}

/* Texels of s_rows (the whole 64x64 target, row 0 the bottom) in the w x h
 * rectangle at (dx, dy) that are not update i's: cell texels, or with `full`
 * those of update i of the 512x512 texture from (tx, ty). */
static uint32_t ts_bad(bool full, uint32_t i, uint32_t tx, uint32_t ty, uint32_t dx, uint32_t dy, uint32_t w,
		       uint32_t h, uint32_t *shown)
{
	uint32_t bad = 0;

	for (uint32_t y = 0; y < h; y++) {
		for (uint32_t x = 0; x < w; x++) {
			const uint32_t got = s_rows[(dy + y) * TW + dx + x];
			const uint32_t want = full ? ts_full_texel(i, tx + x, ty + y) : ts_cell_texel(i, x, y);

			if (chan_diff(got, want) <= 1)
				continue;
			bad++;
			if (*shown < 8u) {
				(*shown)++;
				pr_info("gl_test: texstream: update %u texel (%u,%u) = 0x%08x want 0x%08x\n", i,
					tx + x, ty + y, (unsigned)got, (unsigned)want);
			}
		}
	}
	return bad;
}

static void ts_read(void)
{
	glReadPixels(0, 0, TW, TH, GL_RGBA, GL_UNSIGNED_BYTE, s_rows);
}

static void ts_update_cell(uint32_t i)
{
	uint32_t cx, cy;

	ts_cell_xy(i, &cx, &cy);
	glTexSubImage2D(GL_TEXTURE_2D, 0, (GLint)cx, (GLint)cy, TS_CELL, TS_CELL, GL_RGBA, GL_UNSIGNED_BYTE, s_ts_src);
}

enum { TS_ATLAS32, TS_FULL512, TS_MIDFRAME, TS_LOADS };

/* One load on a texture of its own, bound on unit 0 for the program in use. */
static bool ts_load(int load, GLint u_rect)
{
	static const char *const names[TS_LOADS] = { "atlas-32", "full-512", "atlas-midframe" };
	const bool full = load == TS_FULL512;
	const uint32_t size = full ? TS_FULL : TS_ATLAS;
	struct ts_wait w0, w1;
	uint64_t frame_us = 0;
	uint32_t shown = 0, bad_last, bad_all = 0, cx = 0, cy = 0, px = 0, py = 0;
	GLuint tex = 0;
	GLenum err;
	bool timed;

	glGenTextures(1, &tex);
	glBindTexture(GL_TEXTURE_2D, tex);
	glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, (GLsizei)size, (GLsizei)size, 0, GL_RGBA, GL_UNSIGNED_BYTE, NULL);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
	for (uint32_t i = 0; i < TS_FULL * TS_FULL; i++)
		s_ts_src[i] = TS_BG;
	for (uint32_t y = 0; y < size; y += TS_FULL)
		for (uint32_t x = 0; x < size; x += TS_FULL)
			glTexSubImage2D(GL_TEXTURE_2D, 0, (GLint)x, (GLint)y, TS_FULL, TS_FULL, GL_RGBA,
					GL_UNSIGNED_BYTE, s_ts_src);
	/* the warm-up frame, untimed: the program's variant and the texture's
	 * first use */
	glClear(GL_COLOR_BUFFER_BIT);
	ts_draw(u_rect, size, 0, 0, 0, 0, TW, TH);
	glFinish();

	timed = ts_wait_read(&w0);
	for (uint32_t f = 0; f < TS_FRAMES; f++) {
		uint64_t t0;

		if (full) {
			for (uint32_t y = 0; y < TS_FULL; y++)
				for (uint32_t x = 0; x < TS_FULL; x++)
					s_ts_src[y * TS_FULL + x] = ts_full_texel(f, x, y);
		} else {
			for (uint32_t y = 0; y < TS_CELL; y++)
				for (uint32_t x = 0; x < TS_CELL; x++)
					s_ts_src[y * TS_CELL + x] = ts_cell_texel(f, x, y);
			ts_cell_xy(f, &cx, &cy);
			/* frame 0 has no earlier cell: it draws its own, still
			 * background */
			ts_cell_xy(f ? f - 1u : 0u, &px, &py);
		}
		t0 = ts_us();
		if (load == TS_ATLAS32) {
			ts_update_cell(f);
			glClear(GL_COLOR_BUFFER_BIT);
			ts_draw(u_rect, size, cx, cy, 0, 0, TS_CELL, TS_CELL);
		} else if (load == TS_FULL512) {
			glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, TS_FULL, TS_FULL, GL_RGBA, GL_UNSIGNED_BYTE,
					s_ts_src);
			glClear(GL_COLOR_BUFFER_BIT);
			ts_draw(u_rect, size, 0, 0, 0, 0, TW, TH);
		} else {
			glClear(GL_COLOR_BUFFER_BIT);
			ts_draw(u_rect, size, px, py, 0, 0, TS_CELL, TS_CELL);
			ts_update_cell(f);
			ts_draw(u_rect, size, cx, cy, TS_CELL, 0, TS_CELL, TS_CELL);
		}
		glFinish();
		frame_us += ts_us() - t0;
	}
	timed = ts_wait_read(&w1) && timed && w1.untimed == w0.untimed;

	/* the line, before the checks' own waits */
	if (timed) {
		const uint64_t wait_us = (w1.ns - w0.ns) / 1000u;
		const uint64_t cpu_us = frame_us > wait_us ? frame_us - wait_us : 0u;

		pr_info("gl_test: texstream: %s: %u frames, cpu %u us/frame, gpu wait %u us/frame (%u waits), "
			"frame %u us\n", names[load], TS_FRAMES, (unsigned)(cpu_us / TS_FRAMES),
			(unsigned)(wait_us / TS_FRAMES), (unsigned)(w1.waits - w0.waits),
			(unsigned)(frame_us / TS_FRAMES));
	} else {
		pr_info("gl_test: texstream: %s: %u frames, cpu absent, gpu wait absent, frame %u us\n", names[load],
			TS_FRAMES, (unsigned)(frame_us / TS_FRAMES));
	}

	/* the last frame's picture, as its draws left it */
	ts_read();
	if (load == TS_ATLAS32) {
		bad_last = ts_bad(false, TS_FRAMES - 1u, 0, 0, 0, 0, TS_CELL, TS_CELL, &shown);
	} else if (full) {
		bad_last = ts_bad(true, TS_FRAMES - 1u, 0, 0, 0, 0, TW, TH, &shown);
	} else {
		bad_last = ts_bad(false, TS_FRAMES - 2u, 0, 0, 0, 0, TS_CELL, TS_CELL, &shown);
		bad_last += ts_bad(false, TS_FRAMES - 1u, 0, 0, TS_CELL, 0, TS_CELL, TS_CELL, &shown);
	}
	/* every texel a frame wrote, as the texture holds it now */
	if (full) {
		for (uint32_t y = 0; y < TS_FULL; y += TH) {
			for (uint32_t x = 0; x < TS_FULL; x += TW) {
				ts_draw(u_rect, size, x, y, 0, 0, TW, TH);
				ts_read();
				bad_all += ts_bad(true, TS_FRAMES - 1u, x, y, 0, 0, TW, TH, &shown);
			}
		}
	} else {
		for (uint32_t i = 0; i < TS_FRAMES; i++) {
			ts_cell_xy(i, &cx, &cy);
			ts_draw(u_rect, size, cx, cy, 0, 0, TS_CELL, TS_CELL);
			ts_read();
			bad_all += ts_bad(false, i, 0, 0, 0, 0, TS_CELL, TS_CELL, &shown);
		}
	}
	err = glGetError();
	glDeleteTextures(1, &tex);
	{
		bool ok = expect_u32("texstream: GL error", err, GL_NO_ERROR);

		ok &= expect_u32("texstream: last frame bad", bad_last, 0);
		ok &= expect_u32("texstream: updates lost", bad_all, 0);
		return ok;
	}
}

static int case_texstream(void)
{
	static const float quad[8] = { 0, 0, 1, 0, 0, 1, 1, 1 };
	GLuint prog, fbo = 0, ftex = 0, vbo, a_pos;
	GLint u_rect;
	bool ok = true;

	free_all_objects();
	prog = link_program(ts_vs, ts_fs);
	if (!expect_u32("texstream: program linked", prog ? 1u : 0u, 1u))
		return -1;
	glUseProgram(prog);
	glUniform1i(glGetUniformLocation(prog, "u_tex"), 0);
	u_rect = glGetUniformLocation(prog, "u_rect");
	a_pos = (GLuint)glGetAttribLocation(prog, "a_pos");

	glActiveTexture(GL_TEXTURE0);
	glGenTextures(1, &ftex);
	glBindTexture(GL_TEXTURE_2D, ftex);
	glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, TW, TH, 0, GL_RGBA, GL_UNSIGNED_BYTE, NULL);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
	glGenFramebuffers(1, &fbo);
	glBindFramebuffer(GL_FRAMEBUFFER, fbo);
	glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, ftex, 0);
	if (!expect_u32("texstream: framebuffer complete", glCheckFramebufferStatus(GL_FRAMEBUFFER),
			GL_FRAMEBUFFER_COMPLETE)) {
		ok = false;
		goto out;
	}
	vbo = upload_vbo(quad, sizeof(quad));
	glVertexAttribPointer(a_pos, 2, GL_FLOAT, GL_FALSE, 0, (const void *)0);
	glEnableVertexAttribArray(a_pos);
	glDisable(GL_SCISSOR_TEST);
	glDisable(GL_CULL_FACE);
	glDisable(GL_BLEND);
	glDisable(GL_DEPTH_TEST);
	glDisable(GL_STENCIL_TEST);
	glDisable(GL_DITHER);
	glColorMask(GL_TRUE, GL_TRUE, GL_TRUE, GL_TRUE);
	glClearColor(0.0f, 0.0f, 0.0f, 1.0f);
	glPixelStorei(GL_UNPACK_ALIGNMENT, 4);
	glPixelStorei(GL_PACK_ALIGNMENT, 4);

	for (int load = 0; load < TS_LOADS; load++)
		ok &= ts_load(load, u_rect);

	glEnable(GL_DITHER);
	glDisableVertexAttribArray(a_pos);
	glBindBuffer(GL_ARRAY_BUFFER, 0);
	glDeleteBuffers(1, &vbo);
out:
	glBindFramebuffer(GL_FRAMEBUFFER, 0);
	glDeleteFramebuffers(1, &fbo);
	glBindTexture(GL_TEXTURE_2D, 0);
	glDeleteTextures(1, &ftex);
	glViewport(0, 0, TW, TH);
	glUseProgram(0);
	glDeleteProgram(prog);
	return ok ? 0 : -1;
}
