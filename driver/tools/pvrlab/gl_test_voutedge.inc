// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
/* ---- the vertex output band edge (case 262 voutedge) -----------------------
 * Case body, wired in: gl_test.c includes this file after
 * gl_test_spillprobe.inc and gives case_voutedge the number 262. Everything
 * here is static and uses gl_test.c's helpers (link_program, free_all_objects,
 * read_topdown, expect_px, gl_test_perf_read, now_ms, TW, TH).
 *
 * On the PowerVR the vertex output size picks the instances per vertex task
 * (Mesa's table, driver/src/pvr_vdm_ppp_gen.c; tests/pvr_link_varyings.rs
 * instances_per_task): 22 output dwords give 12, 23 give 8 (issue #29942).
 * The case draws one large mesh, a 200x200 grid of quads (40401 vertices,
 * 240000 indices, one glDrawElements), with two programs that differ only
 * there: gl_Position plus 18 varying dwords (four vec4 and a vec2), and plus
 * 19 (four vec4 and a vec3). Every varying is read by the fragment shader and
 * none is a constant, so the link keeps them all (the host test
 * tests/pvr_link_varyings.rs voutedge_programs_are_22_and_23_dwords checks
 * the two sizes on these sources). The arms run 22, 23, 22, 23, each
 * VOUTEDGE_FRAMES frames of clear, draw, glFinish: one kick a frame.
 *
 * The varyings' components add up to 1.0 at every vertex, so the fragment
 * shader's sum is green 255 everywhere; the centre and a corner are judged.
 *
 * Lines to read, per arm:
 *   gl_test: voutedge: arm <a> <d> dwords: <n> frames, <ms> ms a frame, TA busy <us> us, 3D busy <us> us
 * and with CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF the drain's own per-kick lines
 * (pvr-hwperf kick seq=.. lane=ta .. gpu_ns=.., docs/notes/pvr-hwperf.md)
 * between "pvr-hwperf-case262: arm <a> <d> dwords begin" and "... end", one
 * drain a frame joined to its kick. The whole case is a few seconds: keep it
 * so (a HWPerf run past about 15 s can meet the freelist recovery defect of
 * issue #29907). */

#define VOUTEDGE_GRID 200u
#define VOUTEDGE_VERTS ((VOUTEDGE_GRID + 1u) * (VOUTEDGE_GRID + 1u))
#define VOUTEDGE_INDICES (VOUTEDGE_GRID * VOUTEDGE_GRID * 6u)
#define VOUTEDGE_FRAMES 6

/* 4 + 18 dwords: v0..v3 vec4, v4 vec2. Each component is 1/18 plus a term in
 * the position that cancels within its varying. */
static const char voutedge_vs22[] =
	"attribute vec2 a_pos;\n"
	"varying vec4 v0;\nvarying vec4 v1;\nvarying vec4 v2;\nvarying vec4 v3;\n"
	"varying vec2 v4;\n"
	"void main() {\n"
	"  vec4 p = vec4(a_pos.x, -a_pos.x, a_pos.y, -a_pos.y) * 0.25;\n"
	"  float b = 1.0 / 18.0;\n"
	"  v0 = p + b;\n  v1 = p.yxwz + b;\n  v2 = p.zwxy + b;\n  v3 = p.wzyx + b;\n"
	"  v4 = p.xy + b;\n"
	"  gl_Position = vec4(a_pos, 0.0, 1.0);\n"
	"}\n";

static const char voutedge_fs22[] =
	"precision mediump float;\n"
	"varying vec4 v0;\nvarying vec4 v1;\nvarying vec4 v2;\nvarying vec4 v3;\n"
	"varying vec2 v4;\n"
	"void main() {\n"
	"  float s = dot(v0, vec4(1.0)) + dot(v1, vec4(1.0)) + dot(v2, vec4(1.0))\n"
	"          + dot(v3, vec4(1.0)) + dot(v4, vec2(1.0));\n"
	"  gl_FragColor = vec4(0.0, s, 0.0, 1.0);\n"
	"}\n";

/* 4 + 19 dwords: v4 a vec3 (its third component 1/19 with no position term,
 * the varying as a whole not a constant). */
static const char voutedge_vs23[] =
	"attribute vec2 a_pos;\n"
	"varying vec4 v0;\nvarying vec4 v1;\nvarying vec4 v2;\nvarying vec4 v3;\n"
	"varying vec3 v4;\n"
	"void main() {\n"
	"  vec4 p = vec4(a_pos.x, -a_pos.x, a_pos.y, -a_pos.y) * 0.25;\n"
	"  float b = 1.0 / 19.0;\n"
	"  v0 = p + b;\n  v1 = p.yxwz + b;\n  v2 = p.zwxy + b;\n  v3 = p.wzyx + b;\n"
	"  v4 = vec3(p.xy, 0.0) + b;\n"
	"  gl_Position = vec4(a_pos, 0.0, 1.0);\n"
	"}\n";

static const char voutedge_fs23[] =
	"precision mediump float;\n"
	"varying vec4 v0;\nvarying vec4 v1;\nvarying vec4 v2;\nvarying vec4 v3;\n"
	"varying vec3 v4;\n"
	"void main() {\n"
	"  float s = dot(v0, vec4(1.0)) + dot(v1, vec4(1.0)) + dot(v2, vec4(1.0))\n"
	"          + dot(v3, vec4(1.0)) + dot(v4, vec3(1.0));\n"
	"  gl_FragColor = vec4(0.0, s, 0.0, 1.0);\n"
	"}\n";

/* The mesh into two buffer objects, a row at a time (no large static copy). */
static bool voutedge_mesh(GLuint *vbo, GLuint *ibo)
{
	static float row_v[(VOUTEDGE_GRID + 1u) * 2u];
	static uint16_t row_i[VOUTEDGE_GRID * 6u];
	const uint32_t n = VOUTEDGE_GRID + 1u;

	glGenBuffers(1, vbo);
	glBindBuffer(GL_ARRAY_BUFFER, *vbo);
	glBufferData(GL_ARRAY_BUFFER, (GLsizeiptr)(VOUTEDGE_VERTS * 2u * sizeof(float)), NULL, GL_STATIC_DRAW);
	for (uint32_t y = 0; y < n; y++) {
		for (uint32_t x = 0; x < n; x++) {
			row_v[x * 2u] = -1.0f + 2.0f * (float)x / (float)VOUTEDGE_GRID;
			row_v[x * 2u + 1u] = -1.0f + 2.0f * (float)y / (float)VOUTEDGE_GRID;
		}
		glBufferSubData(GL_ARRAY_BUFFER, (GLintptr)(y * sizeof(row_v)), sizeof(row_v), row_v);
	}
	glGenBuffers(1, ibo);
	glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, *ibo);
	glBufferData(GL_ELEMENT_ARRAY_BUFFER, (GLsizeiptr)(VOUTEDGE_INDICES * sizeof(uint16_t)), NULL,
		     GL_STATIC_DRAW);
	for (uint32_t y = 0; y < VOUTEDGE_GRID; y++) {
		for (uint32_t x = 0; x < VOUTEDGE_GRID; x++) {
			const uint16_t a = (uint16_t)(y * n + x), b = (uint16_t)(a + 1u);
			const uint16_t c = (uint16_t)(a + n), d = (uint16_t)(c + 1u);
			uint16_t *q = &row_i[x * 6u];

			q[0] = a; q[1] = b; q[2] = c;
			q[3] = c; q[4] = b; q[5] = d;
		}
		glBufferSubData(GL_ELEMENT_ARRAY_BUFFER, (GLintptr)(y * sizeof(row_i)), sizeof(row_i), row_i);
	}
	return check_gl_error("voutedge mesh");
}

static int case_voutedge(void)
{
	static const uint32_t arm_dwords[4] = { 22u, 23u, 22u, 23u };
	GLuint prog[2] = { 0, 0 }, vbo = 0, ibo = 0;
	bool ok = true;

	free_all_objects();
	while (glGetError() != GL_NO_ERROR)
		;
	prog[0] = link_program(voutedge_vs22, voutedge_fs22);
	prog[1] = link_program(voutedge_vs23, voutedge_fs23);
	if (!expect_u32("voutedge: programs linked", (prog[0] ? 1u : 0u) + (prog[1] ? 1u : 0u), 2u))
		goto out;
	if (!voutedge_mesh(&vbo, &ibo)) {
		ok = false;
		goto out;
	}
	glDisable(GL_DEPTH_TEST);
	glDisable(GL_STENCIL_TEST);
	glDisable(GL_CULL_FACE);
	glDisable(GL_BLEND);
	glBindFramebuffer(GL_FRAMEBUFFER, 0);
	glViewport(0, 0, TW, TH);
	glClearColor(0, 0, 0, 1);
	glFinish();

	for (int arm = 0; arm < 4; arm++) {
		const uint32_t dw = arm_dwords[arm];
		const GLuint p = prog[dw == 23u];
		const GLint loc = glGetAttribLocation(p, "a_pos");
		uint32_t pc0[7], pc1[7], t0, t1;
		char what[GL_TEST_LABEL];
#ifdef CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF
		struct pvr_hwperf_clock hwperf_clk = { 0 };
		uint32_t drain_ms = 0;
#endif

		glUseProgram(p);
		glBindBuffer(GL_ARRAY_BUFFER, vbo);
		glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ibo);
		glEnableVertexAttribArray((GLuint)loc);
		glVertexAttribPointer((GLuint)loc, 2, GL_FLOAT, GL_FALSE, 0, 0);
		/* one frame before the measured ones: the program's first draw
		 * (its upload) stays out of the arm */
		glClear(GL_COLOR_BUFFER_BIT);
		glDrawElements(GL_TRIANGLES, (GLsizei)VOUTEDGE_INDICES, GL_UNSIGNED_SHORT, 0);
		glFinish();
#ifdef CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF
		pr_info("pvr-hwperf-case262: arm %d %u dwords begin\n", arm, dw);
		(void)pvr_fw_hwperf_drain();   /* the mark only, not measured */
#endif
		gl_test_perf_read(pc0);
		t0 = now_ms();
		for (int f = 0; f < VOUTEDGE_FRAMES; f++) {
#ifdef CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF
			pvr_fw_hwperf_clock(&hwperf_clk);
#endif
			glClear(GL_COLOR_BUFFER_BIT);
			glDrawElements(GL_TRIANGLES, (GLsizei)VOUTEDGE_INDICES, GL_UNSIGNED_SHORT, 0);
			glFinish();
#ifdef CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF
			{
				const uint32_t d0 = now_ms();

				(void)pvr_fw_hwperf_drain_join(&hwperf_clk);
				drain_ms += now_ms() - d0;
			}
#endif
		}
		t1 = now_ms();
		gl_test_perf_read(pc1);
#ifdef CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF
		t1 -= drain_ms;
		pr_info("pvr-hwperf-case262: arm %d %u dwords end\n", arm, dw);
#endif
		{
			const uint32_t ms100 = (t1 - t0) * 100u / VOUTEDGE_FRAMES;

			pr_info("gl_test: voutedge: arm %d %u dwords: %d frames, %u.%02u ms a frame, TA busy %u us, 3D busy %u us\n",
				arm, dw, VOUTEDGE_FRAMES, ms100 / 100u, ms100 % 100u,
				(pc1[0] - pc0[0]) / 800u / VOUTEDGE_FRAMES, (pc1[1] - pc0[1]) / 800u / VOUTEDGE_FRAMES);
		}
		snprintf(what, sizeof(what), "voutedge %u draw", dw);
		if (!check_gl_error(what)) {
			ok = false;
			break;
		}
		read_topdown();
		snprintf(what, sizeof(what), "voutedge %u centre", dw);
		ok &= expect_px(what, TW / 2u, TH / 2u, 0xff00ff00u, 3);
		snprintf(what, sizeof(what), "voutedge %u corner", dw);
		ok &= expect_px(what, 1u, 1u, 0xff00ff00u, 3);
		glDisableVertexAttribArray((GLuint)loc);
	}
out:
	glBindBuffer(GL_ARRAY_BUFFER, 0);
	glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
	if (vbo)
		glDeleteBuffers(1, &vbo);
	if (ibo)
		glDeleteBuffers(1, &ibo);
	for (int i = 0; i < 2; i++)
		if (prog[i])
			glDeleteProgram(prog[i]);
	glUseProgram(0);
	return ok && prog[0] && prog[1] ? 0 : -1;
}
