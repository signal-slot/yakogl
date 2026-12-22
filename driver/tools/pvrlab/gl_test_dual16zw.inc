// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
/* ---- a dual16 sample-mask z/w case (case 264 dual16zw) ---------------------
 * Case body, wired in: gl_test.c includes this file after gl_test_vsfscost.inc
 * and gives case_dual16zw the number 264. Everything here is static and uses
 * gl_test.c's helpers (link_program, read_topdown, expect_px, fma_rgba,
 * check_gl_error, TW, TH).
 *
 * dual16-study H3 (docs/notes/stm32mp257f-dk-p9.md): the GC8000 on the ST row
 * may read SH_DUAL16_SAMPLEMASK_ZW state (the dual16 shader config, lane-z
 * knob modes 5 and 6) as the place of the sample mask and of lanes z and w.
 * A fragment shader whose colour is a function of gl_FragCoord.z and
 * gl_FragCoord.w, with the arithmetic of both a product and a mad on them,
 * shows a change in lanes z / w; the same draw under GL_SAMPLE_COVERAGE and
 * GL_SAMPLE_ALPHA_TO_COVERAGE (alpha 1.0, so every sample stays covered)
 * puts the sample mask on the path too. The case is meant to run under the
 * lane-z A/B (gl_test_lane_z_ab, lane_z_arms): its rc per arm is read by name
 * from the "lane-z arm <mode> <name>: rc" lines, and the "all:" line.
 *
 * The quad has clip w = 2 and z = 1, so window z = 0.75 (the default depth
 * range) and gl_FragCoord.w = 0.5; the colour is
 *   r = z = 0.75, g = w = 0.5, b = z * w + 0.25 = 0.625 (a mad), a = 1.
 * Left half: no sample state. Right half: coverage 1.0 and alpha-to-coverage
 * on. Both halves must read the same colour. Every pixel is judged at two
 * rows, so a lane mixed up per row of the 2x2 quad shows.
 * ------------------------------------------------------------------------- */

static const char dual16zw_vs[] =
	"#version 100\n"
	"attribute vec4 a_pos;\n"
	"void main() { gl_Position = a_pos; }\n";

static const char dual16zw_fs[] =
	"#version 100\n"
	"precision highp float;\n"
	"void main() {\n"
	"  float z = gl_FragCoord.z;\n"
	"  float w = gl_FragCoord.w;\n"
	"  gl_FragColor = vec4(z, w, z * w + 0.25, 1.0);\n"
	"}\n";

/* One half of the target, as clip-space (x * 2, y * 2, 1, 2): window z 0.75, 1/w 0.5. */
static bool dual16zw_half(GLuint prog, float x0, float x1)
{
	const float v[24] = {
		x0 * 2, -2, 1, 2,   x1 * 2, -2, 1, 2,   x0 * 2, 2, 1, 2,
		x0 * 2, 2, 1, 2,    x1 * 2, -2, 1, 2,   x1 * 2, 2, 1, 2,
	};
	const GLint pos = glGetAttribLocation(prog, "a_pos");

	if (pos < 0)
		return false;
	glVertexAttribPointer((GLuint)pos, 4, GL_FLOAT, GL_FALSE, 0, v);
	glEnableVertexAttribArray((GLuint)pos);
	glDrawArrays(GL_TRIANGLES, 0, 6);
	glDisableVertexAttribArray((GLuint)pos);
	return true;
}

static int case_dual16zw(void)
{
	const uint32_t want = fma_rgba(0.75f, 0.5f, 0.625f, 1.0f);
	GLuint prog;
	bool ok = true;

	prog = link_program(dual16zw_vs, dual16zw_fs);
	if (!prog)
		return -1;
	glViewport(0, 0, TW, TH);
	glDisable(GL_BLEND);
	glDisable(GL_DEPTH_TEST);
	glDisable(GL_SAMPLE_COVERAGE);
	glDisable(GL_SAMPLE_ALPHA_TO_COVERAGE);
	glClearColor(0.0f, 0.0f, 0.0f, 1.0f);
	glClear(GL_COLOR_BUFFER_BIT);
	glUseProgram(prog);
	if (!dual16zw_half(prog, -1.0f, 0.0f))
		return -1;
	glSampleCoverage(1.0f, GL_FALSE);
	glEnable(GL_SAMPLE_COVERAGE);
	glEnable(GL_SAMPLE_ALPHA_TO_COVERAGE);
	if (!dual16zw_half(prog, 0.0f, 1.0f))
		return -1;
	glDisable(GL_SAMPLE_COVERAGE);
	glDisable(GL_SAMPLE_ALPHA_TO_COVERAGE);
	if (!check_gl_error("dual16zw"))
		return -1;
	read_topdown();
	ok &= expect_px("no sample state: z, w, z*w+0.25", TW / 4, TH / 4, want, 2);
	ok &= expect_px("no sample state, lower row", TW / 4 + 1, 3 * TH / 4 + 1, want, 2);
	ok &= expect_px("coverage 1.0 + alpha-to-coverage: z, w, z*w+0.25", 3 * TW / 4, TH / 4, want, 2);
	ok &= expect_px("coverage 1.0 + alpha-to-coverage, lower row", 3 * TW / 4 + 1, 3 * TH / 4 + 1,
			want, 2);
	glDeleteProgram(prog);
	return ok ? 0 : -1;
}
