/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * opi_gl_spin's OpenGL ES 2.0 program (spin_scene.h): opi_gl_tri's shaders and
 * letter with a rotation. Nothing here knows the board or the GPU.
 */
#include "spin_scene.h"

#include <math.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>

#include <GLES2/gl2.h>

/* place: the shape's half size and its centre, in clip space; turn: the
 * cosine and the sine of its angle. */
static const char s_vert[] =
	"uniform vec4 place;\n"
	"uniform vec2 turn;\n"
	"attribute vec2 pos;\n"
	"attribute vec4 colour;\n"
	"attribute vec2 uv;\n"
	"varying vec4 v_colour;\n"
	"varying vec2 v_uv;\n"
	"void main() {\n"
	"    vec2 p = vec2(pos.x * turn.x - pos.y * turn.y, pos.x * turn.y + pos.y * turn.x);\n"
	"    v_colour = colour;\n"
	"    v_uv = uv;\n"
	"    gl_Position = vec4(p * place.xy + place.zw, 0.0, 1.0);\n"
	"}\n";
static const char s_frag[] =
	"precision mediump float;\n"
	"uniform sampler2D tex;\n"
	"varying vec4 v_colour;\n"
	"varying vec2 v_uv;\n"
	"void main() {\n"
	"    gl_FragColor = v_colour * texture2D(tex, v_uv);\n"
	"}\n";

struct vertex {
	GLfloat pos[2];
	GLubyte colour[4];
	GLfloat uv[2];
};

/* Bottom left, bottom right, top left, top right: the square's, then the
 * bar's, whose texture coordinates stay on the letter's lit stem. */
#define LIT_U (2.5f / 8.0f)
#define LIT_V 0.5f
static const struct vertex s_vertices[8] = {
	{{-1.0f, -1.0f}, {255, 0, 0, 255}, {0.0f, 0.0f}},
	{{1.0f, -1.0f}, {0, 255, 0, 255}, {1.0f, 0.0f}},
	{{-1.0f, 1.0f}, {0, 0, 255, 255}, {0.0f, 1.0f}},
	{{1.0f, 1.0f}, {255, 255, 0, 255}, {1.0f, 1.0f}},
	{{-1.0f, -1.0f}, {255, 255, 255, 255}, {LIT_U, LIT_V}},
	{{1.0f, -1.0f}, {255, 255, 255, 255}, {LIT_U, LIT_V}},
	{{-1.0f, 1.0f}, {255, 255, 255, 255}, {LIT_U, LIT_V}},
	{{1.0f, 1.0f}, {255, 255, 255, 255}, {LIT_U, LIT_V}},
};
static const GLushort s_indices[12] = {0, 1, 2, 2, 1, 3, 4, 5, 6, 6, 5, 7};

/* opi_gl_tri's letter, a bit a texel, bit 7 the leftmost, the top row first. */
#define LETTER 8u
static const uint8_t s_letter[LETTER] = {0x00, 0x7e, 0x60, 0x60, 0x7c, 0x60, 0x60, 0x00};
#define GROUND 64u /* the ground's brightness beside the letter's 255 */

#define SQUARE 400u
#define BAR    32u

static const uint8_t s_clear[3] = {0, 64, 72};

static void (*s_line)(const char *text);
static EGLDisplay s_dpy;
static EGLSurface s_surf;
static GLint s_place, s_turn;

__attribute__((format(printf, 1, 2))) static void say(const char *fmt, ...)
{
	char b[200];
	va_list ap;

	va_start(ap, fmt);
	(void)vsnprintf(b, sizeof(b), fmt, ap);
	va_end(ap);
	s_line(b);
}

static GLuint compile(GLenum kind, const char *src)
{
	const GLuint s = glCreateShader(kind);
	char log[160] = "";
	GLint ok = 0;

	glShaderSource(s, 1, &src, NULL);
	glCompileShader(s);
	glGetShaderiv(s, GL_COMPILE_STATUS, &ok);
	if (!ok) {
		glGetShaderInfoLog(s, sizeof(log), NULL, log);
		say("glCompileShader: FAILED: %s", log);
	}
	return ok ? s : 0;
}

static GLuint program(void)
{
	const GLuint vs = compile(GL_VERTEX_SHADER, s_vert);
	const GLuint fs = compile(GL_FRAGMENT_SHADER, s_frag);
	const GLuint p = glCreateProgram();
	char log[160] = "";
	GLint ok = 0;

	if (vs == 0 || fs == 0) {
		return 0;
	}
	glAttachShader(p, vs);
	glAttachShader(p, fs);
	glBindAttribLocation(p, 0, "pos");
	glBindAttribLocation(p, 1, "colour");
	glBindAttribLocation(p, 2, "uv");
	glLinkProgram(p);
	glGetProgramiv(p, GL_LINK_STATUS, &ok);
	if (!ok) {
		glGetProgramInfoLog(p, sizeof(log), NULL, log);
		say("glLinkProgram: FAILED: %s", log);
	}
	return ok ? p : 0;
}

static void letter_texture(void)
{
	static GLubyte rgba[LETTER * LETTER * 4u];
	GLuint t = 0;

	for (unsigned int y = 0; y < LETTER; y++) {
		for (unsigned int x = 0; x < LETTER; x++) {
			/* an image's first row is GL's bottom one */
			const bool on = (s_letter[LETTER - 1u - y] >> (7u - x)) & 1u;

			memset(&rgba[(y * LETTER + x) * 4u], on ? 255 : (int)GROUND, 3);
			rgba[(y * LETTER + x) * 4u + 3u] = 255;
		}
	}
	glGenTextures(1, &t);
	glBindTexture(GL_TEXTURE_2D, t);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
	glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, LETTER, LETTER, 0, GL_RGBA, GL_UNSIGNED_BYTE, rgba);
}

static int egl_up(const struct gles_native_window *win)
{
	static const EGLint want[] = {EGL_SURFACE_TYPE, EGL_WINDOW_BIT, EGL_RENDERABLE_TYPE,
				      EGL_OPENGL_ES2_BIT, EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8,
				      EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8, EGL_NONE};
	static const EGLint es2[] = {EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE};
	struct gles_native_window w = *win;
	EGLConfig cfg = NULL;
	EGLint n = 0, buffer = 0;
	EGLContext ctx;

	s_dpy = eglGetDisplay(EGL_DEFAULT_DISPLAY);
	if (!eglInitialize(s_dpy, NULL, NULL) || !eglChooseConfig(s_dpy, want, &cfg, 1, &n) ||
	    n < 1) {
		say("eglInitialize or eglChooseConfig: FAILED 0x%x", (unsigned int)eglGetError());
		return -1;
	}
	s_surf = eglCreateWindowSurface(s_dpy, cfg, &w, NULL);
	ctx = eglCreateContext(s_dpy, cfg, EGL_NO_CONTEXT, es2);
	if (s_surf == EGL_NO_SURFACE || ctx == EGL_NO_CONTEXT ||
	    !eglMakeCurrent(s_dpy, s_surf, s_surf, ctx)) {
		say("the window surface or the context: FAILED 0x%x", (unsigned int)eglGetError());
		return -1;
	}
	if (!eglQueryContext(s_dpy, ctx, EGL_RENDER_BUFFER, &buffer) || buffer != EGL_BACK_BUFFER) {
		say("the window is not double-buffered: 0x%x", (unsigned int)buffer);
		return -1;
	}
	say("GL: %s, %s", (const char *)glGetString(GL_RENDERER), (const char *)glGetString(GL_VERSION));
	return 0;
}

int spin_scene_open(const struct gles_native_window *win, void (*line)(const char *text),
		    void (*alive)(void))
{
	GLuint prog, buf[2];

	s_line = line;
	if (egl_up(win) != 0) {
		return -1;
	}
	alive();
	prog = program();
	if (prog == 0) {
		return -1;
	}
	alive();
	glUseProgram(prog);
	s_place = glGetUniformLocation(prog, "place");
	s_turn = glGetUniformLocation(prog, "turn");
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
	letter_texture();
	glViewport(0, 0, (GLsizei)SPIN_WIDTH, (GLsizei)SPIN_HEIGHT);
	glClearColor((float)s_clear[0] / 255.0f, (float)s_clear[1] / 255.0f,
		     (float)s_clear[2] / 255.0f, 1.0f);
	return 0;
}

void spin_scene_draw(uint32_t n)
{
	const float a = 6.2831853f * (float)(n % SPIN_TURN) / (float)SPIN_TURN;
	const float sx = 2.0f / (float)SPIN_WIDTH, sy = 2.0f / (float)SPIN_HEIGHT;
	const uint32_t bar = (n % (SPIN_WIDTH / SPIN_BAR_STEP)) * SPIN_BAR_STEP;

	glClear(GL_COLOR_BUFFER_BIT);
	glUniform4f(s_place, (float)SQUARE * 0.5f * sx, (float)SQUARE * 0.5f * sy, 0.0f, 0.0f);
	glUniform2f(s_turn, cosf(a), sinf(a));
	glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, (const void *)0);
	glUniform4f(s_place, (float)BAR * 0.5f * sx, 1.0f,
		    ((float)bar + (float)BAR * 0.5f) * sx - 1.0f, 0.0f);
	glUniform2f(s_turn, 1.0f, 0.0f);
	glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT,
		       (const void *)(uintptr_t)(6u * sizeof(GLushort)));
}

int spin_scene_swap(void)
{
	if (!eglSwapBuffers(s_dpy, s_surf)) {
		say("eglSwapBuffers: FAILED 0x%x", (unsigned int)eglGetError());
		return -1;
	}
	return 0;
}

/* A texel of the letter in the square, the top row first. */
struct point {
	uint8_t col, row;
};

uint32_t spin_scene_check(void)
{
	/* lit, then ground; in every quarter of the square */
	static const struct point in[] = {{2, 1}, {5, 1}, {1, 5}, {4, 4}, {6, 6}, {5, 5}, {0, 0}, {7, 7}};
	static const struct {
		uint16_t x, y; /* from the bottom left corner, GL's */
		uint8_t want[3];
	} out[] = {{16, 4, {255, 255, 255}},  {16, 360, {255, 255, 255}}, {16, 715, {255, 255, 255}},
		   {40, 360, {0, 64, 72}},    {430, 360, {0, 64, 72}},    {849, 360, {0, 64, 72}},
		   {1275, 715, {0, 64, 72}},  {640, 100, {0, 64, 72}}};
	uint32_t wrong = 0;
	GLenum e;

	for (size_t i = 0; i < sizeof(in) / sizeof(in[0]) + sizeof(out) / sizeof(out[0]); i++) {
		const size_t k = i - sizeof(in) / sizeof(in[0]);
		float want[3];
		GLubyte p[4] = {0};
		GLint x, y;

		if (i < sizeof(in) / sizeof(in[0])) {
			const bool on = (s_letter[in[i].row] >> (7u - in[i].col)) & 1u;
			const float u = ((float)in[i].col + 0.5f) / (float)LETTER;
			const float v = 1.0f - ((float)in[i].row + 0.5f) / (float)LETTER;

			x = (GLint)((SPIN_WIDTH - SQUARE) / 2u + (in[i].col * 2u + 1u) * SQUARE / 16u);
			y = (GLint)((SPIN_HEIGHT + SQUARE) / 2u - (in[i].row * 2u + 1u) * SQUARE / 16u);
			for (unsigned int c = 0; c < 3u; c++) {
				const float bl = s_vertices[0].colour[c], br = s_vertices[1].colour[c];
				const float tl = s_vertices[2].colour[c], tr = s_vertices[3].colour[c];

				/* the triangles meet on the diagonal u + v = 1 */
				want[c] = u + v <= 1.0f ? bl + (br - bl) * u + (tl - bl) * v
							: tr + (tl - tr) * (1.0f - u) + (br - tr) * (1.0f - v);
				want[c] *= on ? 1.0f : (float)GROUND / 255.0f;
			}
		} else {
			x = out[k].x;
			y = out[k].y;
			for (unsigned int c = 0; c < 3u; c++) {
				want[c] = out[k].want[c];
			}
		}
		glReadPixels(x, y, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, p);
		for (unsigned int c = 0; c < 3u; c++) {
			if (fabsf((float)p[c] - want[c]) > 3.0f) {
				say("  at %d,%d: (%u, %u, %u), expected (%u, %u, %u)", (int)x, (int)y,
				    p[0], p[1], p[2], (unsigned int)(want[0] + 0.5f),
				    (unsigned int)(want[1] + 0.5f), (unsigned int)(want[2] + 0.5f));
				wrong++;
				break;
			}
		}
	}
	e = glGetError();
	if (e != GL_NO_ERROR) {
		say("glGetError 0x%x", (unsigned int)e);
		wrong++;
	}
	return wrong;
}
