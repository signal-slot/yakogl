/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2027 Signal Slot, Inc. */
/*
 * The pictures of ms_wide_line.h: one line at a time into a renderbuffer of 4
 * samples, resolved by glBlitFramebuffer, and the same line into one of a
 * single sample. OpenGL ES 3.0 and the C library only.
 *
 * Red is 1 along the whole line, so the red of a resolved pixel is its
 * coverage. In the `vary` pictures green runs from 0 at the first end to 1 at
 * the second, so green says where along the line a pixel's colour was taken.
 */
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>

#include <GLES3/gl3.h>

#include "ms_wide_line.h"

#define SIZE    64
#define SAMPLES 4

/* The ends in 1/1000 pixel, y up. Off the pixel grid, so that no edge of a
 * shape lies on a pixel's border for the widths drawn. */
static const struct direction {
	const char *name;
	int x0, y0, x1, y1;
} directions[] = {
	{"horizontal", 12300, 32200, 51600, 32200},
	{"vertical", 32200, 12300, 32200, 51600},
	{"diagonal", 14300, 15100, 48900, 49700},
	{"shallow", 10300, 24200, 53700, 37400},
};

static const char vs_src[] = "#version 300 es\n"
			     "layout(location = 0) in vec2 a_pos;\n"
			     "layout(location = 1) in vec4 a_color;\n"
			     "out vec4 v_color;\n"
			     "void main() {\n"
			     "    gl_Position = vec4(a_pos, 0.0, 1.0);\n"
			     "    v_color = a_color;\n"
			     "}\n";

static const char fs_src[] = "#version 300 es\n"
			     "precision highp float;\n"
			     "in vec4 v_color;\n"
			     "layout(location = 0) out vec4 o_color;\n"
			     "void main() {\n"
			     "    o_color = v_color;\n"
			     "}\n";

struct target {
	const char *name;
	GLuint draw, read; /* the same framebuffer without a resolve */
	GLint samples;
};

static void (*emit)(const char *line);
static uint32_t crc;
static int errors;
static uint8_t pixels[SIZE][SIZE][4];

/* CRC-32 as zlib's, of the line without its tag and with a newline. */
static void crc_line(const char *s)
{
	int more = 1;

	while (more) {
		uint8_t c = *s != '\0' ? (uint8_t)*s++ : (uint8_t)'\n';

		more = c != '\n';
		crc ^= c;
		for (int bit = 0; bit < 8; bit++) {
			crc = crc >> 1 ^ ((crc & 1u) != 0u ? 0xedb88320u : 0u);
		}
	}
}

#if defined(__GNUC__)
__attribute__((format(printf, 1, 2)))
#endif
static void say(const char *fmt, ...)
{
	static char line[sizeof(MS_WIDE_LINE_TAG) + 2 * SIZE + 128];
	const size_t tag = sizeof(MS_WIDE_LINE_TAG) - 1;
	va_list ap;

	for (size_t i = 0; i < tag; i++) {
		line[i] = MS_WIDE_LINE_TAG[i];
	}
	va_start(ap, fmt);
	(void)vsnprintf(line + tag, sizeof(line) - tag, fmt, ap);
	va_end(ap);
	crc_line(line + tag);
	emit(line);
}

/* Prints every pending GL error; nonzero when there was one. */
static int gl_failed(const char *what)
{
	int failed = 0;

	/* bounded: a lost context may answer with an error for ever */
	for (int i = 0; i < 8; i++) {
		GLenum e = glGetError();

		if (e == GL_NO_ERROR) {
			break;
		}
		say("error %s: GL error 0x%04x", what, (unsigned int)e);
		errors++;
		failed = 1;
	}
	return failed;
}

static GLuint shader(GLenum type, const char *src)
{
	GLuint s = glCreateShader(type);
	GLint ok = GL_FALSE;

	glShaderSource(s, 1, &src, NULL);
	glCompileShader(s);
	glGetShaderiv(s, GL_COMPILE_STATUS, &ok);
	if (ok != GL_TRUE) {
		char log[96] = "";

		glGetShaderInfoLog(s, sizeof(log), NULL, log);
		say("error %s shader: %s", type == GL_VERTEX_SHADER ? "vertex" : "fragment", log);
		errors++;
	}
	return s;
}

static int program(void)
{
	GLuint p = glCreateProgram();
	GLint ok = GL_FALSE;

	glAttachShader(p, shader(GL_VERTEX_SHADER, vs_src));
	glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs_src));
	glLinkProgram(p);
	glGetProgramiv(p, GL_LINK_STATUS, &ok);
	if (ok != GL_TRUE) {
		say("error link");
		errors++;
		return -1;
	}
	glUseProgram(p);
	return gl_failed("program") ? -1 : 0;
}

/* A framebuffer with one RGBA8 renderbuffer; its GL_SAMPLES in *samples. */
static GLuint framebuffer(const char *name, GLsizei ask, GLint *samples)
{
	GLuint fbo, rbo;
	GLenum status;

	glGenRenderbuffers(1, &rbo);
	glBindRenderbuffer(GL_RENDERBUFFER, rbo);
	if (ask > 0) {
		glRenderbufferStorageMultisample(GL_RENDERBUFFER, ask, GL_RGBA8, SIZE, SIZE);
	} else {
		glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, SIZE, SIZE);
	}
	glGenFramebuffers(1, &fbo);
	glBindFramebuffer(GL_FRAMEBUFFER, fbo);
	glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rbo);
	status = glCheckFramebufferStatus(GL_FRAMEBUFFER);
	*samples = 0;
	glGetIntegerv(GL_SAMPLES, samples);
	if (gl_failed(name)) {
		return 0;
	}
	if (status != GL_FRAMEBUFFER_COMPLETE) {
		say("error %s: framebuffer status 0x%04x", name, (unsigned int)status);
		errors++;
		return 0;
	}
	return fbo;
}

/* '0' to '4': quarters of full red, two steps of 255 beside each allowed; '?':
 * a red that no number of four samples gives. */
static char level(uint8_t red)
{
	for (int n = 0; n <= SAMPLES; n++) {
		int off = (int)red * SAMPLES - n * 255;

		if (off >= -2 * SAMPLES && off <= 2 * SAMPLES) {
			return (char)('0' + n);
		}
	}
	return '?';
}

/* The rows from the top down, as the picture stands. */
static void print_pixels(int vary)
{
	static const char hex[] = "0123456789abcdef";

	for (int y = SIZE - 1; y >= 0; y--) {
		char row[SIZE + 1];

		for (int x = 0; x < SIZE; x++) {
			row[x] = level(pixels[y][x][0]);
		}
		row[SIZE] = '\0';
		say("cov %02d %s", y, row);
	}
	for (int y = SIZE - 1; vary && y >= 0; y--) {
		char row[2 * SIZE + 1];
		int drawn = 0;

		for (int x = 0; x < SIZE; x++) {
			drawn |= pixels[y][x][0] | pixels[y][x][1];
			row[2 * x] = hex[pixels[y][x][1] >> 4];
			row[2 * x + 1] = hex[pixels[y][x][1] & 15];
		}
		row[2 * SIZE] = '\0';
		if (drawn) { /* a row that is not printed is all zero */
			say("grn %02d %s", y, row);
		}
	}
}

static float ndc(int milli)
{
	return (float)milli / (SIZE * 500.0f) - 1.0f;
}

/* Returns 1 when the picture was drawn, read back and printed. */
static int picture(const struct target *t, const struct direction *d, int width, int vary)
{
	const float end0 = vary ? 0.0f : 1.0f;
	const GLfloat v[2][6] = {
		{ndc(d->x0), ndc(d->y0), 1.0f, end0, end0, 1.0f},
		{ndc(d->x1), ndc(d->y1), 1.0f, 1.0f, end0, 1.0f},
	};
	char name[48];

	(void)snprintf(name, sizeof(name), "%s-%s-w%d.%03d-%s", t->name, d->name, width / 1000,
		       width % 1000, vary ? "vary" : "flat");

	glBindFramebuffer(GL_FRAMEBUFFER, t->draw);
	glClear(GL_COLOR_BUFFER_BIT);
	glBufferData(GL_ARRAY_BUFFER, sizeof(v), v, GL_STREAM_DRAW);
	glLineWidth((float)width / 1000.0f);
	glDrawArrays(GL_LINES, 0, 2);
	if (t->read != t->draw) {
		glBindFramebuffer(GL_DRAW_FRAMEBUFFER, t->read);
		glBlitFramebuffer(0, 0, SIZE, SIZE, 0, 0, SIZE, SIZE, GL_COLOR_BUFFER_BIT,
				  GL_NEAREST);
		glBindFramebuffer(GL_READ_FRAMEBUFFER, t->read);
	}
	glReadPixels(0, 0, SIZE, SIZE, GL_RGBA, GL_UNSIGNED_BYTE, pixels);
	if (gl_failed(name)) {
		return 0;
	}

	crc = 0xffffffffu;
	say("begin %s samples=%d width=%d ends=%d,%d,%d,%d", name, (int)t->samples, width, d->x0,
	    d->y0, d->x1, d->y1);
	print_pixels(vary);
	say("end %s crc32=%08x", name, (unsigned int)(crc ^ 0xffffffffu));
	return 1;
}

int ms_wide_line_run(void (*print)(const char *line), void (*alive)(void))
{
	int widths[4] = {1000, 5000, 10000, 0};
	struct target targets[2] = {{.name = "4x"}, {.name = "1x"}};
	GLfloat range[2] = {0.0f, 0.0f};
	GLint max_samples = 0, subpixel_bits = 0, ignored;
	GLuint resolved, vbo;
	int pictures = 0;

	emit = print;
	errors = 0;
	(void)gl_failed("before the probe");
	glGetIntegerv(GL_MAX_SAMPLES, &max_samples);
	glGetIntegerv(GL_SUBPIXEL_BITS, &subpixel_bits);
	glGetFloatv(GL_ALIASED_LINE_WIDTH_RANGE, range);
	widths[3] = (int)(range[1] * 1000.0f + 0.5f);

	say("probe format=1 size=%d subpixel_bits=%d", SIZE, (int)subpixel_bits);
	say("GL_RENDERER %s", (const char *)glGetString(GL_RENDERER));
	say("GL_VERSION %s", (const char *)glGetString(GL_VERSION));
	say("GL_MAX_SAMPLES %d", (int)max_samples);
	say("GL_ALIASED_LINE_WIDTH_RANGE %d.%03d %d.%03d", (int)(range[0] * 1000.0f + 0.5f) / 1000,
	    (int)(range[0] * 1000.0f + 0.5f) % 1000, widths[3] / 1000, widths[3] % 1000);

	targets[0].draw = framebuffer("4x", SAMPLES, &targets[0].samples);
	resolved = framebuffer("resolve", 0, &ignored);
	targets[0].read = resolved;
	targets[1].draw = framebuffer("1x", 0, &targets[1].samples);
	targets[1].read = targets[1].draw;
	say("GL_SAMPLES %d in the 4x framebuffer, %d in the 1x one", (int)targets[0].samples,
	    (int)targets[1].samples);

	glGenBuffers(1, &vbo);
	glBindBuffer(GL_ARRAY_BUFFER, vbo);
	glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, 6 * sizeof(GLfloat), (const void *)0);
	glVertexAttribPointer(1, 4, GL_FLOAT, GL_FALSE, 6 * sizeof(GLfloat),
			      (const void *)(2 * sizeof(GLfloat)));
	glEnableVertexAttribArray(0);
	glEnableVertexAttribArray(1);
	glViewport(0, 0, SIZE, SIZE);
	glDisable(GL_DITHER);
	glClearColor(0.0f, 0.0f, 0.0f, 1.0f);

	if (program() == 0) {
		for (int i = 0; i < 2 * 4 * 4 * 2; i++) {
			const struct target *t = &targets[i / 32];
			const int w = i / 2 % 4;

			if (t->draw == 0 || t->read == 0) {
				continue; /* its error is printed */
			}
			/* a width outside the range is clamped by the GL, and the
			 * top of the range may be one of the other widths */
			if (w < 3 && widths[w] >= widths[3]) {
				continue;
			}
			if (alive != NULL) {
				alive();
			}
			pictures += picture(t, &directions[i / 8 % 4], widths[w], i % 2);
		}
	}
	say("done pictures=%d errors=%d", pictures, errors);
	return errors;
}
