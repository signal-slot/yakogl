// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
/* ---- case 278: a draw with 16 separate vertex streams (streams16) ----------
 * Included by gl_test.c after the other .inc cases (it uses that file's static
 * helpers and is built wherever gl_test.c is, with no build-file change).
 *
 * The i.MX 8M Nano's GPU reports 8 vertex streams while the back end programs
 * up to 16, and this case was written because no board run had then drawn with
 * more than 8. It draws with 16. The i.MX 8M Nano EVK has since passed it
 * (docs/notes/imx8mn-gc-differences.md, 4.2).
 *
 * A 4x4 grid of 16x16 cells on the 64x64 target, six vertices a cell, cell 0
 * at the bottom left. The vertex shader reads the 16 attributes a_pos and a1
 * to a15 (locations 0 to 15) and gives cell k the colour of attribute k
 * (a_pos.z is the cell's number; cell 0's colour is blue, made of a_pos.w).
 * Cell k's colour is (17*((5k)%16), 17k, 17(15-k), 255), so a stream that
 * reads another stream's data, or nothing, shows as a wrong cell.
 *
 *   buffers    each attribute in a buffer object of its own, 4 floats, fetched
 *              in place: a_pos at stride 16, a_k at stride 16 + 4k, the value
 *              at offset 0 and 1.0 in the padding. Buffer k holds cell k's
 *              colour at cell k's six vertices and (1,1,1,1) elsewhere.
 *   constants  only a_pos enabled; a1 to a15 are glVertexAttrib4fv values (a
 *              constant takes a stream of its own too).
 *
 * Both draws must give the same picture. All 4096 pixels of each are compared
 * with a tolerance of 1, and every wrong cell is printed with its colour.
 *
 * tests/gc_streams16.rs checks on the host that both draws emit 16 streams;
 * it reads this file's two shader strings.
 *
 * PASS: the program links, no GL error, no wrong pixel in either draw. Every
 * GPU. Not in the set; by number.
 * ------------------------------------------------------------------------- */
#define S16_N    16u
#define S16_CELL 16u                    /* pixels a cell, each way */
#define S16_NV   (S16_N * 6u)
#define S16_TOL  1

static const char s16_vs[] =
	"attribute vec4 a_pos;\n"
	"attribute vec4 a1;\n"
	"attribute vec4 a2;\n"
	"attribute vec4 a3;\n"
	"attribute vec4 a4;\n"
	"attribute vec4 a5;\n"
	"attribute vec4 a6;\n"
	"attribute vec4 a7;\n"
	"attribute vec4 a8;\n"
	"attribute vec4 a9;\n"
	"attribute vec4 a10;\n"
	"attribute vec4 a11;\n"
	"attribute vec4 a12;\n"
	"attribute vec4 a13;\n"
	"attribute vec4 a14;\n"
	"attribute vec4 a15;\n"
	"varying vec4 col;\n"
	"void main() {\n"
	"    gl_Position = vec4(a_pos.xy, 0.0, 1.0);\n"
	"    col = vec4(0.0, 0.0, a_pos.w, 1.0) * max(0.0, 1.0 - abs(a_pos.z));\n"
	"    col += a1 * max(0.0, 1.0 - abs(a_pos.z - 1.0));\n"
	"    col += a2 * max(0.0, 1.0 - abs(a_pos.z - 2.0));\n"
	"    col += a3 * max(0.0, 1.0 - abs(a_pos.z - 3.0));\n"
	"    col += a4 * max(0.0, 1.0 - abs(a_pos.z - 4.0));\n"
	"    col += a5 * max(0.0, 1.0 - abs(a_pos.z - 5.0));\n"
	"    col += a6 * max(0.0, 1.0 - abs(a_pos.z - 6.0));\n"
	"    col += a7 * max(0.0, 1.0 - abs(a_pos.z - 7.0));\n"
	"    col += a8 * max(0.0, 1.0 - abs(a_pos.z - 8.0));\n"
	"    col += a9 * max(0.0, 1.0 - abs(a_pos.z - 9.0));\n"
	"    col += a10 * max(0.0, 1.0 - abs(a_pos.z - 10.0));\n"
	"    col += a11 * max(0.0, 1.0 - abs(a_pos.z - 11.0));\n"
	"    col += a12 * max(0.0, 1.0 - abs(a_pos.z - 12.0));\n"
	"    col += a13 * max(0.0, 1.0 - abs(a_pos.z - 13.0));\n"
	"    col += a14 * max(0.0, 1.0 - abs(a_pos.z - 14.0));\n"
	"    col += a15 * max(0.0, 1.0 - abs(a_pos.z - 15.0));\n"
	"}\n";

static const char s16_fs[] =
	"precision mediump float;\n"
	"varying vec4 col;\n"
	"void main() {\n"
	"    gl_FragColor = col;\n"
	"}\n";

/* room for the widest buffer, a15's: 4 + 15 floats a vertex */
static float s16_data[S16_NV * (4u + S16_N - 1u)];

/* cell k's colour, as bytes R, G, B, A */
static void s16_code(uint32_t k, uint8_t c[4])
{
	c[0] = (uint8_t)(17u * ((5u * k) % 16u));
	c[1] = (uint8_t)(17u * k);
	c[2] = (uint8_t)(17u * (15u - k));
	c[3] = 255u;
}

static void s16_codef(uint32_t k, float f[4])
{
	uint8_t c[4];

	s16_code(k, c);
	for (int i = 0; i < 4; i++)
		f[i] = (float)c[i] / 255.0f;
}

/* Attribute k's buffer contents in s16_data; returns the floats a vertex. */
static uint32_t s16_fill(uint32_t k)
{
	static const uint8_t corner[6][2] = { { 0, 0 }, { 1, 0 }, { 0, 1 }, { 0, 1 }, { 1, 0 }, { 1, 1 } };
	const uint32_t step = 4u + k; /* a_pos (k = 0): 4 */

	for (uint32_t v = 0; v < S16_NV; v++) {
		float *p = &s16_data[v * step];
		const uint32_t cell = v / 6u;

		for (uint32_t i = 0; i < step; i++)
			p[i] = 1.0f;
		if (k == 0u) {
			p[0] = -1.0f + 0.5f * (float)(cell % 4u + corner[v % 6u][0]);
			p[1] = -1.0f + 0.5f * (float)(cell / 4u + corner[v % 6u][1]);
			p[2] = (float)cell;
		} else if (cell == k) {
			s16_codef(k, p);
		}
	}
	return step;
}

/* Read the whole target back and compare it; returns the wrong pixels. GL's
 * row order: row 0 is the bottom, where cells 0 to 3 are. */
static uint32_t s16_compare(const char *draw)
{
	uint32_t bad[S16_N] = { 0 }, got[S16_N] = { 0 }, at[S16_N] = { 0 }, total = 0;

	glPixelStorei(GL_PACK_ALIGNMENT, 4);
	glReadPixels(0, 0, TW, TH, GL_RGBA, GL_UNSIGNED_BYTE, s_rows);
	for (uint32_t y = 0; y < TH; y++)
		for (uint32_t x = 0; x < TW; x++) {
			const uint32_t k = (y / S16_CELL) * 4u + x / S16_CELL;
			uint8_t c[4];

			s16_code(k, c);
			if (chan_diff(s_rows[y * TW + x], rgba_u32(c[0], c[1], c[2], c[3])) <= S16_TOL)
				continue;
			if (!bad[k]) {
				got[k] = s_rows[y * TW + x];
				at[k] = y * TW + x;
			}
			bad[k]++;
			total++;
		}
	for (uint32_t k = 0; k < S16_N; k++) {
		uint8_t c[4];

		if (!bad[k])
			continue;
		s16_code(k, c);
		pr_info("gl_test: streams16: %s draw: cell %u wrong, %u px, first (%u,%u) = 0x%08x want 0x%08x\n",
			draw, k, bad[k], at[k] % TW, at[k] / TW, (unsigned)got[k],
			(unsigned)rgba_u32(c[0], c[1], c[2], c[3]));
	}
	return total;
}

static int case_streams16(void)
{
	GLuint vs, fs, prog = 0, vbo[S16_N] = { 0 };
	GLint linked = 0;
	bool ok = true;

	free_all_objects();
	while (glGetError() != GL_NO_ERROR)
		;
	vs = compile(GL_VERTEX_SHADER, s16_vs);
	fs = compile(GL_FRAGMENT_SHADER, s16_fs);
	if (vs && fs) {
		prog = glCreateProgram();
		glAttachShader(prog, vs);
		glAttachShader(prog, fs);
		glBindAttribLocation(prog, 0, "a_pos");
		for (uint32_t k = 1; k < S16_N; k++) {
			char name[8];

			snprintf(name, sizeof(name), "a%u", (unsigned)k);
			glBindAttribLocation(prog, k, name);
		}
		glLinkProgram(prog);
		glGetProgramiv(prog, GL_LINK_STATUS, &linked);
	}
	/* check 1 */
	if (!expect_u32("streams16: program linked", linked ? 1u : 0u, 1u))
		return -1;
	glUseProgram(prog);

	glGenBuffers(S16_N, vbo);
	for (uint32_t k = 0; k < S16_N; k++) {
		const GLsizei stride = (GLsizei)(s16_fill(k) * sizeof(float));

		glBindBuffer(GL_ARRAY_BUFFER, vbo[k]);
		glBufferData(GL_ARRAY_BUFFER, (GLsizeiptr)stride * S16_NV, s16_data, GL_STATIC_DRAW);
		glVertexAttribPointer(k, 4, GL_FLOAT, GL_FALSE, stride, (const void *)0);
		glEnableVertexAttribArray(k);
	}

	glViewport(0, 0, TW, TH);
	glDisable(GL_SCISSOR_TEST);
	glDisable(GL_CULL_FACE);
	glDisable(GL_BLEND);
	glDisable(GL_DEPTH_TEST);
	glDisable(GL_STENCIL_TEST);
	glColorMask(GL_TRUE, GL_TRUE, GL_TRUE, GL_TRUE);
	glClearColor(0.0f, 0.0f, 0.0f, 0.0f);

	glClear(GL_COLOR_BUFFER_BIT);
	glDrawArrays(GL_TRIANGLES, 0, S16_NV);
	/* check 2 */
	ok &= expect_u32("streams16: buffers: wrong pixels", s16_compare("buffers"), 0);

	for (uint32_t k = 1; k < S16_N; k++) {
		float f[4];

		glDisableVertexAttribArray(k);
		s16_codef(k, f);
		glVertexAttrib4fv(k, f);
	}
	glClear(GL_COLOR_BUFFER_BIT);
	glDrawArrays(GL_TRIANGLES, 0, S16_NV);
	/* check 3 */
	ok &= expect_u32("streams16: constants: wrong pixels", s16_compare("constants"), 0);
	/* check 4 */
	ok &= expect_u32("streams16: error after the draws", glGetError(), GL_NO_ERROR);

	glDisableVertexAttribArray(0);
	for (uint32_t k = 1; k < S16_N; k++)
		glVertexAttrib4f(k, 0.0f, 0.0f, 0.0f, 1.0f);
	glBindBuffer(GL_ARRAY_BUFFER, 0);
	glDeleteBuffers(S16_N, vbo);
	glUseProgram(0);
	glDeleteProgram(prog);
	glDeleteShader(vs);
	glDeleteShader(fs);
	return ok ? 0 : -1;
}
