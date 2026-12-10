// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
/* ---- the tile-buffer spill shapes (case 251 spillprobe) -------------------
 * Case body, wired in: gl_test.c includes this file after
 * gl_test_es3_mrt4.inc and gives case_spillprobe the number 251. Everything
 * here is static and uses gl_test.c's helpers (link_program, upload_vbo,
 * free_all_objects, expect_int, TW, TH).
 *
 * A colour output past the PowerVR's four output registers is stored to a
 * tile buffer by the fragment shader and loaded back by the end-of-tile
 * program (src/core/gpu/pvr/mrt_layout.rs). The case draws the spilling layouts, each
 * output dword naming itself, and reads every pixel back.
 *
 * Output dword c of target k at pixel (x, y) is 0x5 << 28 | c << 24 | k << 16
 * | y << 8 | x (an RGBA8UI target keeps the low byte). The shapes, each on a
 * TWxTH framebuffer of its own, one full-screen quad, glFinish:
 *   2x rgba32ui          target 1 spilled (eot 2 1; dEQP's shader executor)
 *   rgba32ui+rgba8ui     target 1 spilled, one dword a pixel
 *   rgba8ui+rgba32ui     target 1 spilled after a one-register target
 *   3x rgba32ui          targets 1, 2 spilled (eot 3 1 2; fragment_out.array)
 *   4x rgba32ui          targets 1-3 spilled (eot 4 1 2 3), only at
 *                        GL_MAX_DRAW_BUFFERS 4
 * Lines to read, per shape and target:
 *   gl_test:   spill <shape> status 0x... (refused: GL error 0x... | drawn)
 *   gl_test:   spill <shape> t<k>: ok N, zero N, moved N, other-target N, other N
 *   gl_test:   spill <shape> t<k> first bad (x,y) c<c> = 0x... want 0x...
 * moved: the dword names this target but another pixel or component, so the
 * store landed at the wrong place; zero: nothing landed there.
 * The check is the count of bad pixels over the drawn shapes; a refused
 * shape is no verdict and says so. */

static const char spill_vs_src[] =
	"#version 300 es\n"
	"layout(location = 0) in vec4 a_pos;\n"
	"void main() { gl_Position = a_pos; }\n";

#define SPILL_FS_HEAD                                                                      \
	"#version 300 es\n"                                                                \
	"precision highp float;\n"                                                         \
	"precision highp int;\n"
#define SPILL_FS_OUT(k) "layout(location = " #k ") out uvec4 o" #k ";\n"
#define SPILL_FS_MAIN                                                                      \
	"void main()\n"                                                                    \
	"{\n"                                                                              \
	"    uvec2 p = uvec2(gl_FragCoord.xy);\n"                                          \
	"    uint b = 0x50000000u | (p.y << 8) | p.x;\n"                                   \
	"    uvec4 q = uvec4(b, b | 0x01000000u, b | 0x02000000u, b | 0x03000000u);\n"
static const char spill_fs2_src[] = SPILL_FS_HEAD SPILL_FS_OUT(0) SPILL_FS_OUT(1) SPILL_FS_MAIN
	"    o0 = q; o1 = q | uvec4(0x10000u);\n}\n";
static const char spill_fs3_src[] = SPILL_FS_HEAD SPILL_FS_OUT(0) SPILL_FS_OUT(1) SPILL_FS_OUT(2) SPILL_FS_MAIN
	"    o0 = q; o1 = q | uvec4(0x10000u); o2 = q | uvec4(0x20000u);\n}\n";
static const char spill_fs4_src[] = SPILL_FS_HEAD SPILL_FS_OUT(0) SPILL_FS_OUT(1) SPILL_FS_OUT(2) SPILL_FS_OUT(3)
	SPILL_FS_MAIN "    o0 = q; o1 = q | uvec4(0x10000u); o2 = q | uvec4(0x20000u); o3 = q | uvec4(0x30000u);\n}\n";

/* One target of a drawn shape against the self-naming words; returns the
 * pixels with a wrong dword. */
static uint32_t spill_check(const char *shape, unsigned int k, bool narrow, const GLuint *px)
{
	uint32_t ok = 0, zero = 0, moved = 0, other_t = 0, other = 0, bad_px = 0;
	bool first = true;

	for (uint32_t y = 0; y < TH; y++) {
		for (uint32_t x = 0; x < TW; x++) {
			bool px_bad = false;

			for (uint32_t c = 0; c < 4; c++) {
				uint32_t want = 0x50000000u | c << 24 | k << 16 | y << 8 | x;
				uint32_t got = px[(y * TW + x) * 4 + c];

				if (narrow)
					want &= 0xffu;
				if (got == want) {
					ok++;
					continue;
				}
				px_bad = true;
				if (got == 0)
					zero++;
				else if (!narrow && got >> 28 == 5 && (got >> 16 & 0xffu) == k)
					moved++;
				else if (!narrow && got >> 28 == 5)
					other_t++;
				else
					other++;
				if (first) {
					first = false;
					pr_info("gl_test:   spill %s t%u first bad (%u,%u) c%u = 0x%08x  want 0x%08x\n", shape,
						k, (unsigned)x, (unsigned)y, (unsigned)c, (unsigned)got, (unsigned)want);
				}
			}
			bad_px += px_bad;
		}
	}
	pr_info("gl_test:   spill %s t%u: ok %u, zero %u, moved %u, other-target %u, other %u\n", shape, k,
		(unsigned)ok, (unsigned)zero, (unsigned)moved, (unsigned)other_t, (unsigned)other);
	return bad_px;
}

static int case_spillprobe(void)
{
	static const float quad[6][4] = {
		{ -1.0f, -1.0f, 0.0f, 1.0f }, { 1.0f, -1.0f, 0.0f, 1.0f }, { -1.0f, 1.0f, 0.0f, 1.0f },
		{  1.0f, -1.0f, 0.0f, 1.0f }, { 1.0f,  1.0f, 0.0f, 1.0f }, { -1.0f, 1.0f, 0.0f, 1.0f },
	};
	static const GLenum all[4] = {
		GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT2, GL_COLOR_ATTACHMENT3,
	};
	static const struct {
		const char *name;
		int n;
		GLenum fmt[4];
	} shapes[] = {
		{ "2x rgba32ui", 2, { GL_RGBA32UI, GL_RGBA32UI } },
		{ "rgba32ui+rgba8ui", 2, { GL_RGBA32UI, GL_RGBA8UI } },
		{ "rgba8ui+rgba32ui", 2, { GL_RGBA8UI, GL_RGBA32UI } },
		{ "3x rgba32ui", 3, { GL_RGBA32UI, GL_RGBA32UI, GL_RGBA32UI } },
		{ "4x rgba32ui", 4, { GL_RGBA32UI, GL_RGBA32UI, GL_RGBA32UI, GL_RGBA32UI } },
	};
	static GLuint px[TW * TH * 4];
	GLuint prog[5] = { 0, 0, 0, 0, 0 };
	GLint maxdb = 0;
	uint32_t bad = 0;

#ifndef GL_TEST_PVR
	pr_info("gl_test: case 251 spillprobe: SKIP (the PowerVR's tile-buffer spill)\n");
	return -3;
#endif
	glGetIntegerv(GL_MAX_DRAW_BUFFERS, &maxdb);
	free_all_objects();
	prog[2] = link_program(spill_vs_src, spill_fs2_src);
	prog[3] = link_program(spill_vs_src, spill_fs3_src);
	if (!prog[2] || !prog[3])
		return -1;
	upload_vbo(quad, sizeof(quad));
	glVertexAttribPointer(0, 4, GL_FLOAT, GL_FALSE, 4 * sizeof(float), (const void *)0);
	glEnableVertexAttribArray(0);
	glDisable(GL_BLEND);
	glViewport(0, 0, TW, TH);
	for (unsigned int s = 0; s < sizeof(shapes) / sizeof(shapes[0]); s++) {
		GLuint fbo = 0, tex[4] = { 0, 0, 0, 0 };
		const int n = shapes[s].n;
		GLenum status, err;

		if (n > maxdb) {
			pr_info("gl_test:   spill %s: not drawn (GL_MAX_DRAW_BUFFERS %d)\n", shapes[s].name, (int)maxdb);
			continue;
		}
		if (n == 4 && !prog[4] && !(prog[4] = link_program(spill_vs_src, spill_fs4_src)))
			return -1;
		glGenTextures(n, tex);
		glGenFramebuffers(1, &fbo);
		glBindFramebuffer(GL_FRAMEBUFFER, fbo);
		for (int k = 0; k < n; k++) {
			glBindTexture(GL_TEXTURE_2D, tex[k]);
			glTexStorage2D(GL_TEXTURE_2D, 1, shapes[s].fmt[k], TW, TH);
			glFramebufferTexture2D(GL_FRAMEBUFFER, all[k], GL_TEXTURE_2D, tex[k], 0);
		}
		status = glCheckFramebufferStatus(GL_FRAMEBUFFER);
		glDrawBuffers(n, all);
		glUseProgram(prog[n]);
		(void)glGetError();
		if (status == GL_FRAMEBUFFER_COMPLETE)
			glDrawArrays(GL_TRIANGLES, 0, 6);
		glFinish();
		err = glGetError();
		pr_info("gl_test:   spill %s status 0x%04x (%s: GL error 0x%04x)\n", shapes[s].name, (unsigned)status,
			status == GL_FRAMEBUFFER_COMPLETE && err == GL_NO_ERROR ? "drawn" : "refused", (unsigned)err);
		for (int k = 0; k < n && status == GL_FRAMEBUFFER_COMPLETE && err == GL_NO_ERROR; k++) {
			memset(px, 0, sizeof(px));
			glReadBuffer(all[k]);
			glReadPixels(0, 0, TW, TH, GL_RGBA_INTEGER, GL_UNSIGNED_INT, px);
			bad += spill_check(shapes[s].name, (unsigned int)k, shapes[s].fmt[k] == GL_RGBA8UI, px);
		}
		glReadBuffer(GL_COLOR_ATTACHMENT0);
		glBindFramebuffer(GL_FRAMEBUFFER, 0);
		glDeleteFramebuffers(1, &fbo);
		glDeleteTextures(n, tex);
	}
	(void)glGetError();
	return expect_int("spill bad pixels (drawn shapes)", (long)bad, 0) ? 0 : -1;
}
