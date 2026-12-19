/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The lane-z level draw of mp2_bootstate (README.md beside this directory),
 * shared with the images that read the STM32MP257F-DK's level too: a 64x64
 * frame drawn by a GL program, read back top-down, and each pixel's blue
 * classified as exact, x1.3125 (low), x1.875 (high) or other.
 *
 * Not a translation unit of its own: a file that needs it includes it after
 * its GL header, and every definition here is static, so each image keeps
 * its own copy and nothing is exported. Its users:
 *   - mp2_bootstate's src/main.c (and through it mp2_bootstate_sweep, which
 *     compiles that file whole);
 *   - the dEQP image's src/mp2_lane_z.c (driver/samples/zephyr/deqp,
 *     CONFIG_DEQP_MP2_LANE_Z_LEVEL), which draws the scaled texel frame
 *     before the first case and prints the boot's level.
 * LANEZ_TAG is the console prefix of the two error lines (compile, link);
 * mp2_bootstate's is "bootstate", its lines are as they were before the move.
 */
#include <stdbool.h>
#include <stdint.h>
#include <string.h>
#include <zephyr/sys/printk.h>
#ifndef __gles2_gl3_h_
#include <GLES2/gl2.h>
#endif

#ifndef LANEZ_TAG
#define LANEZ_TAG "bootstate"
#endif

#define TW 64u
#define TH 64u

/* The texel pair's scaled half: dEQP's TextureRenderer form. */
static const char tex_vs_src[] = "#version 100\n"
				 "attribute vec4 a_pos;\n"
				 "varying vec2 v_uv;\n"
				 "void main() { gl_Position = a_pos; v_uv = a_pos.xy * 0.5 + 0.5; }\n";

static const char tex_scaled_fs_src[] =
	"#version 100\n"
	"precision mediump float;\n"
	"uniform sampler2D s;\n"
	"uniform vec4 u_colorScale;\n"
	"uniform vec4 u_colorBias;\n"
	"varying vec2 v_uv;\n"
	"void main() { gl_FragColor = texture2D(s, v_uv) * u_colorScale + u_colorBias; }\n";

/* The level's classes of one blue value. */
enum cls { CLS_EXACT, CLS_LOW, CLS_HIGH, CLS_OTHER, CLS_N };

/* What the frames showed, over every draw: a class seen at all. */
static bool s_seen[CLS_N];

static uint32_t s_px[TW * TH];

static GLuint compile(GLenum type, const char *src)
{
	GLuint s = glCreateShader(type);
	GLint ok = 0;
	char log[160];

	glShaderSource(s, 1, &src, NULL);
	glCompileShader(s);
	glGetShaderiv(s, GL_COMPILE_STATUS, &ok);
	if (!ok) {
		log[0] = 0;
		glGetShaderInfoLog(s, sizeof(log), NULL, log);
		printk(LANEZ_TAG ": shader compile failed: %s\n", log);
		return 0;
	}
	return s;
}

static GLuint program(const char *vs, const char *fs)
{
	GLuint v = compile(GL_VERTEX_SHADER, vs), f = compile(GL_FRAGMENT_SHADER, fs), p;
	GLint ok = 0;

	if (!v || !f) {
		return 0;
	}
	p = glCreateProgram();
	glAttachShader(p, v);
	glAttachShader(p, f);
	glLinkProgram(p);
	glGetProgramiv(p, GL_LINK_STATUS, &ok);
	if (!ok) {
		printk(LANEZ_TAG ": program link failed\n");
		return 0;
	}
	return p;
}

/* The whole frame drawn with `p`: case 189's uniforms set where the program
 * has them; then read back top-down into s_px. */
static bool draw_full(GLuint p)
{
	static const float quad[12] = { -1, -1, 1, -1, -1, 1, -1, 1, 1, -1, 1, 1 };
	static const char *const names[4] = { "u_x", "u_q", "u_a", "u_b" };
	static const float vals[4] = { 0.25f, 0.125f, 0.25f, 0.25f };
	static uint32_t rows[TW * TH];
	GLint pos = glGetAttribLocation(p, "a_pos");

	if (pos < 0) {
		return false;
	}
	glViewport(0, 0, TW, TH);
	glDisable(GL_BLEND);
	glDisable(GL_DEPTH_TEST);
	glClearColor(0.0f, 0.0f, 0.0f, 1.0f);
	glClear(GL_COLOR_BUFFER_BIT);
	glUseProgram(p);
	for (int i = 0; i < 4; i++) {
		glUniform1f(glGetUniformLocation(p, names[i]), vals[i]);
	}
	glVertexAttribPointer((GLuint)pos, 2, GL_FLOAT, GL_FALSE, 0, quad);
	glEnableVertexAttribArray((GLuint)pos);
	glDrawArrays(GL_TRIANGLES, 0, 6);
	glDisableVertexAttribArray((GLuint)pos);
	glReadPixels(0, 0, TW, TH, GL_RGBA, GL_UNSIGNED_BYTE, rows);
	for (uint32_t y = 0; y < TH; y++) {
		memcpy(&s_px[y * TW], &rows[(TH - 1u - y) * TW], TW * 4u);
	}
	return glGetError() == GL_NO_ERROR;
}

/* The want, x1.3125 and x1.875 of a blue value, and the tolerance. */
struct level_ref {
	const char *name;
	uint32_t want; /* the whole pixel, R in the low byte */
	uint8_t b[3];  /* exact, low, high */
	uint8_t tol;
};

/* The scaled texel frame: 128 * 1.0 in lane z reads 128, 168 or 240. */
static const struct level_ref texel_scaled = { "texel-scaled", 0x80808080u, { 128, 168, 240 }, 2 };

static enum cls classify(const struct level_ref *r, uint32_t px)
{
	int b = (int)((px >> 16) & 0xffu);

	for (int c = 0; c < 3; c++) {
		int d = b - (int)r->b[c];

		if (d >= -(int)r->tol && d <= (int)r->tol) {
			return (enum cls)c;
		}
	}
	return CLS_OTHER;
}

/* The texel pair's texture: 2x2 RGBA8 of 128s, nearest, clamped, bound to
 * unit 0. The caller reads glGetError. */
static void texel_texture(GLuint *tex)
{
	static const uint8_t texels[2 * 2 * 4] = { 128, 128, 128, 128, 128, 128, 128, 128,
						   128, 128, 128, 128, 128, 128, 128, 128 };

	glGenTextures(1, tex);
	glActiveTexture(GL_TEXTURE0);
	glBindTexture(GL_TEXTURE_2D, *tex);
	glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
	glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, 2, 2, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
}

/* The scaled program's uniforms: unit 0, scale 1, bias 0 (left in use). */
static void texel_scaled_uniforms(GLuint p)
{
	glUseProgram(p);
	glUniform1i(glGetUniformLocation(p, "s"), 0);
	glUniform4f(glGetUniformLocation(p, "u_colorScale"), 1.0f, 1.0f, 1.0f, 1.0f);
	glUniform4f(glGetUniformLocation(p, "u_colorBias"), 0.0f, 0.0f, 0.0f, 0.0f);
}

/* The level over every class s_seen holds: "none" when only exact blues were
 * seen, "low" or "high" when exact and that one, "other" otherwise. */
static const char *level_word(bool drawn)
{
	if (!drawn || s_seen[CLS_OTHER] || (s_seen[CLS_LOW] && s_seen[CLS_HIGH])) {
		return "other";
	}
	if (s_seen[CLS_LOW]) {
		return "low";
	}
	if (s_seen[CLS_HIGH]) {
		return "high";
	}
	return "none";
}

/* The alpha of the scaled texel frame (docs/notes/stm32mp257f-dk-lane-z.md
 * 6.2): the wanted alpha is the want's top byte (128), and a boot's alpha
 * excess is read against the same two gains as the blue level, x1.3125 and
 * x1.875 of it, +-tol. Counts are exact, low, high, other over the frame in
 * s_px (the enum cls slots). */
static enum cls alpha_class(const struct level_ref *r, uint32_t px)
{
	int want = (int)(r->want >> 24), a = (int)(px >> 24);
	int ref[3] = { want, want * 21 / 16, want * 15 / 8 };

	for (int c = 0; c < 3; c++) {
		if (a - ref[c] >= -(int)r->tol && a - ref[c] <= (int)r->tol) {
			return (enum cls)c;
		}
	}
	return CLS_OTHER;
}

static void alpha_count(const struct level_ref *r, uint32_t n[CLS_N])
{
	memset(n, 0, CLS_N * sizeof(n[0]));
	for (uint32_t i = 0; i < TW * TH; i++) {
		n[alpha_class(r, s_px[i])]++;
	}
}

/* The frame's alpha level: "exact" when only exact alphas were counted,
 * "low" or "high" with that one beside, "other" otherwise. */
static const char *alpha_word(const uint32_t n[CLS_N])
{
	if (n[CLS_OTHER] != 0u || (n[CLS_LOW] != 0u && n[CLS_HIGH] != 0u)) {
		return "other";
	}
	return n[CLS_LOW] != 0u ? "low" : n[CLS_HIGH] != 0u ? "high" : "exact";
}
