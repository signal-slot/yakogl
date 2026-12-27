/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The frames of fault_scene.h. A shader that hangs is a real one: a loop
 * whose end is a uniform, so the compiler can neither unroll nor drop it.
 */
#include "fault_scene.h"

#include <stddef.h>
#include <stdio.h>

#include <GLES2/gl2.h>

#include "spin_scene.h"

#define LOOP(x)                                                                                    \
	"    for (int i = 0; i < 2000000000; i++) {\n"                                              \
	"        if (i >= rounds) break;\n"                                                         \
	"        " x " = fract(" x " * 1.7 + 0.31);\n"                                              \
	"    }\n"

static const char s_vert_loop[] =
	"uniform int rounds;\n"
	"attribute vec2 pos;\n"
	"varying float v;\n"
	"void main() {\n"
	"    float x = pos.x;\n"
	LOOP("x")
	"    v = x;\n"
	/* the position too: the GPU runs it apart from the varyings */
	"    gl_Position = vec4(pos, x * 0.5, 1.0);\n"
	"}\n";
static const char s_frag_plain[] =
	"precision mediump float;\n"
	"varying float v;\n"
	"void main() {\n"
	"    gl_FragColor = vec4(v, 0.5, 0.0, 1.0);\n"
	"}\n";
static const char s_vert_plain[] =
	"attribute vec2 pos;\n"
	"varying float v;\n"
	"void main() {\n"
	"    v = pos.x;\n"
	"    gl_Position = vec4(pos, 0.0, 1.0);\n"
	"}\n";
static const char s_frag_loop[] =
	"precision highp float;\n"
	"precision highp int;\n"
	"uniform int rounds;\n"
	"varying float v;\n"
	"void main() {\n"
	"    float x = v;\n"
	LOOP("x")
	"    gl_FragColor = vec4(x, 0.5, 0.0, 1.0);\n"
	"}\n";

/* spin_scene.c's first square, FAULT_LAYERS times */
static GLushort s_layers[6u * FAULT_LAYERS];

static GLuint s_vertex_loop, s_fragment_loop, s_many;
static GLint s_slow = FAULT_SLOW_FIRST;

static GLuint program(const char *vert, const char *frag, void (*line)(const char *text))
{
	static const GLenum kinds[2] = {GL_VERTEX_SHADER, GL_FRAGMENT_SHADER};
	const char *const src[2] = {vert, frag};
	const GLuint p = glCreateProgram();
	char log[160] = "", b[200];
	GLint ok = 0;

	for (unsigned int i = 0; i < 2u; i++) {
		const GLuint s = glCreateShader(kinds[i]);

		glShaderSource(s, 1, &src[i], NULL);
		glCompileShader(s);
		glGetShaderiv(s, GL_COMPILE_STATUS, &ok);
		if (!ok) {
			glGetShaderInfoLog(s, sizeof(log), NULL, log);
			(void)snprintf(b, sizeof(b), "glCompileShader: FAILED: %s", log);
			line(b);
			return 0;
		}
		glAttachShader(p, s);
	}
	/* spin_scene.c's positions */
	glBindAttribLocation(p, 0, "pos");
	glLinkProgram(p);
	glGetProgramiv(p, GL_LINK_STATUS, &ok);
	if (!ok) {
		glGetProgramInfoLog(p, sizeof(log), NULL, log);
		(void)snprintf(b, sizeof(b), "glLinkProgram: FAILED: %s", log);
		line(b);
		return 0;
	}
	return p;
}

int fault_scene_open(void (*line)(const char *text), void (*alive)(void))
{
	static const GLushort square[6] = {0, 1, 2, 2, 1, 3};
	GLint was = 0;

	s_vertex_loop = program(s_vert_loop, s_frag_plain, line);
	alive();
	s_fragment_loop = program(s_vert_plain, s_frag_loop, line);
	alive();
	if (s_vertex_loop == 0 || s_fragment_loop == 0) {
		return -1;
	}
	for (size_t i = 0; i < sizeof(s_layers) / sizeof(s_layers[0]); i++) {
		s_layers[i] = square[i % 6u];
	}
	glGetIntegerv(GL_ELEMENT_ARRAY_BUFFER_BINDING, &was);
	glGenBuffers(1, &s_many);
	glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, s_many);
	glBufferData(GL_ELEMENT_ARRAY_BUFFER, sizeof(s_layers), s_layers, GL_STATIC_DRAW);
	glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, (GLuint)was);
	return glGetError() == GL_NO_ERROR ? 0 : -1;
}

void fault_scene_slow(int32_t rounds)
{
	s_slow = rounds;
}

void fault_scene_draw(enum fault_frame f)
{
	const GLuint p = f == FAULT_FRAGMENT_HANGS ? s_fragment_loop : s_vertex_loop;
	GLint prog = 0, elements = 0;
	GLsizei n = 6;

	if (f == FAULT_ORDINARY) {
		spin_scene_draw(0);
		return;
	}
	glGetIntegerv(GL_CURRENT_PROGRAM, &prog);
	glGetIntegerv(GL_ELEMENT_ARRAY_BUFFER_BINDING, &elements);
	glUseProgram(p);
	glUniform1i(glGetUniformLocation(p, "rounds"),
		    f == FAULT_VERTEX_SLOW ? s_slow
					   : (f == FAULT_MANY ? 1 : FAULT_HANG_ROUNDS));
	if (f == FAULT_MANY) {
		glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, s_many);
		n = (GLsizei)(6u * FAULT_LAYERS);
	}
	glClear(GL_COLOR_BUFFER_BIT);
	glDrawElements(GL_TRIANGLES, n, GL_UNSIGNED_SHORT, (const void *)0);
	glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, (GLuint)elements);
	glUseProgram((GLuint)prog);
}
