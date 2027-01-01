// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
/* ---- case 261: the GC7000UL front end's cost per index (ferate) -----------
 * Included by gl_test.c after the other .inc cases (it uses that file's static
 * helpers and is built wherever gl_test.c is, with no build-file change).
 *
 * Map line layers (Mapbox Streets) cost about 100 ns of GPU time per index on
 * the GC7000UL even with a one-matrix vertex shader, no varyings and only
 * zero-area triangles. This case draws such triangles (every vertex on one
 * horizontal line, so no triangle covers a pixel) in arms that change one
 * thing at a time:
 *
 *   - the attribute arrays: 1, 2 or 7, each in its own buffer or interleaved
 *     in one; the Mapbox line layout (SHORT x2 integer + UNSIGNED_BYTE x4 in
 *     one buffer of stride 8) against the same in two tight buffers, and
 *     against FLOAT x2 + UNSIGNED_BYTE x4 (stride 12);
 *   - glDrawArrays against glDrawElements (u16);
 *   - one draw of FER_N indices against draws of 6000 and 1000;
 *   - sequential indices against the Mapbox quad pattern (0,1,2,1,3,2 per
 *     four vertices).
 *
 * Each arm runs once to warm up, then FER_REPS times, each between two
 * glFinish calls, with the driver's counters read around it
 * (gc_render_perf: the kick's submit..retire time and the HI cycle counters;
 * the MC profile counters FE and SH, a different signal each repetition).
 * One line an arm: "gl_test: ferate <arm>: <indices> idx, <draws> draws,
 * busy <us> us min, <ns>.<cc> ns/idx, <cyc> cyc/idx, rd <b> B/idx, ...".
 * PASS when no GL error is raised; the numbers are a log only. GC7000UL
 * (Zephyr) only, SKIP elsewhere. Not in the set; by number.
 * ------------------------------------------------------------------------- */
#if defined(GL_TEST_VIVANTE) && defined(__ZEPHYR__)
#include <gc_render.h>
#include "hw/state_hi.xml.h"

#define FER_N    300000u /* indices an arm */
#define FER_VTX  16384u  /* vertices in each array buffer (u16 indices wrap here) */
#define FER_REPS 5u

static uint16_t fer_idx[FER_N];
/* the largest array: 7 interleaved float2 a vertex, or FER_N float2 */
static float fer_f[FER_N * 2u > FER_VTX * 14u ? FER_N * 2u : FER_VTX * 14u];

static const char fer_fs_src[] =
	"#version 300 es\n"
	"precision mediump float;\n"
	"out vec4 o;\n"
	"void main() { o = vec4(1.0); }\n";

/* one matrix multiply, the Mapbox line shader's position */
static const char fer_vs1_src[] =
	"#version 300 es\n"
	"uniform mat4 u_m;\n"
	"in vec2 a0;\n"
	"void main() { gl_Position = u_m * vec4(a0, 0.0, 1.0); }\n";

/* no arithmetic at all */
static const char fer_vs1p_src[] =
	"#version 300 es\n"
	"in vec2 a0;\n"
	"void main() { gl_Position = vec4(a0 * 0.001, 0.0, 1.0); }\n";

/* the extra inputs times a uniform 0, so the link keeps them */
static const char fer_vs2_src[] =
	"#version 300 es\n"
	"uniform mat4 u_m;\n"
	"uniform float u_z;\n"
	"in vec2 a0;\n"
	"in vec2 a1;\n"
	"void main() { gl_Position = u_m * vec4(a0, 0.0, 1.0) + u_z * vec4(a1, 0.0, 0.0); }\n";

static const char fer_vs7_src[] =
	"#version 300 es\n"
	"uniform mat4 u_m;\n"
	"uniform float u_z;\n"
	"in vec2 a0;\n"
	"in vec2 a1;\n"
	"in vec2 a2;\n"
	"in vec2 a3;\n"
	"in vec2 a4;\n"
	"in vec2 a5;\n"
	"in vec2 a6;\n"
	"void main() { gl_Position = u_m * vec4(a0, 0.0, 1.0) + u_z * vec4(a1 + a2 + a3 + a4 + a5 + a6, 0.0, 0.0); }\n";

/* Mapbox line: a_pos_normal SHORT x2 as an integer, a_data UNSIGNED_BYTE x4 */
static const char fer_vsmb_src[] =
	"#version 300 es\n"
	"uniform mat4 u_m;\n"
	"uniform float u_z;\n"
	"in ivec2 a0;\n"
	"in vec4 a1;\n"
	"void main() { gl_Position = u_m * vec4(vec2(a0 >> 1), 0.0, 1.0) + u_z * a1; }\n";

/* the same with a FLOAT x2 position */
static const char fer_vsmbf_src[] =
	"#version 300 es\n"
	"uniform mat4 u_m;\n"
	"uniform float u_z;\n"
	"in vec2 a0;\n"
	"in vec4 a1;\n"
	"void main() { gl_Position = u_m * vec4(a0, 0.0, 1.0) + u_z * a1; }\n";

/* Mapbox line with five per-property arrays (colour, opacity, ...) */
static const char fer_vsmb7_src[] =
	"#version 300 es\n"
	"uniform mat4 u_m;\n"
	"uniform float u_z;\n"
	"in ivec2 a0;\n"
	"in vec4 a1;\n"
	"in vec2 a2;\n"
	"in vec2 a3;\n"
	"in vec2 a4;\n"
	"in vec2 a5;\n"
	"in vec2 a6;\n"
	"void main() { gl_Position = u_m * vec4(vec2(a0 >> 1), 0.0, 1.0)"
	" + u_z * (a1 + vec4(a2 + a3 + a4 + a5 + a6, 0.0, 0.0)); }\n";

/* a texture read at a constant coordinate: the draw has a sampler bound */
static const char fer_fs_tex_src[] =
	"#version 300 es\n"
	"precision mediump float;\n"
	"uniform sampler2D u_t;\n"
	"out vec4 o;\n"
	"void main() { o = texture(u_t, vec2(0.5)); }\n";

/* FP_1B and FP_MB7B: the same sources linked again, a second program to
 * switch to; FP_1T, FP_1TB, FP_MB7T, FP_MB7TB with the texture FS */
enum fer_prog {
	FP_1, FP_1P, FP_2, FP_7, FP_MB, FP_MBF, FP_MB7, FP_1B, FP_1T, FP_1TB, FP_MB7T, FP_MB7TB, FP_COUNT, FP_NONE = 0xff
};
/* per-draw state changes */
#define FF_UNI    1u  /* glUniformMatrix4fv before every draw */
#define FF_PROG   2u  /* switch between prog and prog2 every draw (arrays bound again) */
#define FF_DS     4u  /* depth test LEQUAL and stencil test EQUAL 0 on */
#define FF_RESPEC 8u  /* glVertexAttribPointer of every array again before every draw */
enum fer_layout {
	FL_F1,      /* a0 float2, own buffer */
	FL_F1BIG,   /* a0 float2, FER_N vertices (glDrawArrays) */
	FL_F2SEP,   /* a0, a1 float2, two buffers */
	FL_F2ILV,   /* a0, a1 float2, one buffer, stride 16 */
	FL_F7SEP,   /* a0..a6 float2, seven buffers */
	FL_F7ILV,   /* a0..a6 float2, one buffer, stride 56 */
	FL_MBILV,   /* SHORT2 int + UBYTE4, one buffer, stride 8 */
	FL_MBTIGHT, /* SHORT2 int (stride 4) + UBYTE4 (stride 4), two buffers */
	FL_MBF,     /* FLOAT2 + UBYTE4, one buffer, stride 12 */
	FL_MB7,     /* FL_MBILV + five float2 buffers */
};
enum fer_draw { FD_QUAD, FD_SEQ, FD_ARRAYS };

static const struct fer_arm {
	const char *name;
	uint8_t prog, layout, draw;
	uint32_t per_draw; /* indices a draw; FER_N: one draw */
	uint8_t prog2;     /* FF_PROG: the other program */
	uint8_t flags;
} fer_arms[] = {
	{ "tiny_e1_quad", FP_1, FL_F1, FD_QUAD, 6u }, /* runs 6 indices only: the kick's own cost */
	{ "e1_quad", FP_1, FL_F1, FD_QUAD, FER_N },
	{ "e1_seq", FP_1, FL_F1, FD_SEQ, FER_N },
	{ "a1_arrays", FP_1, FL_F1BIG, FD_ARRAYS, FER_N },
	{ "e1p_quad", FP_1P, FL_F1, FD_QUAD, FER_N },
	{ "e2_sep_quad", FP_2, FL_F2SEP, FD_QUAD, FER_N },
	{ "e2_ilv_quad", FP_2, FL_F2ILV, FD_QUAD, FER_N },
	{ "e7_sep_quad", FP_7, FL_F7SEP, FD_QUAD, FER_N },
	{ "e7_ilv_quad", FP_7, FL_F7ILV, FD_QUAD, FER_N },
	{ "mb_ilv8_quad", FP_MB, FL_MBILV, FD_QUAD, FER_N },
	{ "mb_tight_quad", FP_MB, FL_MBTIGHT, FD_QUAD, FER_N },
	{ "mbf_ilv12_quad", FP_MBF, FL_MBF, FD_QUAD, FER_N },
	{ "mb7_quad", FP_MB7, FL_MB7, FD_QUAD, FER_N },
	{ "e1_quad_d6000", FP_1, FL_F1, FD_QUAD, 6000u },
	{ "e1_quad_d1000", FP_1, FL_F1, FD_QUAD, 1000u },
	{ "mb7_quad_d6000", FP_MB7, FL_MB7, FD_QUAD, 6000u },
	{ "e7_sep_quad_d6000", FP_7, FL_F7SEP, FD_QUAD, 6000u },
	{ "e1_seq_d6000", FP_1, FL_F1, FD_SEQ, 6000u },
	{ "e1_quad_d1000_uni", FP_1, FL_F1, FD_QUAD, 1000u, FP_NONE, FF_UNI },
	{ "e1_quad_d1000_respec", FP_1, FL_F1, FD_QUAD, 1000u, FP_NONE, FF_RESPEC },
	{ "e1_quad_d1000_prog", FP_1, FL_F1, FD_QUAD, 1000u, FP_1B, FF_PROG },
	{ "e1t_quad_d1000", FP_1T, FL_F1, FD_QUAD, 1000u },
	{ "e1_quad_d1000_ds", FP_1, FL_F1, FD_QUAD, 1000u, FP_NONE, FF_DS },
	{ "e1t_quad_d1000_all", FP_1T, FL_F1, FD_QUAD, 1000u, FP_1TB, FF_UNI | FF_PROG | FF_DS | FF_RESPEC },
	{ "mb7t_quad_d6000_all", FP_MB7T, FL_MB7, FD_QUAD, 6000u, FP_MB7TB, FF_UNI | FF_PROG | FF_DS | FF_RESPEC },
	{ "mb7t_quad_d1000_all", FP_MB7T, FL_MB7, FD_QUAD, 1000u, FP_MB7TB, FF_UNI | FF_PROG | FF_DS | FF_RESPEC },
	{ "mb7t_quad_all", FP_MB7T, FL_MB7, FD_QUAD, FER_N, FP_NONE, FF_UNI | FF_DS },
};

/* the FE and SH signals of each repetition (MC_PROFILE_CONFIG0) */
static const struct {
	const char *fe, *sh;
	uint32_t config0;
} fer_sig[FER_REPS] = {
	{ "fe_out_vtx", "sh_vtx", VIVS_MC_PROFILE_CONFIG0_FE_OUT_VERTEX_COUNT | VIVS_MC_PROFILE_CONFIG0_SH_RENDERED_VERTICE_COUNTER },
	{ "fe_cache_miss", "sh_vs_inst", VIVS_MC_PROFILE_CONFIG0_FE_CACHE_MISS_COUNT | VIVS_MC_PROFILE_CONFIG0_SH_VS_INST_COUNTER },
	{ "fe_cache_lk", "sh_cycles", VIVS_MC_PROFILE_CONFIG0_FE_CACHE_LK_COUNT | VIVS_MC_PROFILE_CONFIG0_SH_SHADER_CYCLES },
	{ "fe_stall", "sh_cycles", VIVS_MC_PROFILE_CONFIG0_FE_STALL_COUNT | VIVS_MC_PROFILE_CONFIG0_SH_SHADER_CYCLES },
	{ "fe_process", "sh_cycles", VIVS_MC_PROFILE_CONFIG0_FE_PROCESS_COUNT | VIVS_MC_PROFILE_CONFIG0_SH_SHADER_CYCLES },
};

/* vertex v's position in units: x along one line, y fixed (no area) */
static float fer_x(uint32_t v) { return (float)(v & 1023u); }
#define FER_Y 512.0f

static GLuint fer_buf(const void *data, size_t bytes)
{
	GLuint b = 0;

	glGenBuffers(1, &b);
	glBindBuffer(GL_ARRAY_BUFFER, b);
	glBufferData(GL_ARRAY_BUFFER, (GLsizeiptr)bytes, data, GL_STATIC_DRAW);
	return b;
}

struct fer_objs {
	GLuint prog[FP_COUNT];
	GLint loc_m[FP_COUNT];
	GLuint tex;
	GLuint ib_quad, ib_seq;
	GLuint f1, f1big, f2ilv, f7[7], f7ilv, mbilv, mbpos, mbdata, mbf;
};

static void fer_make(struct fer_objs *o)
{
	static const char *const vs[FP_COUNT] = {
		fer_vs1_src, fer_vs1p_src, fer_vs2_src, fer_vs7_src, fer_vsmb_src, fer_vsmbf_src, fer_vsmb7_src,
		fer_vs1_src, fer_vs1_src, fer_vs1_src, fer_vsmb7_src, fer_vsmb7_src,
	};
	static const uint32_t texel[4] = { 0xff00ff00u, 0xff00ff00u, 0xff00ff00u, 0xff00ff00u };
	uint8_t *b8 = (uint8_t *)fer_f;

	for (int p = 0; p < FP_COUNT; p++) {
		const bool tex = p == FP_1T || p == FP_1TB || p == FP_MB7T || p == FP_MB7TB;

		o->prog[p] = link_program(vs[p], tex ? fer_fs_tex_src : fer_fs_src);
		o->loc_m[p] = o->prog[p] ? glGetUniformLocation(o->prog[p], "u_m") : -1;
	}
	glGenTextures(1, &o->tex);
	glBindTexture(GL_TEXTURE_2D, o->tex);
	glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, 2, 2, 0, GL_RGBA, GL_UNSIGNED_BYTE, texel);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);

	for (uint32_t i = 0; i < FER_N; i++) {
		uint32_t q = (i / 6u) % (FER_VTX / 4u), b = 4u * q;
		static const uint8_t k[6] = { 0, 1, 2, 1, 3, 2 };

		fer_idx[i] = (uint16_t)(b + k[i % 6u]);
	}
	glGenBuffers(1, &o->ib_quad);
	glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, o->ib_quad);
	glBufferData(GL_ELEMENT_ARRAY_BUFFER, sizeof(fer_idx), fer_idx, GL_STATIC_DRAW);
	for (uint32_t i = 0; i < FER_N; i++)
		fer_idx[i] = (uint16_t)(i % FER_VTX);
	glGenBuffers(1, &o->ib_seq);
	glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, o->ib_seq);
	glBufferData(GL_ELEMENT_ARRAY_BUFFER, sizeof(fer_idx), fer_idx, GL_STATIC_DRAW);
	glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);

	/* float2 arrays: attribute j of vertex v is (x(v) + j, FER_Y) */
	for (uint32_t v = 0; v < FER_VTX; v++) {
		fer_f[2u * v] = fer_x(v);
		fer_f[2u * v + 1u] = FER_Y;
	}
	o->f1 = fer_buf(fer_f, FER_VTX * 8u);
	for (uint32_t j = 0; j < 7u; j++) {
		for (uint32_t v = 0; v < FER_VTX; v++) {
			fer_f[2u * v] = fer_x(v) + (float)j;
			fer_f[2u * v + 1u] = FER_Y;
		}
		o->f7[j] = fer_buf(fer_f, FER_VTX * 8u);
	}
	for (uint32_t v = 0; v < FER_VTX; v++)
		for (uint32_t j = 0; j < 7u; j++) {
			fer_f[14u * v + 2u * j] = fer_x(v) + (float)j;
			fer_f[14u * v + 2u * j + 1u] = FER_Y;
		}
	o->f7ilv = fer_buf(fer_f, FER_VTX * 56u);
	for (uint32_t v = 0; v < FER_VTX; v++)
		for (uint32_t j = 0; j < 2u; j++) {
			fer_f[4u * v + 2u * j] = fer_x(v) + (float)j;
			fer_f[4u * v + 2u * j + 1u] = FER_Y;
		}
	o->f2ilv = fer_buf(fer_f, FER_VTX * 16u);
	/* glDrawArrays: FER_N vertices, every one its own */
	for (uint32_t v = 0; v < FER_N; v++) {
		fer_f[2u * v] = fer_x(v);
		fer_f[2u * v + 1u] = FER_Y;
	}
	o->f1big = fer_buf(fer_f, FER_N * 8u);

	/* Mapbox: pos_normal = (x << 1 | nx, y << 1 | ny), data four bytes */
	for (uint32_t v = 0; v < FER_VTX; v++) {
		int16_t px = (int16_t)(((v & 1023u) << 1) | (v & 1u)), py = (int16_t)((512u << 1) | ((v >> 1) & 1u));
		uint8_t d[4] = { (uint8_t)v, (uint8_t)(v >> 8), 7u, 200u };

		memcpy(b8 + 8u * v, &px, 2);
		memcpy(b8 + 8u * v + 2u, &py, 2);
		memcpy(b8 + 8u * v + 4u, d, 4);
	}
	o->mbilv = fer_buf(b8, FER_VTX * 8u);
	for (uint32_t v = 0; v < FER_VTX; v++)
		memmove(b8 + 4u * v, b8 + 8u * v, 4); /* in place, 4v <= 8v */
	o->mbpos = fer_buf(b8, FER_VTX * 4u);
	for (uint32_t v = 0; v < FER_VTX; v++) {
		uint8_t d[4] = { (uint8_t)v, (uint8_t)(v >> 8), 7u, 200u };

		memcpy(b8 + 4u * v, d, 4);
	}
	o->mbdata = fer_buf(b8, FER_VTX * 4u);
	for (uint32_t v = 0; v < FER_VTX; v++) {
		float p[2] = { fer_x(v), FER_Y };
		uint8_t d[4] = { (uint8_t)v, (uint8_t)(v >> 8), 7u, 200u };

		memcpy(b8 + 12u * v, p, 8);
		memcpy(b8 + 12u * v + 8u, d, 4);
	}
	o->mbf = fer_buf(b8, FER_VTX * 12u);
	glBindBuffer(GL_ARRAY_BUFFER, 0);
}

static void fer_attr(GLuint buf, GLuint loc, GLint n, GLenum type, bool integer, GLsizei stride, size_t off)
{
	glBindBuffer(GL_ARRAY_BUFFER, buf);
	if (integer)
		glVertexAttribIPointer(loc, n, type, stride, (const void *)off);
	else
		glVertexAttribPointer(loc, n, type, GL_FALSE, stride, (const void *)off);
	glEnableVertexAttribArray(loc);
}

/* bind the arm's arrays to the program's inputs a0..a6; returns how many */
static unsigned fer_layout_bind(const struct fer_objs *o, GLuint prog, unsigned layout)
{
	GLint loc[7];
	char name[3] = "a0";
	unsigned n = 0;

	for (unsigned j = 0; j < 7u; j++) {
		name[1] = (char)('0' + j);
		loc[j] = glGetAttribLocation(prog, name);
	}
	for (unsigned j = 0; j < 8u; j++)
		glDisableVertexAttribArray(j);
	switch (layout) {
	case FL_F1: fer_attr(o->f1, (GLuint)loc[0], 2, GL_FLOAT, false, 8, 0); n = 1; break;
	case FL_F1BIG: fer_attr(o->f1big, (GLuint)loc[0], 2, GL_FLOAT, false, 8, 0); n = 1; break;
	case FL_F2SEP:
		fer_attr(o->f7[0], (GLuint)loc[0], 2, GL_FLOAT, false, 8, 0);
		fer_attr(o->f7[1], (GLuint)loc[1], 2, GL_FLOAT, false, 8, 0);
		n = 2;
		break;
	case FL_F2ILV:
		fer_attr(o->f2ilv, (GLuint)loc[0], 2, GL_FLOAT, false, 16, 0);
		fer_attr(o->f2ilv, (GLuint)loc[1], 2, GL_FLOAT, false, 16, 8);
		n = 2;
		break;
	case FL_F7SEP:
		for (unsigned j = 0; j < 7u; j++)
			fer_attr(o->f7[j], (GLuint)loc[j], 2, GL_FLOAT, false, 8, 0);
		n = 7;
		break;
	case FL_F7ILV:
		for (unsigned j = 0; j < 7u; j++)
			fer_attr(o->f7ilv, (GLuint)loc[j], 2, GL_FLOAT, false, 56, 8u * j);
		n = 7;
		break;
	case FL_MBILV:
	case FL_MB7:
		fer_attr(o->mbilv, (GLuint)loc[0], 2, GL_SHORT, true, 8, 0);
		fer_attr(o->mbilv, (GLuint)loc[1], 4, GL_UNSIGNED_BYTE, false, 8, 4);
		n = 2;
		if (layout == FL_MB7) {
			for (unsigned j = 2; j < 7u; j++)
				fer_attr(o->f7[j], (GLuint)loc[j], 2, GL_FLOAT, false, 8, 0);
			n = 7;
		}
		break;
	case FL_MBTIGHT:
		fer_attr(o->mbpos, (GLuint)loc[0], 2, GL_SHORT, true, 4, 0);
		fer_attr(o->mbdata, (GLuint)loc[1], 4, GL_UNSIGNED_BYTE, false, 4, 0);
		n = 2;
		break;
	case FL_MBF:
		fer_attr(o->mbf, (GLuint)loc[0], 2, GL_FLOAT, false, 12, 0);
		fer_attr(o->mbf, (GLuint)loc[1], 4, GL_UNSIGNED_BYTE, false, 12, 8);
		n = 2;
		break;
	default: break;
	}
	glBindBuffer(GL_ARRAY_BUFFER, 0);
	return n;
}

static void fer_draws(const struct fer_objs *o, const struct fer_arm *a)
{
	const uint32_t total = a->per_draw < 1000u ? a->per_draw : FER_N;

	if (a->draw == FD_ARRAYS) {
		for (uint32_t s = 0; s < total; s += a->per_draw)
			glDrawArrays(GL_TRIANGLES, (GLint)s, (GLsizei)a->per_draw);
		return;
	}
	glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, a->draw == FD_SEQ ? o->ib_seq : o->ib_quad);
	for (uint32_t s = 0, k = 0; s < total; s += a->per_draw, k++) {
		uint32_t n = total - s < a->per_draw ? total - s : a->per_draw;
		unsigned p = (a->flags & FF_PROG) && (k & 1u) ? a->prog2 : a->prog;

		if (a->flags & FF_PROG)
			glUseProgram(o->prog[p]);
		if (a->flags & (FF_PROG | FF_RESPEC))
			(void)fer_layout_bind(o, o->prog[p], a->layout);
		if (a->flags & FF_UNI) {
			/* the matrix of another tile: x moved by up to 7 units */
			float m[16] = {
				1.8f / 1024.0f, 0, 0, 0, 0, 1.0f / 1024.0f, 0, 0, 0, 0, 1, 0,
				-0.9f + (float)(k & 7u) / 1024.0f, -0.5f, 0, 1,
			};

			glUniformMatrix4fv(o->loc_m[p], 1, GL_FALSE, m);
		}
		glDrawElements(GL_TRIANGLES, (GLsizei)n, GL_UNSIGNED_SHORT, (const void *)(uintptr_t)(s * 2u));
	}
	if (a->flags & FF_PROG)
		glUseProgram(o->prog[a->prog]);
}

static int case_ferate(void)
{
	static struct fer_objs o;
	/* units -> clip: x 0..1023 over -0.9..0.9, y 512 -> 0 */
	static const float m[16] = {
		1.8f / 1024.0f, 0, 0, 0, 0, 1.0f / 1024.0f, 0, 0, 0, 0, 1, 0, -0.9f, -0.5f, 0, 1,
	};
	bool ok = true;

	free_all_objects();
	memset(&o, 0, sizeof(o));
	fer_make(&o);
	for (int p = 0; p < FP_COUNT; p++) {
		if (!o.prog[p]) {
			pr_err("gl_test: ferate: program %d did not link\n", p);
			return -1;
		}
		glUseProgram(o.prog[p]);
		glUniformMatrix4fv(glGetUniformLocation(o.prog[p], "u_m"), 1, GL_FALSE, m);
		glUniform1f(glGetUniformLocation(o.prog[p], "u_z"), 0.0f);
		glUniform1i(glGetUniformLocation(o.prog[p], "u_t"), 0);
	}
	glActiveTexture(GL_TEXTURE0);
	glBindTexture(GL_TEXTURE_2D, o.tex);
	glViewport(0, 0, TW, TH);
	glDisable(GL_DEPTH_TEST);
	glDisable(GL_STENCIL_TEST);
	glDisable(GL_CULL_FACE);
	glDisable(GL_BLEND);
	glClearColor(0, 0, 0, 1);
	glClearDepthf(1.0f);
	glClearStencil(0);
	glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
	glFinish();
	if (!check_gl_error("ferate setup"))
		return -1;

	for (size_t ai = 0; ai < ARRAY_SIZE(fer_arms); ai++) {
		const struct fer_arm *a = &fer_arms[ai];
		const uint32_t total = a->per_draw < 1000u ? a->per_draw : FER_N;
		const uint32_t draws = (total + a->per_draw - 1u) / a->per_draw;
		uint64_t busy_min = UINT64_MAX;
		uint32_t cyc_min = UINT32_MAX, rd_at_min = 0, kicks = 0, wall_min = UINT32_MAX;
		uint32_t fe[FER_REPS], sh[FER_REPS];
		unsigned streams;

		glUseProgram(o.prog[a->prog]);
		streams = fer_layout_bind(&o, o.prog[a->prog], a->layout);
		if (a->flags & FF_DS) {
			glEnable(GL_DEPTH_TEST);
			glDepthFunc(GL_LEQUAL);
			glEnable(GL_STENCIL_TEST);
			glStencilFunc(GL_EQUAL, 0, 0xff);
			glStencilOp(GL_KEEP, GL_KEEP, GL_KEEP);
		}
		fer_draws(&o, a); /* warm-up */
		glFinish();
		uint64_t st0[OSAL_DRAW_STEPS], st1[OSAL_DRAW_STEPS];
		const bool st_ok = osal_draw_stats(st0, NULL);
		for (unsigned r = 0; r < FER_REPS; r++) {
			struct gc_render_perf p0, p1;
			uint32_t fe0, fe1, t0, wall, cyc;
			uint64_t busy;

			gc_render_perf_select(fer_sig[r].config0, 0);
			gc_render_perf(&p0);
			fe0 = gc_render_perf_fe();
			t0 = now_ms();
			fer_draws(&o, a);
			glFinish();
			wall = now_ms() - t0;
			gc_render_perf(&p1);
			fe1 = gc_render_perf_fe();
			busy = p1.gpu_busy_ns - p0.gpu_busy_ns;
			cyc = (p1.hi_total_cycles - p0.hi_total_cycles) - (p1.hi_idle_cycles - p0.hi_idle_cycles);
			fe[r] = fe1 - fe0;
			sh[r] = p1.mc_sh - p0.mc_sh;
			if (busy < busy_min) {
				busy_min = busy;
				cyc_min = cyc;
				rd_at_min = (p1.hi_read_bytes8 - p0.hi_read_bytes8) * GC_HI_COUNT_BYTES;
				kicks = p1.kicks_done - p0.kicks_done;
			}
			if (wall < wall_min)
				wall_min = wall;
		}
		if (st_ok && osal_draw_stats(st1, NULL)) {
			/* the library's draw steps (src/core/draw_steps.rs Step), CPU
			 * time a draw in tenths of a us, over the FER_REPS timed runs */
			static const char *const step[OSAL_DRAW_STEPS] = {
				"gl_prog", "gl_uni", "gl_attr", "gl_tex", "gl_state", "be_rest",
				"be_ds", "be_tex", "be_frame", "be_uni", "be_vtx", "be_emit", "map", "unmap", "buf_data",
			};
			char line[320];
			int at = 0;
			uint64_t sum = 0;

			for (unsigned k = 0; k < OSAL_DRAW_STEPS; k++) {
				const uint64_t d = (st1[k] - st0[k]) / (FER_REPS * (uint64_t)draws);

				sum += d;
				at += snprintf(line + at, sizeof(line) - (size_t)at, " %s %u.%u", step[k],
					       (uint32_t)(d / 1000u), (uint32_t)(d % 1000u / 100u));
			}
			pr_info("gl_test: ferate %s: cpu us/draw: sum %u.%u |%s\n", a->name, (uint32_t)(sum / 1000u),
				(uint32_t)(sum % 1000u / 100u), line);
		}
		{
			/* hundredths of a ns, of a cycle, of a byte */
			const uint32_t ns_c = (uint32_t)(busy_min * 100u / total);
			const uint32_t cyc_c = (uint32_t)((uint64_t)cyc_min * 100u / total);
			const uint32_t rd_c = (uint32_t)((uint64_t)rd_at_min * 100u / total);

			pr_info("gl_test: ferate %s: %u idx, %u draws, %u arrays, busy %u us min, %u.%02u ns/idx, "
				"%u.%02u cyc/idx, rd %u.%02u B/idx, kicks %u, wall %u ms\n",
				a->name, total, draws, streams, (uint32_t)(busy_min / 1000u), ns_c / 100u, ns_c % 100u,
				cyc_c / 100u, cyc_c % 100u, rd_c / 100u, rd_c % 100u, kicks, wall_min);
			pr_info("gl_test: ferate %s: %s %u %s %u | %s %u %s %u | %s %u %s %u | %s %u | %s %u\n", a->name,
				fer_sig[0].fe, fe[0], fer_sig[0].sh, sh[0], fer_sig[1].fe, fe[1], fer_sig[1].sh, sh[1],
				fer_sig[2].fe, fe[2], fer_sig[2].sh, sh[2], fer_sig[3].fe, fe[3], fer_sig[4].fe, fe[4]);
		}
		if (!check_gl_error(a->name))
			ok = false;
		glDisable(GL_DEPTH_TEST);
		glDisable(GL_STENCIL_TEST);
		if (a->flags & FF_UNI)
			glUniformMatrix4fv(o.loc_m[a->prog], 1, GL_FALSE, m);
	}
	gc_render_perf_select(0, 0);

	for (unsigned j = 0; j < 8u; j++)
		glDisableVertexAttribArray(j);
	glBindBuffer(GL_ARRAY_BUFFER, 0);
	glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
	glUseProgram(0);
	{
		GLuint bufs[] = { o.ib_quad, o.ib_seq, o.f1, o.f1big, o.f2ilv, o.f7[0], o.f7[1], o.f7[2], o.f7[3],
				  o.f7[4], o.f7[5], o.f7[6], o.f7ilv, o.mbilv, o.mbpos, o.mbdata, o.mbf };

		glDeleteBuffers((GLsizei)ARRAY_SIZE(bufs), bufs);
	}
	for (int p = 0; p < FP_COUNT; p++)
		glDeleteProgram(o.prog[p]);
	glBindTexture(GL_TEXTURE_2D, 0);
	glDeleteTextures(1, &o.tex);
	return ok && check_gl_error("ferate teardown") ? 0 : -1;
}
#else
static int case_ferate(void)
{
	return -3; /* skipped by name: the GC7000UL under Zephyr only */
}
#endif
