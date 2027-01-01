/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* gl_test case 271 (prvariants): the ES 3.00 programs of arms e and f, and the
 * frames arm g draws before its sweep, and arm h's layers and depth read-back.
 * Included by gl_test.c, which holds the case.
 *
 * Arms e and f both take case 217's vertices (cuv_attribs: position, colour, uv = 1) and
 * hand on the same six components as color_uv.vert, so a layer fills as much
 * parameter memory as in the other arms.
 *
 *   e  one uvec4 output. A vertex colour holds whole numbers up to 65535,
 *      exact in a float; the half added before the conversion takes up the
 *      rounding of the interpolation.
 *   f  two outputs: the colour, and at attachment 1 its complement, which
 *      differs from it in every channel. */
static const char prv_es300_vs_src[] =
	"#version 300 es\n"
	"layout(location = 0) in highp vec4 a_pos;\n"
	"layout(location = 1) in highp vec4 a_color;\n"
	"layout(location = 2) in highp vec2 a_uv;\n"
	"out highp vec4 v_color;\n"
	"out highp vec2 v_uv;\n"
	"void main()\n"
	"{\n"
	"    gl_Position = a_pos;\n"
	"    v_color = a_color;\n"
	"    v_uv = a_uv;\n"
	"}\n";

static const char prv_uint_fs_src[] =
	"#version 300 es\n"
	"precision highp float;\n"
	"in highp vec4 v_color;\n"
	"in highp vec2 v_uv;\n"
	"layout(location = 0) out highp uvec4 o_v;\n"
	"void main()\n"
	"{\n"
	"    o_v = uvec4(v_color * vec4(v_uv, 1.0, 1.0) + 0.5);\n"
	"}\n";

static const char prv_two_fs_src[] =
	"#version 300 es\n"
	"precision highp float;\n"
	"in highp vec4 v_color;\n"
	"in highp vec2 v_uv;\n"
	"layout(location = 0) out highp vec4 o_first;\n"
	"layout(location = 1) out highp vec4 o_second;\n"
	"void main()\n"
	"{\n"
	"    vec4 c = v_color * vec4(v_uv, 1.0, 1.0);\n"
	"    o_first = c;\n"
	"    o_second = vec4(1.0 - c.rgb, 1.0);\n"
	"}\n";

static GLuint prv_uint_program(void)
{
	return link_program(prv_es300_vs_src, prv_uint_fs_src);
}

static GLuint prv_two_program(void)
{
	return link_program(prv_es300_vs_src, prv_two_fs_src);
}

/* Arm g: the sweep's target gets its SPM scratch from a slot that another size
 * held in between.
 *
 * The back end keeps PR_SCRATCH_SLOTS = 4 scratches (src/pvr/backend.rs), one
 * for each size, sample count and load shader. pr_scratch_for gives a new
 * combination an empty slot, else the one whose last kick is the oldest, if that
 * kick has completed. Every frame here ends in glFinish, so all kicks have. The
 * frames, in order:
 *
 *   step 1  the target (drawn by prv_run_arm): it owns a slot
 *   step 2  PRV_REUSE_SIZES other sizes, as many as there are slots. Each takes
 *           a slot of its own, none of them one of the others', whose kicks are
 *           all newer than the target's. After the last the four hold all
 *           slots: the target's is gone, whatever the slots held at the start
 *   step 3  the target again: no slot has its size and none is empty, so it
 *           takes over the oldest, the first other size's. That slot's constants
 *           and DMA data are rewritten in place; its memory is too small for the
 *           target and is replaced
 *
 * The sizes differ from each other, from the window's and from the target in
 * their scratch dwords (even widths: width x height), so the size of the last
 * filled scratch tells whether the last kick got one of its own. */
#define PRV_REUSE_SIZES 4u
static const uint16_t prv_reuse_wh[PRV_REUSE_SIZES][2] = { { 96, 80 }, { 128, 96 }, { 160, 112 }, { 192, 128 } };

/* Did the last kick get a w x h scratch (RGBA8, one sample, w even)? Says so if
 * not. With the knob off no kick has one and nothing is asked. */
static bool prv_reuse_has_scratch(const char *step, uint32_t w, uint32_t h)
{
	struct pvr_backend_pr_scratch s;
	int rc;

	if (!pvr_render_partial_render)
		return true;
	rc = pvr_backend_pr_scratch_peek(0xff000000u, &s);
	if (rc == 0 && s.dwords == w * h)
		return true;
	pr_info("gl_test: prvariants: arm g: %s: the %ux%u kick got no scratch of its size (want %u dwords, last filled %u, rc %d); the sweep was not run\n",
		step, w, h, w * h, rc ? 0u : s.dwords, rc);
	return false;
}

/* No GL error, fence timeout, GPU recovery or driver's stop in the arm so far.
 * After one the caller's own checks end the arm. */
static bool prv_reuse_sound(uint32_t tmo0, uint32_t hwr0, bool gl_ok)
{
	uint32_t c[9];

	pvr_render_fl_counters(c);
	return gl_ok && c[7] == 0 && pvr_backend_wait_timeouts() == tmo0 && pvr_render_hwr_recoveries() == hwr0;
}

/* One layer over a clear into the bound w x h framebuffer, finished; then as
 * prv_reuse_sound. */
static bool prv_reuse_frame(uint32_t w, uint32_t h, uint32_t tmo0, uint32_t hwr0, bool *gl_ok)
{
	glViewport(0, 0, (GLsizei)w, (GLsizei)h);
	glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
	glDrawArrays(GL_TRIANGLES, 0, 6);
	glFinish();
	*gl_ok = check_gl_error("prvariants arm g") && *gl_ok;
	return prv_reuse_sound(tmo0, hwr0, *gl_ok);
}

/* Steps 2 and 3, after step 1's frame into `fbo` (w x h), with the sweep's
 * program, vertices and state bound; `fbo` is bound again on return. True when
 * every kick got a scratch of its size: the sweep may run. */
static bool prv_reuse_slot(GLuint fbo, uint32_t w, uint32_t h, uint32_t tmo0, uint32_t hwr0, bool *gl_ok)
{
	bool ok = prv_reuse_sound(tmo0, hwr0, *gl_ok) &&
		  prv_reuse_has_scratch("step 1 (the target's first frame)", w, h);

	for (uint32_t i = 0; ok && i < PRV_REUSE_SIZES; i++) {
		const uint32_t sw = prv_reuse_wh[i][0], sh = prv_reuse_wh[i][1];
		GLuint sfbo, stex, srb;

		glGenTextures(1, &stex);
		glBindTexture(GL_TEXTURE_2D, stex);
		glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, (GLsizei)sw, (GLsizei)sh, 0, GL_RGBA, GL_UNSIGNED_BYTE, NULL);
		glGenRenderbuffers(1, &srb);
		glBindRenderbuffer(GL_RENDERBUFFER, srb);
		glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT16, (GLsizei)sw, (GLsizei)sh);
		glGenFramebuffers(1, &sfbo);
		glBindFramebuffer(GL_FRAMEBUFFER, sfbo);
		glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, stex, 0);
		glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, srb);
		/* an incomplete one is a GL error at its clear */
		ok = prv_reuse_frame(sw, sh, tmo0, hwr0, gl_ok) &&
		     prv_reuse_has_scratch("step 2 (the other sizes)", sw, sh);
		glBindFramebuffer(GL_FRAMEBUFFER, fbo);
		glDeleteFramebuffers(1, &sfbo);
		glDeleteRenderbuffers(1, &srb);
		glDeleteTextures(1, &stex);
	}
	glViewport(0, 0, (GLsizei)w, (GLsizei)h);
	ok = ok && prv_reuse_frame(w, h, tmo0, hwr0, gl_ok) &&
	     prv_reuse_has_scratch("step 3 (the target again)", w, h);
	if (ok)
		pr_info("gl_test: prvariants: arm g: sizes before the sweep: %ux%u, %ux%u, %ux%u, %ux%u, %ux%u, %ux%u: %s\n", w, h,
			prv_reuse_wh[0][0], prv_reuse_wh[0][1], prv_reuse_wh[1][0], prv_reuse_wh[1][1], prv_reuse_wh[2][0],
			prv_reuse_wh[2][1], prv_reuse_wh[3][0], prv_reuse_wh[3][1], w, h,
			pvr_render_partial_render ? "each kick got a scratch of its size" :
						    "no scratch (the partial-render knob is off)");
	return ok;
}

/* Arm h: a framebuffer of a 16-bit depth texture and nothing else. Its kick
 * stores no colour and gets no partial-render state; the driver queues a byte
 * copy of its 3D command as the 3D_PR. What the partial render has to keep is the
 * depth, and the arm reads that back.
 *
 * The target is a grid of 8x8 cells of 128x128. One frame, in the order drawn:
 *
 *   opening  a quad on every cell, at the cell's own depth; on a "late" cell at a
 *            depth behind all others
 *   filler   the sweep's layers, 512x512, at scrambled depths behind every cell's
 *            own depth and in front of the late cells' opening. They take up the
 *            parameter memory and leave the bottom row of cells alone
 *   closing  a quad on every late cell, at the cell's own depth
 *
 * Memory runs out in the filler, so the opening is before the partial render and
 * the closing after it. The depth left is each cell's own, whatever the
 * number of layers, and no cell keeps it if its side of the partial render is
 * lost:
 *
 *   early       half the cells above the bottom row: the opening is nearest.
 *               Lost, a filler layer or the clear is left
 *   early only  the bottom row: nothing else covers it. Lost, the clear is left
 *   late        the other half: the closing is nearest. Lost, a filler layer or
 *               the far opening is left
 *
 * Every frame leaves the same picture, so one that was not stored at all would
 * pass on the frame before it. A frame of its own therefore clears the texture to
 * depth 0 first, which no cell has (prv_depth_clear).
 *
 * Depths are in counts of 65535, the texture's. A cell's own are 256 apart, the
 * filler's 5, and the three ranges are 4000 apart. */
#define PRV_DEPTH_GRID    8u
#define PRV_DEPTH_CELL    128u
#define PRV_DEPTH_OPENING (PRV_DEPTH_GRID * PRV_DEPTH_GRID)
#define PRV_DEPTH_CLOSING 28u /* the late cells: 4 in each of 7 rows */
#define PRV_DEPTH_RECT    512u
#define PRV_DEPTH_TOL     16u /* counts a right depth may be off: the store's rounding */
#define PRV_DEPTH_QUADS(fill) (PRV_DEPTH_OPENING + (fill) + PRV_DEPTH_CLOSING)

enum prv_depth_region { PRV_DEPTH_EARLY, PRV_DEPTH_EARLY_ONLY, PRV_DEPTH_LATE, PRV_DEPTH_REGIONS };

/* The region of the cell in column i, row j from the bottom */
static enum prv_depth_region prv_depth_region(uint32_t i, uint32_t j)
{
	return j == 0u ? PRV_DEPTH_EARLY_ONLY : (i + j) & 1u ? PRV_DEPTH_EARLY : PRV_DEPTH_LATE;
}

static uint32_t prv_depth_own(uint32_t cell) { return 4096u + 256u * cell; }          /* 4096..20224 */
static uint32_t prv_depth_filler(uint32_t rank) { return 24576u + 5u * rank; }        /* ..45036 */
static uint32_t prv_depth_far(uint32_t cell) { return 49152u + 128u * cell; }         /* ..57216 */

/* A size x size square at pixel (x0, y0) of the 1024x1024 target, `depth` counts deep */
static void prv_depth_quad(struct cuv_vertex v[6], uint32_t x0, uint32_t y0, uint32_t size, uint32_t depth)
{
	/* whole pixels: x / 512 - 1 is exact in a float */
	const float xa = (float)x0 / 512.0f - 1.0f, xb = (float)(x0 + size) / 512.0f - 1.0f;
	const float ya = (float)y0 / 512.0f - 1.0f, yb = (float)(y0 + size) / 512.0f - 1.0f;
	const float z = 2.0f * (float)depth / 65535.0f - 1.0f;

	cuv_set(&v[0], xa, ya, z, 1.0f, 1.0f, 1.0f);
	cuv_set(&v[1], xb, ya, z, 1.0f, 1.0f, 1.0f);
	cuv_set(&v[2], xa, yb, z, 1.0f, 1.0f, 1.0f);
	cuv_set(&v[3], xb, ya, z, 1.0f, 1.0f, 1.0f);
	cuv_set(&v[4], xb, yb, z, 1.0f, 1.0f, 1.0f);
	cuv_set(&v[5], xa, yb, z, 1.0f, 1.0f, 1.0f);
}

/* The PRV_DEPTH_QUADS(fill) quads: the opening, `fill` filler layers (a prime
 * number of them, 4093: the ranks 2579k mod it are distinct), the closing */
static void prv_depth_vertices(struct cuv_vertex *v, uint32_t fill)
{
	struct cuv_vertex *late = v + 6u * (PRV_DEPTH_OPENING + fill);

	for (uint32_t cell = 0; cell < PRV_DEPTH_OPENING; cell++) {
		const uint32_t i = cell % PRV_DEPTH_GRID, j = cell / PRV_DEPTH_GRID;
		const bool is_late = prv_depth_region(i, j) == PRV_DEPTH_LATE;

		prv_depth_quad(v + 6u * cell, i * PRV_DEPTH_CELL, j * PRV_DEPTH_CELL, PRV_DEPTH_CELL,
			       is_late ? prv_depth_far(cell) : prv_depth_own(cell));
		if (is_late) {
			prv_depth_quad(late, i * PRV_DEPTH_CELL, j * PRV_DEPTH_CELL, PRV_DEPTH_CELL, prv_depth_own(cell));
			late += 6;
		}
	}
	for (uint32_t k = 0; k < fill; k++)
		prv_depth_quad(v + 6u * (PRV_DEPTH_OPENING + k), (k * 173u) % 512u, PRV_DEPTH_CELL + (k * 97u) % 384u,
			       PRV_DEPTH_RECT, prv_depth_filler((k * 2579u) % fill));
}

/* The clear of the frame, after one that leaves depth 0 in the texture: a tile the
 * frame does not store keeps it, and one that is loaded in place of cleared has
 * nothing in front of it */
static void prv_depth_clear(void)
{
	glClearDepthf(0.0f);
	glClear(GL_DEPTH_BUFFER_BIT);
	glFinish();
	glClearDepthf(1.0f);
	glClear(GL_DEPTH_BUFFER_BIT);
}

/* The frame with the first n of the buffer's `fill` filler layers */
static void prv_depth_draw(uint32_t n, uint32_t fill)
{
	glDrawArrays(GL_TRIANGLES, 0, (GLsizei)((PRV_DEPTH_OPENING + n) * 6u));
	glDrawArrays(GL_TRIANGLES, (GLint)((PRV_DEPTH_OPENING + fill) * 6u), (GLsizei)(PRV_DEPTH_CLOSING * 6u));
}

/* The read-back's program: a texel's depth in counts of 65535, its high byte in
 * red and its low byte in green. Blue and alpha are 1: a pixel that was drawn. */
static const char prv_depth_fs_src[] =
	"#version 100\n"
	"precision highp float;\n"
	"varying highp vec2 v_uv;\n"
	"uniform highp sampler2D u_tex;\n"
	"void main()\n"
	"{\n"
	"    float v = floor(texture2D(u_tex, v_uv).r * 65535.0 + 0.5);\n"
	"    float hi = floor(v / 256.0);\n"
	"    gl_FragColor = vec4(hi / 255.0, (v - 256.0 * hi) / 255.0, 1.0, 1.0);\n"
	"}\n";

static GLuint prv_depth_program(void)
{
	return link_program(gl_test_uv_vs_src, prv_depth_fs_src);
}

/* A w x h depth texture, bound, sampled texel for texel */
static GLuint prv_depth_texture(uint32_t w, uint32_t h)
{
	GLuint t;

	glGenTextures(1, &t);
	glBindTexture(GL_TEXTURE_2D, t);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
	glTexImage2D(GL_TEXTURE_2D, 0, depth_target_format(GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT), (GLsizei)w,
		     (GLsizei)h, 0, GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT, NULL);
	return t;
}

/* Compares a read-back (PRV_DEPTH_GRID x PRV_DEPTH_CELL pixels a side, bottom row
 * first) with the cells' own depths. Prints how many pixels differ, by
 * region, and for a mismatch what the wrong ones hold; true when none differs. */
static bool prv_depth_judge(const uint32_t *px, const char *when)
{
	const uint32_t side = PRV_DEPTH_GRID * PRV_DEPTH_CELL;
	uint32_t bad[PRV_DEPTH_REGIONS] = { 0, 0, 0 }, total = 0, first = 0, got0 = 0, want0 = 0;
	uint32_t clear = 0, filler = 0, far = 0, stale = 0, undrawn = 0;

	for (uint32_t i = 0; i < side * side; i++) {
		const uint32_t cx = (i % side) / PRV_DEPTH_CELL, cy = (i / side) / PRV_DEPTH_CELL;
		const uint32_t want = prv_depth_own(cy * PRV_DEPTH_GRID + cx);
		const uint32_t got = ((px[i] & 255u) << 8) | ((px[i] >> 8) & 255u);
		const bool drawn = px[i] >> 16 == 0xffffu;

		if (drawn && got + PRV_DEPTH_TOL >= want && got <= want + PRV_DEPTH_TOL)
			continue;
		if (!total++) {
			first = i;
			got0 = px[i];
			want0 = want;
		}
		bad[prv_depth_region(cx, cy)]++;
		undrawn += !drawn;
		stale += drawn && got <= PRV_DEPTH_TOL;
		clear += drawn && got >= 65535u - PRV_DEPTH_TOL;
		filler += drawn && got >= 24576u - PRV_DEPTH_TOL && got <= 45036u + PRV_DEPTH_TOL;
		far += drawn && got >= 49152u - PRV_DEPTH_TOL && got <= 57216u + PRV_DEPTH_TOL;
	}
	pr_info("gl_test: prvariants: arm h: %s: %u of %u pixels differ in depth: early %u, early only %u, late %u\n", when,
		total, side * side, bad[PRV_DEPTH_EARLY], bad[PRV_DEPTH_EARLY_ONLY], bad[PRV_DEPTH_LATE]);
	if (total)
		pr_info("gl_test: prvariants: arm h: %s: the wrong pixels hold: the clear %u, a filler layer %u, a late cell's opening %u, the frame before (0) %u, not drawn by the read-back %u, other %u; first at (%u,%u) from the bottom left: got %u want %u (of 65535), word 0x%08x\n",
			when, clear, filler, far, stale, undrawn, total - clear - filler - far - stale - undrawn, first % side,
			first / side, ((got0 & 255u) << 8) | ((got0 >> 8) & 255u), want0, got0);
	return total == 0;
}

/* Samples the depth texture into `fbo` (RGBA8, as large) in a frame of its own,
 * two triangles, reads that back into px and judges it. Leaves `fbo` bound and
 * the sweep's program, attributes and depth test to be set again. */
static bool prv_depth_compare(GLuint fbo, GLuint prog, GLuint depth, uint32_t *px, const char *when)
{
	const GLsizei side = (GLsizei)(PRV_DEPTH_GRID * PRV_DEPTH_CELL);

	glBindFramebuffer(GL_FRAMEBUFFER, fbo);
	glViewport(0, 0, side, side);
	glDisable(GL_DEPTH_TEST);
	glClearColor(0, 0, 0, 0);
	glClear(GL_COLOR_BUFFER_BIT);
	dst_sample(prog, depth);
	glBindTexture(GL_TEXTURE_2D, 0);
	glFinish();
	memset(px, 0, (size_t)side * (size_t)side * sizeof(px[0])); /* a read-back that fails leaves zeros */
	glReadPixels(0, 0, side, side, GL_RGBA, GL_UNSIGNED_BYTE, px);
	return prv_depth_judge(px, when);
}
