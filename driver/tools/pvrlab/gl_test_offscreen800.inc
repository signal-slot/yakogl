// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
/* ---- case 266: an 800x800 offscreen picture read back against a reference
 * (offscreen800) ---------------------------------------------------------
 * Included by gl_test.c after the other .inc cases (it uses that file's static
 * helpers and is built wherever gl_test.c is, with no build-file change).
 *
 * Stage 5 of the roadmap (issue #7), the NXP i.MX 8M Nano EVK: the product
 * draws an 800x800 picture (Waveshare's 3.4-inch round HDMI panel). Until the
 * panel and a camera are there, that picture is checked here: the case draws
 * a fixed scene into an 800x800 RGBA8 framebuffer object, reads the whole
 * target back with glReadPixels and compares every pixel with a reference
 * made from the same scene on the CPU (o8_ref, a few lines of edge functions
 * below, no GL). GL window coordinates, y up, one unit a pixel; the centre is
 * (400, 400).
 *
 *   clear    (32, 64, 128, 255)
 *   texture  the triangle (110,250) (390,250) (250,560), uv (0,0) (1,0)
 *            (0.5,1), a 4x4 RGBA8 texture, GL_NEAREST, four texel colours
 *   colour   the triangle (420,240) (690,300) (540,590), vertex colours red,
 *            green and blue, interpolated
 *   mask     the shape of the round panel: black everywhere outside a regular
 *            128-gon of radius 392 about the centre, drawn as a strip of
 *            triangles from the polygon to a square beyond the target
 *
 * The compare is per channel with a tolerance of 3 (the picture cases' 0 to
 * 3; interpolation and the 8-bit store differ by that between back ends). A
 * pixel the reference cannot call is not compared: within about 2 px of a
 * triangle edge or of the polygon's edge (coverage rules differ by a pixel
 * between GPUs), and within the same reach of a texel boundary. So the
 * picture is checked everywhere a GPU has no choice, and the case also
 * refuses a reference that leaves most of the picture unchecked (not more
 * than 3 percent of the pixels).
 *
 * PASS: both programs link, the target is complete, no GL error, no compared
 * pixel off by more than the tolerance, and the not-compared pixels are at
 * most 3 percent. Every GPU. Not in the set; by number (a board run takes
 * well under a second).
 * ------------------------------------------------------------------------- */
#define O8_W      800u
#define O8_H      800u
#define O8_N      128u            /* the mask polygon's sides */
#define O8_CX     400.0f
#define O8_CY     400.0f
#define O8_R      392.0f          /* its circumradius */
#define O8_BAND   50u             /* rows read back and compared at a time */
#define O8_TOL    3
#define O8_EDGE   1.5f            /* px of edge a pixel must be clear of to be compared */
#define O8_DC_MAX 3u              /* percent of the picture that may go uncompared */

enum { O8_CLEAR = 1, O8_TEX, O8_COL, O8_BLACK, O8_REGIONS };

struct o8_tri {
	float v[3][2];  /* counter-clockwise */
	float col[3][3];
	float uv[3][2];
	float area2;
	float len[3];   /* never less than the edge's length: max(|dx|, |dy|) * 1.42 */
	float dudx, dudy, dvdx, dvdy; /* texels per px, uv gradient of the triangle */
};

struct o8_scene {
	struct o8_tri tex, col;
	float ring[O8_N][2];
};

static const uint8_t o8_texel[4][3] = {
	{ 0xff, 0x40, 0x40 }, { 0x40, 0xff, 0x40 }, { 0x40, 0x40, 0xff }, { 0xff, 0xff, 0x40 },
};
#define O8_TEXEL(i, j) (o8_texel[((i) + (j)) & 3])

static float o8_abs(float x) { return x < 0.0f ? -x : x; }

static void o8_tri_init(struct o8_tri *t, const float v[3][2], const float col[3][3], const float uv[3][2])
{
	float ux = 0.0f, uy = 0.0f, vx = 0.0f, vy = 0.0f;

	memcpy(t->v, v, sizeof(t->v));
	memcpy(t->col, col, sizeof(t->col));
	memcpy(t->uv, uv, sizeof(t->uv));
	t->area2 = (v[1][0] - v[0][0]) * (v[2][1] - v[0][1]) - (v[1][1] - v[0][1]) * (v[2][0] - v[0][0]);
	for (int i = 0; i < 3; i++) {
		const float dx = v[(i + 1) % 3][0] - v[i][0], dy = v[(i + 1) % 3][1] - v[i][1];
		const float m = o8_abs(dx) > o8_abs(dy) ? o8_abs(dx) : o8_abs(dy);

		t->len[i] = m * 1.42f;
		/* e_i = dx * (py - vy) - dy * (px - vx) is the weight of vertex i + 2 (times area2) */
		ux += uv[(i + 2) % 3][0] * -dy / t->area2;
		uy += uv[(i + 2) % 3][0] * dx / t->area2;
		vx += uv[(i + 2) % 3][1] * -dy / t->area2;
		vy += uv[(i + 2) % 3][1] * dx / t->area2;
	}
	t->dudx = ux * 4.0f; t->dudy = uy * 4.0f; t->dvdx = vx * 4.0f; t->dvdy = vy * 4.0f;
}

/* The mask polygon's vertices, counter-clockwise from 45 degrees. The
 * rotation by 2 pi / 128 is repeated from two constants, so the case needs no
 * libm; the scene and the draw use these same points. */
static void o8_ring_init(float p[O8_N][2])
{
	const float c = 0.9987954562f, s = 0.0490676743f;
	float x = 0.70710678f, y = 0.70710678f;

	for (uint32_t k = 0; k < O8_N; k++) {
		const float nx = x * c - y * s, ny = x * s + y * c;

		p[k][0] = O8_CX + O8_R * x;
		p[k][1] = O8_CY + O8_R * y;
		x = nx;
		y = ny;
	}
}

static void o8_scene_init(struct o8_scene *s)
{
	static const float tv[3][2] = { { 110, 250 }, { 390, 250 }, { 250, 560 } };
	static const float tc[3][3] = { { 1, 1, 1 }, { 1, 1, 1 }, { 1, 1, 1 } };
	static const float tu[3][2] = { { 0, 0 }, { 1, 0 }, { 0.5f, 1 } };
	static const float cv[3][2] = { { 420, 240 }, { 690, 300 }, { 540, 590 } };
	static const float cc[3][3] = { { 1, 0, 0 }, { 0, 1, 0 }, { 0, 0, 1 } };
	static const float cu[3][2] = { { 0, 0 }, { 0, 0 }, { 0, 0 } };

	o8_tri_init(&s->tex, tv, tc, tu);
	o8_tri_init(&s->col, cv, cc, cu);
	o8_ring_init(s->ring);
}

/* 0: the pixel is outside the triangle by at least O8_EDGE; 1: inside by at
 * least that; 2: too near an edge to say. lam gets the weights when inside. */
static int o8_cover(const struct o8_tri *t, float px, float py, float lam[3])
{
	bool near = false;

	for (int i = 0; i < 3; i++) {
		const int j = (i + 1) % 3;
		const float e = (t->v[j][0] - t->v[i][0]) * (py - t->v[i][1]) -
				(t->v[j][1] - t->v[i][1]) * (px - t->v[i][0]);
		const float d = e / t->len[i];

		if (d <= -O8_EDGE)
			return 0;
		if (d < O8_EDGE)
			near = true;
		lam[(i + 2) % 3] = e / t->area2;
	}
	return near ? 2 : 1;
}

/* The reference: 0 if the pixel (x, y) is not to be compared, else the region
 * it is in (O8_CLEAR ... O8_BLACK), with the picture's word (R in the low
 * byte, as glReadPixels into a uint32_t array gives it) in *want. */
static int o8_ref(const struct o8_scene *s, uint32_t x, uint32_t y, uint32_t *want)
{
	const float px = (float)x + 0.5f, py = (float)y + 0.5f;
	const float dx = px - O8_CX, dy = py - O8_CY, r2 = dx * dx + dy * dy;
	const float apo = O8_R * 0.9996988f; /* the polygon's inscribed radius */
	float lam[3];
	int ct, cc;
	uint32_t r, g, b;

	/* the mask: only a pixel near the polygon's edge needs the 128 edges */
	if (r2 > (O8_R + 2.0f) * (O8_R + 2.0f)) {
		*want = 0xff000000u;
		return O8_BLACK;
	}
	if (r2 >= (apo - 2.0f) * (apo - 2.0f)) {
		const float chord = O8_R * 0.0490825f;
		float d = 1e30f;

		for (uint32_t k = 0; k < O8_N; k++) {
			const float *a = s->ring[k], *c = s->ring[(k + 1) % O8_N];
			const float e = ((c[0] - a[0]) * (py - a[1]) - (c[1] - a[1]) * (px - a[0])) / chord;

			if (e < d)
				d = e;
		}
		if (d > -O8_EDGE && d < O8_EDGE)
			return 0;
		if (d <= -O8_EDGE) {
			*want = 0xff000000u;
			return O8_BLACK;
		}
	}
	ct = o8_cover(&s->tex, px, py, lam);
	if (ct == 1) {
		const struct o8_tri *t = &s->tex;
		const float u = (lam[0] * t->uv[0][0] + lam[1] * t->uv[1][0] + lam[2] * t->uv[2][0]) * 4.0f;
		const float v = (lam[0] * t->uv[0][1] + lam[1] * t->uv[1][1] + lam[2] * t->uv[2][1]) * 4.0f;
		const float mu = O8_EDGE * (o8_abs(t->dudx) + o8_abs(t->dudy));
		const float mv = O8_EDGE * (o8_abs(t->dvdx) + o8_abs(t->dvdy));
		int i = (int)u, j = (int)v;
		const float fu = u - (float)i, fv = v - (float)j;

		if (fu < mu || fu > 1.0f - mu || fv < mv || fv > 1.0f - mv)
			return 0;
		if (i > 3) i = 3;
		if (j > 3) j = 3;
		*want = (uint32_t)O8_TEXEL(i, j)[0] | (uint32_t)O8_TEXEL(i, j)[1] << 8 |
			(uint32_t)O8_TEXEL(i, j)[2] << 16 | 0xff000000u;
		return O8_TEX;
	}
	cc = o8_cover(&s->col, px, py, lam);
	if (ct == 2 || cc == 2)
		return 0;
	if (cc == 1) {
		const struct o8_tri *t = &s->col;

		r = (uint32_t)((lam[0] * t->col[0][0] + lam[1] * t->col[1][0] + lam[2] * t->col[2][0]) * 255.0f + 0.5f);
		g = (uint32_t)((lam[0] * t->col[0][1] + lam[1] * t->col[1][1] + lam[2] * t->col[2][1]) * 255.0f + 0.5f);
		b = (uint32_t)((lam[0] * t->col[0][2] + lam[1] * t->col[1][2] + lam[2] * t->col[2][2]) * 255.0f + 0.5f);
		*want = (r > 255u ? 255u : r) | (g > 255u ? 255u : g) << 8 | (b > 255u ? 255u : b) << 16 | 0xff000000u;
		return O8_COL;
	}
	*want = 32u | 64u << 8 | 128u << 16 | 0xff000000u;
	return O8_CLEAR;
}

struct o8_stat {
	uint32_t region[O8_REGIONS]; /* compared pixels by region; [0] the not compared */
	uint32_t bad, maxdiff, shown;
};

/* Compare rows y0 .. y0 + n - 1 (GL order, row 0 the bottom) of `got`. */
static void o8_compare(const struct o8_scene *s, uint32_t y0, uint32_t n, const uint32_t *got, struct o8_stat *st)
{
	for (uint32_t y = 0; y < n; y++) {
		for (uint32_t x = 0; x < O8_W; x++) {
			uint32_t want = 0;
			const int reg = o8_ref(s, x, y0 + y, &want);
			int d;

			st->region[reg]++;
			if (!reg)
				continue;
			d = chan_diff(got[y * O8_W + x], want);
			if ((uint32_t)d > st->maxdiff)
				st->maxdiff = (uint32_t)d;
			if (d > O8_TOL) {
				st->bad++;
				if (st->shown < 8u) {
					st->shown++;
					pr_info("gl_test: offscreen800: (%u,%u) = 0x%08x want 0x%08x (region %d)\n",
						x, y0 + y, (unsigned)got[y * O8_W + x], (unsigned)want, reg);
				}
			}
		}
	}
}

static const char o8_vs[] =
	"attribute vec2 a_pos;\n"
	"attribute vec4 a_col;\n"
	"attribute vec2 a_uv;\n"
	"uniform vec2 u_scale;\n"
	"varying vec4 v_col;\n"
	"varying vec2 v_uv;\n"
	"void main() {\n"
	"    gl_Position = vec4(a_pos * u_scale - 1.0, 0.0, 1.0);\n"
	"    v_col = a_col;\n"
	"    v_uv = a_uv;\n"
	"}\n";

static const char o8_fs[] =
	"precision mediump float;\n"
	"uniform sampler2D u_tex;\n"
	"uniform float u_tex_on;\n"
	"varying vec4 v_col;\n"
	"varying vec2 v_uv;\n"
	"void main() {\n"
	"    gl_FragColor = v_col * mix(vec4(1.0), texture2D(u_tex, v_uv), u_tex_on);\n"
	"}\n";

/* 32 bytes: position in px, colour, uv */
struct o8_vertex { float pos[2]; float col[4]; float uv[2]; };
#define O8_NV (3u + 3u + 2u * (O8_N + 1u))

static struct o8_scene o8_sc;
static struct o8_vertex o8_vtx[O8_NV];
static uint32_t o8_band[O8_W * O8_BAND];

static void o8_vertices(void)
{
	uint32_t n = 0;

	for (int t = 0; t < 2; t++) {
		const struct o8_tri *tr = t ? &o8_sc.col : &o8_sc.tex;

		for (int i = 0; i < 3; i++, n++) {
			o8_vtx[n].pos[0] = tr->v[i][0];
			o8_vtx[n].pos[1] = tr->v[i][1];
			o8_vtx[n].col[0] = tr->col[i][0];
			o8_vtx[n].col[1] = tr->col[i][1];
			o8_vtx[n].col[2] = tr->col[i][2];
			o8_vtx[n].col[3] = 1.0f;
			o8_vtx[n].uv[0] = tr->uv[i][0];
			o8_vtx[n].uv[1] = tr->uv[i][1];
		}
	}
	/* the mask: polygon point, then the point of the square (reach 440 px) on its ray */
	for (uint32_t k = 0; k <= O8_N; k++) {
		const float *p = o8_sc.ring[k % O8_N];
		const float rx = p[0] - O8_CX, ry = p[1] - O8_CY;
		const float m = o8_abs(rx) > o8_abs(ry) ? o8_abs(rx) : o8_abs(ry);

		for (int o = 0; o < 2; o++, n++) {
			o8_vtx[n].pos[0] = o ? O8_CX + rx * 440.0f / m : p[0];
			o8_vtx[n].pos[1] = o ? O8_CY + ry * 440.0f / m : p[1];
			o8_vtx[n].col[0] = o8_vtx[n].col[1] = o8_vtx[n].col[2] = 0.0f;
			o8_vtx[n].col[3] = 1.0f;
			o8_vtx[n].uv[0] = o8_vtx[n].uv[1] = 0.0f;
		}
	}
}

static int case_offscreen800(void)
{
	GLuint a_pos = 0, a_col = 1, a_uv = 2;
	GLuint prog, tex = 0, ftex = 0, fbo = 0, vbo = 0;
	struct o8_stat st;
	uint8_t texels[4][4][4];
	bool ok = true;

	free_all_objects();
	while (glGetError() != GL_NO_ERROR)
		;
	memset(&st, 0, sizeof(st));
	o8_scene_init(&o8_sc);
	o8_vertices();
	prog = link_program(o8_vs, o8_fs);
	/* check 1 */
	if (!expect_u32("offscreen800: program linked", prog ? 1u : 0u, 1u))
		return -1;
	glUseProgram(prog);
	glUniform2f(glGetUniformLocation(prog, "u_scale"), 2.0f / (float)O8_W, 2.0f / (float)O8_H);
	glUniform1i(glGetUniformLocation(prog, "u_tex"), 0);

	for (int j = 0; j < 4; j++)
		for (int i = 0; i < 4; i++) {
			texels[j][i][0] = O8_TEXEL(i, j)[0];
			texels[j][i][1] = O8_TEXEL(i, j)[1];
			texels[j][i][2] = O8_TEXEL(i, j)[2];
			texels[j][i][3] = 0xff;
		}
	glActiveTexture(GL_TEXTURE0);
	glGenTextures(1, &tex);
	glBindTexture(GL_TEXTURE_2D, tex);
	glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
	glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, 4, 4, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);

	glGenTextures(1, &ftex);
	glBindTexture(GL_TEXTURE_2D, ftex);
	glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, O8_W, O8_H, 0, GL_RGBA, GL_UNSIGNED_BYTE, NULL);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
	glGenFramebuffers(1, &fbo);
	glBindFramebuffer(GL_FRAMEBUFFER, fbo);
	glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, ftex, 0);
	/* check 2 */
	if (!expect_u32("offscreen800: framebuffer complete", glCheckFramebufferStatus(GL_FRAMEBUFFER),
			GL_FRAMEBUFFER_COMPLETE)) {
		ok = false;
		goto out;
	}
	glBindTexture(GL_TEXTURE_2D, tex);
	glGenBuffers(1, &vbo);
	glBindBuffer(GL_ARRAY_BUFFER, vbo);
	glBufferData(GL_ARRAY_BUFFER, (GLsizeiptr)sizeof(o8_vtx), o8_vtx, GL_STATIC_DRAW);
	a_pos = (GLuint)glGetAttribLocation(prog, "a_pos");
	a_col = (GLuint)glGetAttribLocation(prog, "a_col");
	a_uv = (GLuint)glGetAttribLocation(prog, "a_uv");
	glVertexAttribPointer(a_pos, 2, GL_FLOAT, GL_FALSE, sizeof(struct o8_vertex), (const void *)offsetof(struct o8_vertex, pos));
	glVertexAttribPointer(a_col, 4, GL_FLOAT, GL_FALSE, sizeof(struct o8_vertex), (const void *)offsetof(struct o8_vertex, col));
	glVertexAttribPointer(a_uv, 2, GL_FLOAT, GL_FALSE, sizeof(struct o8_vertex), (const void *)offsetof(struct o8_vertex, uv));
	glEnableVertexAttribArray(a_pos);
	glEnableVertexAttribArray(a_col);
	glEnableVertexAttribArray(a_uv);

	glViewport(0, 0, O8_W, O8_H);
	glDisable(GL_SCISSOR_TEST);
	glDisable(GL_CULL_FACE);
	glDisable(GL_BLEND);
	glDisable(GL_DEPTH_TEST);
	glDisable(GL_STENCIL_TEST);
	glColorMask(GL_TRUE, GL_TRUE, GL_TRUE, GL_TRUE);
	glClearColor(32.0f / 255.0f, 64.0f / 255.0f, 128.0f / 255.0f, 1.0f);
	glClear(GL_COLOR_BUFFER_BIT);
	glUniform1f(glGetUniformLocation(prog, "u_tex_on"), 1.0f);
	glDrawArrays(GL_TRIANGLES, 0, 3);
	glUniform1f(glGetUniformLocation(prog, "u_tex_on"), 0.0f);
	glDrawArrays(GL_TRIANGLES, 3, 3);
	glDrawArrays(GL_TRIANGLE_STRIP, 6, 2 * (O8_N + 1u));
	glFinish();
	/* check 3 */
	ok &= expect_u32("offscreen800: error after the draws", glGetError(), GL_NO_ERROR);

	glPixelStorei(GL_PACK_ALIGNMENT, 4);
	for (uint32_t y0 = 0; y0 < O8_H; y0 += O8_BAND) {
		glReadPixels(0, (GLint)y0, O8_W, O8_BAND, GL_RGBA, GL_UNSIGNED_BYTE, o8_band);
		o8_compare(&o8_sc, y0, O8_BAND, o8_band, &st);
	}
	pr_info("gl_test: offscreen800: compared clear %u, texture %u, colour %u, mask %u px, not compared %u px, "
		"worst channel difference %u\n", st.region[O8_CLEAR], st.region[O8_TEX], st.region[O8_COL],
		st.region[O8_BLACK], st.region[0], st.maxdiff);
	/* check 4: no compared pixel off by more than the tolerance */
	ok &= expect_u32("offscreen800: pixels off", st.bad, 0);
	/* check 5: the reference leaves most of the picture to compare */
	ok &= expect_u32("offscreen800: reference compares nearly all",
			 st.region[0] * 100u <= O8_W * O8_H * O8_DC_MAX ? 1u : 0u, 1u);
	/* check 6: every region of the scene is among the compared pixels */
	ok &= expect_u32("offscreen800: all four regions compared",
			 (st.region[O8_CLEAR] && st.region[O8_TEX] && st.region[O8_COL] && st.region[O8_BLACK]) ? 1u : 0u, 1u);

out:
	glDisableVertexAttribArray(a_pos);
	glDisableVertexAttribArray(a_col);
	glDisableVertexAttribArray(a_uv);
	glBindBuffer(GL_ARRAY_BUFFER, 0);
	glBindFramebuffer(GL_FRAMEBUFFER, 0);
	glDeleteFramebuffers(1, &fbo);
	glDeleteBuffers(1, &vbo);
	glDeleteTextures(1, &ftex);
	glDeleteTextures(1, &tex);
	glViewport(0, 0, TW, TH);
	glUseProgram(0);
	glDeleteProgram(prog);
	return ok ? 0 : -1;
}
