/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * opi_gl_tri's OpenGL ES 2.0 program (gl_scene.h). Nothing here knows the
 * board or the GPU. driver/rust's test of the OSAL
 * (board::orangepi_zero2w_osal) makes the same calls and is held to the same
 * job stream.
 */
#include "gl_scene.h"

#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>

#include <GLES2/gl2.h>

/* place: the shape's half size and its centre, in clip space. */
static const char s_vert[] =
	"uniform vec4 place;\n"
	"attribute vec2 pos;\n"
	"attribute vec4 colour;\n"
	"attribute vec2 uv;\n"
	"varying vec4 v_colour;\n"
	"varying vec2 v_uv;\n"
	"void main() {\n"
	"    v_colour = colour;\n"
	"    v_uv = uv;\n"
	"    gl_Position = vec4(pos * place.xy + place.zw, 0.0, 1.0);\n"
	"}\n";
static const char s_frag[] =
	"precision mediump float;\n"
	"uniform vec4 tint;\n"
	"uniform sampler2D tex;\n"
	"varying vec4 v_colour;\n"
	"varying vec2 v_uv;\n"
	"void main() {\n"
	"    gl_FragColor = v_colour * texture2D(tex, v_uv) * tint;\n"
	"}\n";

struct vertex {
	GLfloat pos[2];
	GLubyte colour[4];
	GLfloat uv[2];
};

/* Bottom left, bottom right, top left, top right: the rectangle's, then the
 * letter's. */
static const struct vertex s_vertices[8] = {
	{{-1.0f, -1.0f}, {255, 0, 0, 255}, {0.0f, 0.0f}},
	{{1.0f, -1.0f}, {0, 255, 0, 255}, {1.0f, 0.0f}},
	{{-1.0f, 1.0f}, {0, 0, 255, 255}, {0.0f, 1.0f}},
	{{1.0f, 1.0f}, {255, 255, 0, 255}, {1.0f, 1.0f}},
	{{-1.0f, -1.0f}, {255, 255, 255, 255}, {0.0f, 0.0f}},
	{{1.0f, -1.0f}, {255, 255, 255, 255}, {1.0f, 0.0f}},
	{{-1.0f, 1.0f}, {255, 255, 255, 255}, {0.0f, 1.0f}},
	{{1.0f, 1.0f}, {255, 255, 255, 255}, {1.0f, 1.0f}},
};
static const GLushort s_indices[12] = {0, 1, 2, 2, 1, 3, 4, 5, 6, 6, 5, 7};

/* The letter, a bit a texel, bit 7 the leftmost, the top row first. */
#define LETTER 8u
static const uint8_t s_letter[LETTER] = {0x00, 0x7e, 0x60, 0x60, 0x7c, 0x60, 0x60, 0x00};

/* The two shapes, from the screen's top left corner. */
#define RECT_X   128u
#define RECT_Y   72u
#define RECT_W   1024u
#define RECT_H   576u
#define LETTER_X 272u
#define LETTER_Y 104u
#define LETTER_W 256u

static const uint8_t s_clear[3] = {0, 64, 72};
static const uint8_t s_orange[3] = {255, 128, 0};

static const struct gl_scene_host *s_host;

__attribute__((format(printf, 1, 2))) static void say(const char *fmt, ...)
{
	char b[200];
	va_list ap;

	va_start(ap, fmt);
	(void)vsnprintf(b, sizeof(b), fmt, ap);
	va_end(ap);
	s_host->line(b);
}

/* A compiler's or a linker's log, a line at a time. */
static void say_log(const char *what, char *log)
{
	char *at = log;

	while (*at != '\0') {
		char *end = strchr(at, '\n');

		if (end != NULL) {
			*end = '\0';
		}
		say("  %s: %.180s", what, at);
		at = end != NULL ? end + 1 : at + strlen(at);
	}
}

static GLuint compile(GLenum kind, const char *what, const char *src)
{
	const uint64_t t0 = s_host->now_us();
	const GLuint s = glCreateShader(kind);
	char log[512] = "";
	GLint ok = 0;

	glShaderSource(s, 1, &src, NULL);
	glCompileShader(s);
	glGetShaderiv(s, GL_COMPILE_STATUS, &ok);
	glGetShaderInfoLog(s, sizeof(log), NULL, log);
	say("glCompileShader %s: %s, %u us", what, ok ? "ok" : "FAILED",
	    (unsigned int)(s_host->now_us() - t0));
	say_log(what, log);
	return ok ? s : 0;
}

static GLuint link(GLuint vs, GLuint fs)
{
	const uint64_t t0 = s_host->now_us();
	const GLuint p = glCreateProgram();
	char log[512] = "";
	GLint ok = 0;

	glAttachShader(p, vs);
	glAttachShader(p, fs);
	glBindAttribLocation(p, 0, "pos");
	glBindAttribLocation(p, 1, "colour");
	glBindAttribLocation(p, 2, "uv");
	glLinkProgram(p);
	glGetProgramiv(p, GL_LINK_STATUS, &ok);
	glGetProgramInfoLog(p, sizeof(log), NULL, log);
	say("glLinkProgram: %s, %u us, log \"%s\"", ok ? "ok" : "FAILED",
	    (unsigned int)(s_host->now_us() - t0), log[0] == '\0' ? "" : "below");
	say_log("link", log);
	return ok ? p : 0;
}

static GLuint texture(GLsizei side, const GLubyte *rgba)
{
	GLuint t = 0;

	glGenTextures(1, &t);
	glBindTexture(GL_TEXTURE_2D, t);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
	glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, side, side, 0, GL_RGBA, GL_UNSIGNED_BYTE, rgba);
	return t;
}

/* `place` for a shape at x, y from the top left corner. */
static void place(GLint loc, unsigned int x, unsigned int y, unsigned int w, unsigned int h)
{
	const float sx = 2.0f / (float)GL_SCENE_WIDTH, sy = 2.0f / (float)GL_SCENE_HEIGHT;

	glUniform4f(loc, (float)w * 0.5f * sx, (float)h * 0.5f * sy,
		    ((float)x + (float)w * 0.5f) * sx - 1.0f,
		    1.0f - ((float)y + (float)h * 0.5f) * sy);
}

static int egl_up(const struct gles_native_window *win, EGLDisplay *dpy, EGLSurface *surf)
{
	static const EGLint want[] = {EGL_SURFACE_TYPE, EGL_WINDOW_BIT, EGL_RENDERABLE_TYPE,
				      EGL_OPENGL_ES2_BIT, EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8,
				      EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8, EGL_NONE};
	/* the display scans the window while it is drawn: one buffer */
	static const EGLint one[] = {EGL_RENDER_BUFFER, EGL_SINGLE_BUFFER, EGL_NONE};
	static const EGLint es2[] = {EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE};
	const uint64_t t0 = s_host->now_us();
	struct gles_native_window w = *win;
	EGLConfig cfg = NULL;
	EGLContext ctx;
	EGLint n = 0;

	*dpy = eglGetDisplay(EGL_DEFAULT_DISPLAY);
	if (!eglInitialize(*dpy, NULL, NULL)) {
		say("eglInitialize: FAILED 0x%x", (unsigned int)eglGetError());
		return -1;
	}
	say("eglInitialize: %u us", (unsigned int)(s_host->now_us() - t0));
	if (!eglChooseConfig(*dpy, want, &cfg, 1, &n) || n < 1) {
		say("eglChooseConfig: FAILED 0x%x, %d configs", (unsigned int)eglGetError(), (int)n);
		return -1;
	}
	*surf = eglCreateWindowSurface(*dpy, cfg, &w, one);
	ctx = eglCreateContext(*dpy, cfg, EGL_NO_CONTEXT, es2);
	if (*surf == EGL_NO_SURFACE || ctx == EGL_NO_CONTEXT ||
	    !eglMakeCurrent(*dpy, *surf, *surf, ctx)) {
		say("the window surface or the context: FAILED 0x%x", (unsigned int)eglGetError());
		return -1;
	}
	say("GL: %s, %s", (const char *)glGetString(GL_RENDERER), (const char *)glGetString(GL_VERSION));
	return 0;
}

int gl_scene_run(const struct gles_native_window *win, const struct gl_scene_host *h)
{
	static const GLubyte white[4] = {255, 255, 255, 255};
	static GLubyte letter[LETTER * LETTER * 4u];
	GLuint vs, fs, prog, buf[2], plain, f;
	GLint u_place, u_tint;
	EGLDisplay dpy;
	EGLSurface surf;
	uint64_t t0, t1;
	GLenum e;

	s_host = h;
	h->step(GL_SCENE_STEP_EGL);
	if (egl_up(win, &dpy, &surf) != 0) {
		return GL_SCENE_STEP_EGL;
	}

	h->step(GL_SCENE_STEP_COMPILE);
	vs = compile(GL_VERTEX_SHADER, "vertex", s_vert);
	fs = compile(GL_FRAGMENT_SHADER, "fragment", s_frag);
	if (vs == 0 || fs == 0) {
		return GL_SCENE_STEP_COMPILE;
	}
	h->step(GL_SCENE_STEP_LINK);
	prog = link(vs, fs);
	if (prog == 0) {
		return GL_SCENE_STEP_LINK;
	}

	h->step(GL_SCENE_STEP_SETUP);
	glUseProgram(prog);
	u_place = glGetUniformLocation(prog, "place");
	u_tint = glGetUniformLocation(prog, "tint");
	glUniform1i(glGetUniformLocation(prog, "tex"), 0);
	glGenBuffers(2, buf);
	glBindBuffer(GL_ARRAY_BUFFER, buf[0]);
	glBufferData(GL_ARRAY_BUFFER, sizeof(s_vertices), s_vertices, GL_STATIC_DRAW);
	glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, buf[1]);
	glBufferData(GL_ELEMENT_ARRAY_BUFFER, sizeof(s_indices), s_indices, GL_STATIC_DRAW);
	glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, sizeof(struct vertex),
			      (const void *)offsetof(struct vertex, pos));
	glVertexAttribPointer(1, 4, GL_UNSIGNED_BYTE, GL_TRUE, sizeof(struct vertex),
			      (const void *)offsetof(struct vertex, colour));
	glVertexAttribPointer(2, 2, GL_FLOAT, GL_FALSE, sizeof(struct vertex),
			      (const void *)offsetof(struct vertex, uv));
	glEnableVertexAttribArray(0);
	glEnableVertexAttribArray(1);
	glEnableVertexAttribArray(2);
	for (unsigned int y = 0; y < LETTER; y++) {
		for (unsigned int x = 0; x < LETTER; x++) {
			/* an image's first row is GL's bottom one */
			const bool on = (s_letter[LETTER - 1u - y] >> (7u - x)) & 1u;

			memset(&letter[(y * LETTER + x) * 4u], on ? 255 : 0, 3);
			letter[(y * LETTER + x) * 4u + 3u] = 255;
		}
	}
	plain = texture(1, white);
	f = texture((GLsizei)LETTER, letter);

	h->step(GL_SCENE_STEP_DRAW);
	t0 = h->now_us();
	glViewport(0, 0, (GLsizei)GL_SCENE_WIDTH, (GLsizei)GL_SCENE_HEIGHT);
	glClearColor((float)s_clear[0] / 255.0f, (float)s_clear[1] / 255.0f,
		     (float)s_clear[2] / 255.0f, 1.0f);
	glClear(GL_COLOR_BUFFER_BIT);
	glBindTexture(GL_TEXTURE_2D, plain);
	place(u_place, RECT_X, RECT_Y, RECT_W, RECT_H);
	glUniform4f(u_tint, 1.0f, 1.0f, 1.0f, 1.0f);
	glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, (const void *)0);
	glBindTexture(GL_TEXTURE_2D, f);
	place(u_place, LETTER_X, LETTER_Y, LETTER_W, LETTER_W);
	glUniform4f(u_tint, (float)s_orange[0] / 255.0f, (float)s_orange[1] / 255.0f,
		    (float)s_orange[2] / 255.0f, 1.0f);
	glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT,
		       (const void *)(uintptr_t)(6u * sizeof(GLushort)));
	if (!eglSwapBuffers(dpy, surf)) {
		say("eglSwapBuffers: FAILED 0x%x", (unsigned int)eglGetError());
		return GL_SCENE_STEP_DRAW;
	}
	t1 = h->now_us();

	h->step(GL_SCENE_STEP_FINISH);
	glFinish();
	e = glGetError();
	say("the frame: %u us to eglSwapBuffers' return, %u us with glFinish; glGetError 0x%x",
	    (unsigned int)(t1 - t0), (unsigned int)(h->now_us() - t0), (unsigned int)e);
	return e == GL_NO_ERROR ? 0 : GL_SCENE_STEP_FINISH;
}

/* A channel of the rectangle at the centre of the pixel x, y of it, from its
 * top: the two triangles meet on the diagonal from the top left corner to the
 * bottom right one. */
static float blend(unsigned int x, unsigned int y, unsigned int c)
{
	const float u = ((float)x + 0.5f) / (float)RECT_W;
	const float v = 1.0f - ((float)y + 0.5f) / (float)RECT_H;
	const float bl = s_vertices[0].colour[c], br = s_vertices[1].colour[c];
	const float tl = s_vertices[2].colour[c], tr = s_vertices[3].colour[c];

	if (u + v <= 1.0f) {
		return bl + (br - bl) * u + (tl - bl) * v;
	}
	return tr + (tl - tr) * (1.0f - u) + (br - tr) * (1.0f - v);
}

static uint32_t wrong_at(const uint8_t *px, const char *what, unsigned int x, unsigned int y,
			 const float want[3], float within)
{
	const uint8_t *p = &px[(y * GL_SCENE_WIDTH + x) * 4u];

	for (unsigned int c = 0; c < 3u; c++) {
		const float d = (float)p[c] - want[c];

		if (d > within || d < -within) {
			say("  %s at %u,%u: (%u, %u, %u), expected (%u, %u, %u)", what, x, y, p[0],
			    p[1], p[2], (unsigned int)(want[0] + 0.5f),
			    (unsigned int)(want[1] + 0.5f), (unsigned int)(want[2] + 0.5f));
			return 1;
		}
	}
	return 0;
}

/* CRC-32 (IEEE 802.3), four bits at a time, a line of the picture copied out
 * first: the window is uncached. */
static uint32_t crc32_of(const uint8_t *px)
{
	static const uint32_t t[16] = {
		0x00000000, 0x1db71064, 0x3b6e20c8, 0x26d930ac, 0x76dc4190, 0x6b6b51f4,
		0x4db26158, 0x5005713c, 0xedb88320, 0xf00f9344, 0xd6d6a3e8, 0xcb61b38c,
		0x9b64c2b0, 0x86d3d2d4, 0xa00ae278, 0xbdbdf21c};
	static uint8_t row[GL_SCENE_WIDTH * 4u];
	uint32_t c = 0xffffffffu;

	for (unsigned int y = 0; y < GL_SCENE_HEIGHT; y++) {
		memcpy(row, &px[y * sizeof(row)], sizeof(row));
		for (size_t i = 0; i < sizeof(row); i++) {
			c ^= row[i];
			c = (c >> 4) ^ t[c & 15u];
			c = (c >> 4) ^ t[c & 15u];
		}
	}
	return ~c;
}

uint32_t gl_scene_check(const uint8_t *px, uint32_t *crc, const struct gl_scene_host *h)
{
	/* clear of the letter; in every quarter, near every corner */
	static const uint16_t rect[][2] = {{8, 8},     {1015, 8},   {8, 567},   {1015, 567},
					   {700, 100}, {900, 300},  {512, 400}, {200, 450},
					   {800, 500}, {60, 300}};
	static const uint16_t out[][2] = {{4, 4},     {1275, 4},  {4, 715},   {1275, 715},
					  {120, 360}, {1159, 360}, {640, 64}, {640, 655}};
	uint32_t wrong = 0;
	float want[3];

	s_host = h;
	for (unsigned int c = 0; c < 3u; c++) {
		want[c] = s_clear[c];
	}
	for (size_t i = 0; i < sizeof(out) / sizeof(out[0]); i++) {
		wrong += wrong_at(px, "the clear", out[i][0], out[i][1], want, 1.0f);
	}
	for (size_t i = 0; i < sizeof(rect) / sizeof(rect[0]); i++) {
		for (unsigned int c = 0; c < 3u; c++) {
			want[c] = blend(rect[i][0], rect[i][1], c);
		}
		wrong += wrong_at(px, "the rectangle", RECT_X + rect[i][0], RECT_Y + rect[i][1],
				  want, 3.0f);
	}
	for (unsigned int y = 0; y < LETTER; y++) {
		for (unsigned int x = 0; x < LETTER; x++) {
			const unsigned int on = (s_letter[y] >> (7u - x)) & 1u;
			const unsigned int side = LETTER_W / LETTER;

			for (unsigned int c = 0; c < 3u; c++) {
				want[c] = on ? s_orange[c] : 0.0f;
			}
			wrong += wrong_at(px, "the letter", LETTER_X + x * side + side / 2u,
					  LETTER_Y + y * side + side / 2u, want, 1.0f);
		}
	}
	*crc = crc32_of(px);
	return wrong;
}
