/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* gl_test case 271 (prvariants): the ES 3.00 programs of arms e and f, and the
 * frames arm g draws before its sweep. Included by gl_test.c, which holds the
 * case.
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
