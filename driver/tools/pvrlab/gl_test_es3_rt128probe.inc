// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
/* ---- case 255: one RGBA32UI colour target as two G32R32F planes (rt128probe) ----
 * Included by gl_test.c (after gl_test_tsprobe.inc). Uses link_program,
 * puv_quad_setup, free_all_objects, check_gl_error, gl_test_check and the
 * ES 3.0 vertex shader gl_test_es300_cube_vs_src; its fragment shader is its
 * own source. No gl_test_shaders.h change.
 *
 * The board probe of docs/notes/gc-128bit-render-targets.md ("Suggested first
 * step", "The board probe: a gl_test case") and step 6 of
 * docs/notes/gc-128bit-rt-shader.md: does the GC7000UL keep all 32 bits of a
 * negative or large integer when one RGBA32UI attachment is drawn as two
 * G32R32F tiled targets under UIF32 (Mesa's etnaviv_nir_lower_128bit path),
 * and does the 8-RT bank's second slot take the same 4x4 tiling as slot 0?
 *
 * A 16x4 RGBA32UI renderbuffer, a constant colour from a uniform (no
 * immediates), one full-window quad, read back with glReadPixels
 * (GL_RGBA_INTEGER, GL_UNSIGNED_INT) through the back end's two-plane shadow
 * (wide_target.rs: untile and join). Three draws:
 *
 *   A  (R,G,B,A) = 80000000 ffffffff 01000001 deadbeef  (above 2^24, "negative")
 *   B  (R,G,B,A) = 7fffffff 00000000 ffffff01 12345678
 *   M  A, then B again with glColorMask(R,B only): R and B words from B,
 *      G and A words from A (plane 0 mask 0b01, plane 1 mask 0b01)
 *
 * All 64 pixels of each must equal the expected words bit for bit.
 *
 * The library refuses RGBA32I/UI colour targets by name in every build.
 * This case lifts the refusal only for its own draws, through the
 * test-knobs hook gc_debug_set_rt128_probe(1) (src/vivante/debug.rs,
 * backend::KNOB_RT128_PROBE), and restores it before it returns. It needs
 * CONFIG_YAKOGL_TEST_KNOBS (the GC7000 gl_test images select it through
 * GL_TEST_KNOBS: no extra option); elsewhere, and on
 * the other GPUs and in an ES 2.0 library, it is SKIP by name. Not in the
 * regression set; by number.
 *
 * Output: detail lines, then ONE verdict line
 *
 *   gl_test: rt128probe: PASS 192/192 pixels bit-exact
 *     px(0,0) plane0 got 80000000 ffffffff want 80000000 ffffffff
 *     plane1 got 01000001 deadbeef want 01000001 deadbeef
 *
 * (the words printed are those of the first pixel that differs, of the first
 * draw that differs, "draw A|B|M"; pixel (0,0) of draw A when all match). FAIL
 * names which word changed, at which pixel: pixels moved in 16-byte pairs is
 * gl_test 44's PE fault (the slot did not honour the tiling); 01000001 read
 * as 01000000 is a 24-bit path (UIF32 not raw on an MRT plane). Plane 0 is
 * (R,G), plane 1 is (B,A).
 *
 * The CASE record of a console-less run: check 1 draws A matching (want 64), 2 B (64),
 * 3 M (64), 4 glGetError (0), 5 the framebuffer status (GL_FRAMEBUFFER_COMPLETE).
 *
 * On the i.MX8MP, or the Armadillo-X2 standing in for it (IMX8MP_BOARD=x2;
 * tools/cts/imx8mp-gltest-build.sh builds a sweep image, case alone: SEL =
 * 255 - the image's first case):
 *   IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh rt128probe-<sha> 255
 *   SEL=0 BOARD_BOOT=uboot-mmc tools/board.sh imx8mp run \
 *     $IMX8MP_IMG_OUT/rt128probe-<sha>/zephyr/zephyr.bin <logdir> rt128probe */
#if defined(GL_TEST_VIVANTE) && defined(GL_TEST_KNOBS)
extern int gc_debug_set_rt128_probe(int on);

#define RT128P_W 16u
#define RT128P_H 4u

static const char rt128p_fs_src[] =
	"#version 300 es\n"
	"precision highp float;\n"
	"precision highp int;\n"
	"uniform uvec4 u_color;\n"
	"in vec2 v_xy;\n"
	"layout(location = 0) out uvec4 o_color;\n"
	"void main()\n"
	"{\n"
	"    o_color = u_color;\n"
	"}\n";

static const uint32_t rt128p_a[4] = { 0x80000000u, 0xffffffffu, 0x01000001u, 0xdeadbeefu };
static const uint32_t rt128p_b[4] = { 0x7fffffffu, 0x00000000u, 0xffffff01u, 0x12345678u };

static void rt128p_draw(GLuint prog, const uint32_t c[4])
{
	glUniform4ui(glGetUniformLocation(prog, "u_color"), c[0], c[1], c[2], c[3]);
	glDrawArrays(GL_TRIANGLES, 0, 6);
	glFinish();
}

/* Read the target back; the number of pixels equal to `want`, and the first
 * one that is not (or -1) with the words it holds. */
static uint32_t rt128p_compare(const uint32_t want[4], int *bad, uint32_t got_bad[4])
{
	static uint32_t px[RT128P_W * RT128P_H * 4];
	uint32_t good = 0;

	memset(px, 0xa5, sizeof(px));
	glReadPixels(0, 0, RT128P_W, RT128P_H, GL_RGBA_INTEGER, GL_UNSIGNED_INT, px);
	*bad = -1;
	for (uint32_t i = 0; i < RT128P_W * RT128P_H; i++) {
		const uint32_t *p = &px[i * 4];

		if (memcmp(p, want, 16) == 0) {
			good++;
			continue;
		}
		if (*bad < 0) {
			*bad = (int)i;
			memcpy(got_bad, p, 16);
		}
	}
	return good;
}

static int rt128p_run(void)
{
	static const char *const name[3] = { "A", "B", "M" };
	const uint32_t m[4] = { rt128p_b[0], rt128p_a[1], rt128p_b[2], rt128p_a[3] };
	const uint32_t *want[3] = { rt128p_a, rt128p_b, m };
	uint32_t good[3] = { 0, 0, 0 }, got_bad[3][4] = { { 0 } };
	int bad[3] = { -1, -1, -1 };
	GLuint prog, fbo = 0, rbo = 0;
	GLenum status, err;
	bool ok = true;
	uint32_t total = 0;
	int first = -1;

	free_all_objects();
	prog = link_program(gl_test_es300_cube_vs_src, rt128p_fs_src);
	if (!prog)
		return -1;
	glGenRenderbuffers(1, &rbo);
	glBindRenderbuffer(GL_RENDERBUFFER, rbo);
	glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA32UI, RT128P_W, RT128P_H);
	glGenFramebuffers(1, &fbo);
	glBindFramebuffer(GL_FRAMEBUFFER, fbo);
	glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rbo);
	status = glCheckFramebufferStatus(GL_FRAMEBUFFER);
	if (!gl_test_check(status == GL_FRAMEBUFFER_COMPLETE, status, GL_FRAMEBUFFER_COMPLETE)) {
		pr_info("gl_test: rt128probe: FAIL (framebuffer status 0x%x, RGBA32UI not accepted)\n", (unsigned)status);
		ok = false;
		goto out;
	}
	glViewport(0, 0, RT128P_W, RT128P_H);
	glUseProgram(prog);
	puv_quad_setup();
	while (glGetError() != GL_NO_ERROR)
		;

	rt128p_draw(prog, rt128p_a);
	good[0] = rt128p_compare(rt128p_a, &bad[0], got_bad[0]);
	rt128p_draw(prog, rt128p_b);
	good[1] = rt128p_compare(rt128p_b, &bad[1], got_bad[1]);
	rt128p_draw(prog, rt128p_a);
	glColorMask(GL_TRUE, GL_FALSE, GL_TRUE, GL_FALSE);
	rt128p_draw(prog, rt128p_b);
	glColorMask(GL_TRUE, GL_TRUE, GL_TRUE, GL_TRUE);
	good[2] = rt128p_compare(m, &bad[2], got_bad[2]);
	err = glGetError();

	for (int d = 0; d < 3; d++) {
		total += good[d];
		ok &= gl_test_check(good[d] == RT128P_W * RT128P_H, good[d], RT128P_W * RT128P_H);
		if (bad[d] >= 0 && first < 0)
			first = d;
	}
	ok &= gl_test_check(err == GL_NO_ERROR, err, GL_NO_ERROR);
	for (int d = 0; d < 3; d++)
		if (bad[d] >= 0)
			pr_info("gl_test:   rt128probe draw %s: %u of %u pixels bit-exact, first bad px(%d,%d)\n", name[d], good[d],
				RT128P_W * RT128P_H, bad[d] % (int)RT128P_W, bad[d] / (int)RT128P_W);
	{
		/* the words of the verdict: the first bad pixel, else pixel (0,0) of draw A */
		const int d = first < 0 ? 0 : first;
		const int at = first < 0 ? 0 : bad[d];
		uint32_t got[4];

		if (first < 0) {
			memcpy(got, want[0], 16);
		} else {
			memcpy(got, got_bad[d], 16);
		}
		pr_info("gl_test: rt128probe: %s %u/%u pixels bit-exact (%s draw %s%s)\n"
			"gl_test:   px(%d,%d) plane0 got %08x %08x want %08x %08x\n"
			"gl_test:   px(%d,%d) plane1 got %08x %08x want %08x %08x\n",
			ok ? "PASS" : "FAIL", total, 3u * RT128P_W * RT128P_H, first < 0 ? "pixel (0,0) of" : "first bad pixel of", name[d],
			err == GL_NO_ERROR ? "" : ", GL error", at % (int)RT128P_W, at / (int)RT128P_W, got[0], got[1], want[d][0],
			want[d][1], at % (int)RT128P_W, at / (int)RT128P_W, got[2], got[3], want[d][2], want[d][3]);
	}
out:
	glBindFramebuffer(GL_FRAMEBUFFER, 0);
	glDeleteFramebuffers(1, &fbo);
	glDeleteRenderbuffers(1, &rbo);
	glUseProgram(0);
	glDeleteProgram(prog);
	return ok ? 0 : -1;
}
#endif /* GL_TEST_VIVANTE && GL_TEST_KNOBS */

static int case_rt128probe(void)
{
#if !defined(GL_TEST_VIVANTE)
	pr_info("gl_test: case 255 rt128probe: SKIP (the two-plane RGBA32 target is the GC7000's)\n");
	return -3;
#elif !defined(GL_TEST_KNOBS)
	pr_info("gl_test: case 255 rt128probe: SKIP (the probe switch needs CONFIG_YAKOGL_TEST_KNOBS)\n");
	return -3;
#else
	const char *ver = (const char *)glGetString(GL_VERSION);
	int rc, was;

	if (!ver || strncmp(ver, "OpenGL ES 2.", 12) == 0) {
		pr_info("gl_test: case 255 rt128probe: SKIP (an ES 2.0 library has no RGBA32UI target)\n");
		return -3;
	}
	was = gc_debug_set_rt128_probe(1);
	rc = rt128p_run();
	gc_debug_set_rt128_probe(was);
	return rc;
#endif
}
