// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
/* ---- case 253: arithmetic that reads uniforms in place (sharedsrc) ----------
 * Issue #29205. The PowerVR compiler reads a uniform (a shared register)
 * directly from the source slots s0, s2 and s3, as Mesa's pco does
 * (ref_src_map_valid), and moves it into a temporary only for another slot.
 * Before, it moved every uniform an arithmetic operation read. The host tests
 * (tests/pvr_shared_operand.rs) show the encoding names the uniform in those
 * slots and the byte model computes the right values; this case asks the
 * silicon.
 *
 * Five programs, each drawn twice over the whole 64x64 target: once with the
 * vertex shader doing the arithmetic (the fragment shader passes the colour
 * on), once with the fragment shader doing it (the vertex shader passes the
 * inputs on). The inputs are a constant attribute k (the same at every
 * vertex, so the varying is exact) and three uniforms. Each program writes
 * four results, one a channel, and the centre pixel is compared with them,
 * tolerance 2 a channel. The operations and where the uniform sits:
 *
 *   add    fadd  u + k (s0), k + u (swapped into s0); fmul u * k, k * u
 *   mad    fmad  u * k + k (s0), k * u + k (swapped into s0), k * k + u (s2),
 *                u * u + k (one in s0, the other moved)
 *   fn     frcp, frsq, fexp, flog of a uniform (s0)
 *   sel    min (s0), max (s3), a select between two uniforms (s0, s3), a
 *          compare against a uniform
 *   int    iadd, imul, and/or/xor, an integer select with uniform operands
 *
 *   uniforms  u_a = (0.5, 0.125, 0.25, 0.0625)  u_b = (4, 16, -2, 16)
 *             u_i = (40, 3, 0x0f, 0x30)          k = (0.25, 0.5, 0.75, 2.0)
 *   program  R              G              B              A
 *   add      0.75   (191)   0.625  (159)   0.1875 (48)    0.125  (32)
 *   mad      0.625  (159)   0.8125 (207)   0.375  (96)    0.3125 (80)
 *   fn       0.25   (64)    0.25   (64)    0.25   (64)    1.0    (255)
 *   sel      0.25   (64)    0.5    (128)   0.125  (32)    1.0    (255)
 *   int      100/255 (100)  90/255 (90)    110/255 (110)  30/255 (30)
 *
 * (int: n = ivec4(k * (240, 60, 80, 45)) = (60, 30, 60, 90); 40 + 60, 3 * 30,
 * (0x0f & 60) | (90 ^ 0x30), and 60 < 40 ? 3 : 30.) The fragment shader
 * variant gets k as a varying and works on it in highp.
 *
 * Output: one `gl_test:   sharedsrc: <program> <vs|fs> (32,32) = ...` line
 * per draw (10), then `sharedsrc: N of 10 draws ok`. Returns 0 only if all 10
 * pass and no GL error was raised. SKIP on an ES 2.0 library (the shaders are
 * GLSL ES 3.00). A board that does not read a uniform in s0, s2 or s3 as the
 * encoding says gives a wrong channel in the program that uses that slot. */

#define SHAREDSRC_UNIFORMS                                                   \
	"uniform highp vec4 u_a;\n"                                         \
	"uniform highp vec4 u_b;\n"                                         \
	"uniform highp ivec4 u_i;\n"

/* The five computations, on `k`, as GLSL expressions of a vec4. */
static const char *const sharedsrc_expr[5] = {
	"vec4(u_a.x + k.x, k.y + u_a.y, u_a.z * k.z, k.w * u_a.w)",
	"vec4(u_a.x * k.x + k.y, k.y * u_a.y + k.z, k.x * k.y + u_a.z, u_a.x * u_a.y + k.x)",
	"vec4(1.0 / u_b.x, inversesqrt(u_b.y), exp2(u_b.z), log2(u_b.w) * 0.25)",
	"vec4(min(u_a.z, k.z), max(k.x, u_a.x), k.x < u_a.z ? u_a.w : u_a.y, step(u_a.x, k.w))",
	"vec4(float(u_i.x + n.x), float(n.y * u_i.y), float((u_i.z & n.z) | (n.w ^ u_i.w)),"
	" float(n.x < u_i.x ? u_i.y : n.y)) / 255.0",
};

static const char *const sharedsrc_names[5] = { "add", "mad", "fn", "sel", "int" };

/* Expected R G B A, 0..255. */
static const uint8_t sharedsrc_want[5][4] = {
	{ 191, 159, 48, 32 },
	{ 159, 207, 96, 80 },
	{ 64, 64, 64, 255 },
	{ 64, 128, 32, 255 },
	{ 100, 90, 110, 30 },
};

/* The vertex shader computes (fs == false) or passes k on (fs == true). */
static int sharedsrc_sources(int p, bool fs, char *vs, size_t vn, char *fsrc, size_t fn)
{
	int a, b;

	if (!fs) {
		a = snprintf(vs, vn,
			     "#version 300 es\n" SHAREDSRC_UNIFORMS
			     "layout(location = 0) in highp vec4 pos;\n"
			     "layout(location = 1) in highp vec4 k;\n"
			     "out highp vec4 v_col;\n"
			     "void main()\n{\n"
			     "    ivec4 n = ivec4(k * vec4(240.0, 60.0, 80.0, 45.0));\n"
			     "    v_col = %s;\n"
			     "    gl_Position = pos;\n}\n",
			     sharedsrc_expr[p]);
		b = snprintf(fsrc, fn,
			     "#version 300 es\n"
			     "precision highp float;\n"
			     "in vec4 v_col;\n"
			     "out vec4 o;\n"
			     "void main() { o = v_col; }\n");
	} else {
		a = snprintf(vs, vn,
			     "#version 300 es\n"
			     "layout(location = 0) in highp vec4 pos;\n"
			     "layout(location = 1) in highp vec4 k;\n"
			     "out highp vec4 v_k;\n"
			     "void main() { v_k = k; gl_Position = pos; }\n");
		b = snprintf(fsrc, fn,
			     "#version 300 es\n"
			     "precision highp float;\n"
			     "precision highp int;\n" SHAREDSRC_UNIFORMS
			     "in vec4 v_k;\n"
			     "out vec4 o;\n"
			     "void main()\n{\n"
			     "    vec4 k = v_k;\n"
			     "    ivec4 n = ivec4(k * vec4(240.0, 60.0, 80.0, 45.0));\n"
			     "    o = %s;\n}\n",
			     sharedsrc_expr[p]);
	}
	return (a > 0 && (size_t)a < vn && b > 0 && (size_t)b < fn) ? 0 : -1;
}

static int case_sharedsrc(void)
{
	static const float quad[6 * 4] = {
		-1, -1, 0, 1,  1, -1, 0, 1,  1, 1, 0, 1,
		-1, -1, 0, 1,  1, 1, 0, 1,  -1, 1, 0, 1,
	};
	const char *ver = (const char *)glGetString(GL_VERSION);
	static char vs[1024], fsrc[1024];
	GLuint vb = 0;
	bool ok = true;
	int passed = 0;

	if (!ver || strncmp(ver, "OpenGL ES 2.", 12) == 0) {
		pr_info("gl_test: case 253 sharedsrc: SKIP (an ES 2.0 library has no GLSL ES 3.00)\n");
		return -3;
	}
	free_all_objects();
	glGenBuffers(1, &vb);
	glBindBuffer(GL_ARRAY_BUFFER, vb);
	glBufferData(GL_ARRAY_BUFFER, sizeof(quad), quad, GL_STATIC_DRAW);
	glViewport(0, 0, TW, TH);
	for (int d = 0; d < 10; d++) {
		const int p = d / 2;
		const bool fs = (d & 1) != 0;
		const uint8_t *w = sharedsrc_want[p];
		const uint32_t want = (uint32_t)w[0] | (uint32_t)w[1] << 8 | (uint32_t)w[2] << 16 | (uint32_t)w[3] << 24;
		char what[40];
		GLuint prog;
		bool good;

		if (sharedsrc_sources(p, fs, vs, sizeof(vs), fsrc, sizeof(fsrc)) != 0) {
			pr_err("gl_test: sharedsrc: %s source too long\n", sharedsrc_names[p]);
			ok = false;
			continue;
		}
		prog = link_program(vs, fsrc);
		if (!prog) {
			pr_err("gl_test: sharedsrc: %s %s did not link\n", sharedsrc_names[p], fs ? "fs" : "vs");
			ok = false;
			continue;
		}
		glUseProgram(prog);
		glUniform4f(glGetUniformLocation(prog, "u_a"), 0.5f, 0.125f, 0.25f, 0.0625f);
		glUniform4f(glGetUniformLocation(prog, "u_b"), 4.0f, 16.0f, -2.0f, 16.0f);
		glUniform4i(glGetUniformLocation(prog, "u_i"), 40, 3, 0x0f, 0x30);
		glBindBuffer(GL_ARRAY_BUFFER, vb);
		glVertexAttribPointer(0, 4, GL_FLOAT, GL_FALSE, 16, (void *)0);
		glEnableVertexAttribArray(0);
		glDisableVertexAttribArray(1);
		glVertexAttrib4f(1, 0.25f, 0.5f, 0.75f, 2.0f);
		glClearColor(0.0f, 0.0f, 0.0f, 0.0f);
		glClear(GL_COLOR_BUFFER_BIT);
		glDrawArrays(GL_TRIANGLES, 0, 6);
		glFinish();
		snprintf(what, sizeof(what), "sharedsrc: %s %s", sharedsrc_names[p], fs ? "fs" : "vs");
		if (!check_gl_error(what))
			ok = false;
		read_topdown();
		good = expect_px(what, TW / 2, TH / 2, want, 2);
		passed += good;
		ok &= good;
		glUseProgram(0);
		glDeleteProgram(prog);
	}
	pr_info("gl_test: sharedsrc: %d of 10 draws ok\n", passed);
	glDisableVertexAttribArray(0);
	glBindBuffer(GL_ARRAY_BUFFER, 0);
	glDeleteBuffers(1, &vb);
	return ok && passed == 10 ? 0 : -1;
}
