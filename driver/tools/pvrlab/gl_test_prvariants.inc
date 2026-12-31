/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* gl_test case 271 (prvariants), arms e and f: their ES 3.00 programs.
 * Included by gl_test.c, which holds the case.
 *
 * Both take case 217's vertices (cuv_attribs: position, colour, uv = 1) and
 * hand on the same six components as color_uv.vert, so a layer fills as much
 * parameter memory as in the other arms.
 *
 *   e  one uvec4 output. A vertex colour holds whole numbers up to 65535,
 *      exact in a float; the half added before the conversion takes up the
 *      rounding of the interpolation.
 *   f  two outputs: the colour, and at attachment 1 its complement, which
 *      differs from it in every channel. */
static const char prv_es300_vs_src[] =
	"#version 300 es\n"
	"layout(location = 0) in highp vec4 a_pos;\n"
	"layout(location = 1) in highp vec4 a_color;\n"
	"layout(location = 2) in highp vec2 a_uv;\n"
	"out highp vec4 v_color;\n"
	"out highp vec2 v_uv;\n"
	"void main()\n"
	"{\n"
	"    gl_Position = a_pos;\n"
	"    v_color = a_color;\n"
	"    v_uv = a_uv;\n"
	"}\n";

static const char prv_uint_fs_src[] =
	"#version 300 es\n"
	"precision highp float;\n"
	"in highp vec4 v_color;\n"
	"in highp vec2 v_uv;\n"
	"layout(location = 0) out highp uvec4 o_v;\n"
	"void main()\n"
	"{\n"
	"    o_v = uvec4(v_color * vec4(v_uv, 1.0, 1.0) + 0.5);\n"
	"}\n";

static const char prv_two_fs_src[] =
	"#version 300 es\n"
	"precision highp float;\n"
	"in highp vec4 v_color;\n"
	"in highp vec2 v_uv;\n"
	"layout(location = 0) out highp vec4 o_first;\n"
	"layout(location = 1) out highp vec4 o_second;\n"
	"void main()\n"
	"{\n"
	"    vec4 c = v_color * vec4(v_uv, 1.0, 1.0);\n"
	"    o_first = c;\n"
	"    o_second = vec4(1.0 - c.rgb, 1.0);\n"
	"}\n";

static GLuint prv_uint_program(void)
{
	return link_program(prv_es300_vs_src, prv_uint_fs_src);
}

static GLuint prv_two_program(void)
{
	return link_program(prv_es300_vs_src, prv_two_fs_src);
}
