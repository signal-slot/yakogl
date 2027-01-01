// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
/* ---- case 284: no draw shows a mipmap level above its bound (lodbound) ------
 * Included by gl_test.c (it uses that file's static helpers; no build-file
 * change).
 *
 * src/gl/lod_bound.rs computes the highest mipmap level a draw can read, so
 * that a back end may leave the levels above it unbuilt (issue #1199). The
 * answer assumes two things of the GPU: its rho is at most the larger screen
 * axis' |du| + |dv| (RhoModel::AxisLength), and the error of its LOD is below
 * LOD_MARGIN, 1/16 of a level. This case looks for a draw that breaks them.
 *
 * The texture is 256x256 RGBA8, each level one flat colour: level 0 only red,
 * level 1 only green, level 2 only blue, every higher level only alpha. So a
 * channel of a drawn pixel is the weight its level had, and a channel that is
 * not 0 is a level that was read. No bound below is above 2.
 *
 * Each row of lb_draws is one quad in a 256x256 RGBA8 target, drawn with each
 * filter of lb_filters. The magnification filter is GL_NEAREST: a fetch is
 * then minified as soon as its LOD is above 0.
 *
 *   side      the quad's side in pixels
 *   cos, sin  its rotation about the target's centre
 *   ux uy vy  texels a pixel along the quad's own axes: u grows by ux along
 *             its x and by uy along its y, v by vy along its y
 *   rho       lod_bound.rs's bound on rho for this draw
 *   bound     the level it allows, for each filter
 *   least     the level every conforming GPU shows at least: without it a GPU
 *             that ignored the mipmap filter would pass
 *
 * tests/gl_lod_bound_case.rs compiles this file, takes the uniforms each draw
 * sets, asks lod_bound.rs about them and compares rho and bound with the table.
 * After a change here, run it; it prints the values it wants.
 *
 * A line for each draw and filter:
 *   lodbound: <draw>, <filter>: <verdict>: shows level S, bound B; most of
 *   level 0/1/2/3+ in a pixel: a/b/c/d of 255; N of M pixels above the bound
 * README.md, "Case 284", says what each verdict means. PASS: every line PASS
 * and no GL error. Every GPU. Not in the set; by number.
 * ------------------------------------------------------------------------- */
#define LB_TEX 256
#define LB_DST 256

static const char lb_vs[] =
	"attribute vec2 a_pos;\n"
	"uniform vec2 u_px;\n"
	"uniform vec2 u_py;\n"
	"uniform vec2 u_tx;\n"
	"uniform vec2 u_ty;\n"
	"varying vec2 v_uv;\n"
	"void main() {\n"
	"    v_uv = a_pos.x * u_tx + a_pos.y * u_ty + vec2(0.5);\n"
	"    gl_Position = vec4(a_pos.x * u_px + a_pos.y * u_py, 0.0, 1.0);\n"
	"}\n";

static const char lb_fs[] =
	"precision highp float;\n"
	"uniform sampler2D u_tex;\n"
	"varying vec2 v_uv;\n"
	"void main() {\n"
	"    gl_FragColor = texture2D(u_tex, v_uv);\n"
	"}\n";

static const struct lb_filter {
	GLint min;
	const char *name;
} lb_filters[] = {
	{ GL_LINEAR_MIPMAP_LINEAR, "LINEAR_MIPMAP_LINEAR" },
	{ GL_LINEAR_MIPMAP_NEAREST, "LINEAR_MIPMAP_NEAREST" },
	{ GL_NEAREST_MIPMAP_LINEAR, "NEAREST_MIPMAP_LINEAR" },
};
#define LB_FILTERS (sizeof(lb_filters) / sizeof(lb_filters[0]))

#define LB_C45 0.70710678f
#define LB_C22 0.92387953f
#define LB_S22 0.38268343f

/* The rows named "under" sit less than 0.002 of a level below a border of the
 * bound, the margin included: a rho at the bound needs a LOD error of just
 * over LOD_MARGIN to cross there. */
static const struct lb_draw {
	const char *name;
	float side, cos, sin, ux, uy, vy, rho;
	uint8_t bound[LB_FILTERS];
	uint8_t least;
} lb_draws[] = {
	{ "1:1", 256, 1, 0, 1, 0, 1, 1.0f, { 1, 0, 1 }, 0 },
	/* glmark2 terrain's 1:1 passes (docs/notes/terrain-mip-usage.md): the
	 * blur taps' slope is 8/600 texel a pixel, or 2/256 */
	{ "terrain tilt-shift H", 256, 1, 0, 1, 0.01333333f, 1, 1.01333333f, { 1, 0, 1 }, 0 },
	{ "terrain bloom V", 256, 1, 0, 1, 0, 1.0078125f, 1.0078125f, { 1, 0, 1 }, 0 },
	{ "terrain tilt-shift V", 256, 1, 0, 1, 0, 1.01333333f, 1.01333333f, { 1, 0, 1 }, 0 },
	/* the borders */
	{ "under level 0's", 256, 1, 0, 0.957f, 0, 0.957f, 0.957f, { 0, 0, 0 }, 0 },
	{ "under the nearest 0 to 1", 256, 1, 0, 1.353f, 0, 1.353f, 1.353f, { 1, 0, 1 }, 0 },
	{ "under 2:1", 256, 1, 0, 1.914f, 0, 1.914f, 1.914f, { 1, 1, 1 }, 1 },
	{ "just below 2:1", 256, 1, 0, 1.99f, 0, 1.99f, 1.99f, { 2, 1, 2 }, 1 },
	{ "just above 2:1", 256, 1, 0, 2.01f, 0, 2.01f, 2.01f, { 2, 1, 2 }, 1 },
	{ "under the nearest 1 to 2", 256, 1, 0, 2.708f, 0, 2.708f, 2.708f, { 2, 1, 2 }, 1 },
	/* rotated by 45 degrees: |du| + |dv| is 1.414 times the ideal rho */
	{ "45 deg 1:1", 180, LB_C45, LB_C45, 1, 0, 1, 1.4142136f, { 1, 1, 1 }, 0 },
	{ "45 deg 2:1", 180, LB_C45, LB_C45, 2, 0, 2, 2.8284271f, { 2, 2, 2 }, 0 },
	{ "45 deg under level 0's", 180, LB_C45, LB_C45, 0.6767f, 0, 0.6767f, 0.9569983f, { 0, 0, 0 }, 0 },
	{ "45 deg under the nearest 0 to 1", 180, LB_C45, LB_C45, 0.9567f, 0, 0.9567f, 1.3529781f, { 1, 0, 1 }, 0 },
	{ "45 deg under 2:1", 180, LB_C45, LB_C45, 1.3534f, 0, 1.3534f, 1.9139966f, { 1, 1, 1 }, 0 },
	/* rotated by 22.5 degrees: 1.307 times */
	{ "22.5 deg 1:1", 180, LB_C22, LB_S22, 1, 0, 1, 1.3065630f, { 1, 0, 1 }, 0 },
	{ "22.5 deg under level 0's", 180, LB_C22, LB_S22, 0.7324f, 0, 0.7324f, 0.9569267f, { 0, 0, 0 }, 0 },
	{ "22.5 deg under the nearest 0 to 1", 180, LB_C22, LB_S22, 1.0355f, 0, 1.0355f, 1.3529459f, { 1, 0, 1 }, 0 },
	{ "22.5 deg under 2:1", 180, LB_C22, LB_S22, 1.4649f, 0, 1.4649f, 1.9139841f, { 1, 1, 1 }, 0 },
};
#define LB_DRAWS (sizeof(lb_draws) / sizeof(lb_draws[0]))

static uint32_t lb_px[LB_DST * LB_DST];

/* The bound texture's nine levels, one glTexImage2D each. */
static void lb_upload(void)
{
	static const uint8_t colour[4][4] = { { 255, 0, 0, 0 }, { 0, 255, 0, 0 }, { 0, 0, 255, 0 }, { 0, 0, 0, 255 } };
	GLint level = 0;

	for (GLsizei n = LB_TEX; n; n /= 2, level++) {
		for (GLsizei i = 0; i < n * n; i++)
			memcpy(&lb_px[i], colour[level < 3 ? level : 3], 4);
		glTexImage2D(GL_TEXTURE_2D, level, GL_RGBA, n, n, 0, GL_RGBA, GL_UNSIGNED_BYTE, lb_px);
	}
}

static void lb_draw(const GLint at[4], const struct lb_draw *d)
{
	const float p = d->side / (float)LB_DST, t = 0.5f * d->side / (float)LB_TEX;

	glUniform2f(at[0], p * d->cos, p * d->sin);
	glUniform2f(at[1], -p * d->sin, p * d->cos);
	glUniform2f(at[2], t * d->ux, 0.0f);
	glUniform2f(at[3], t * d->uy, t * d->vy);
	memset(lb_px, 0, sizeof(lb_px)); /* a read the library withholds is no picture */
	glClear(GL_COLOR_BUFFER_BIT);
	glDrawArrays(GL_TRIANGLES, 0, 6);
	glReadPixels(0, 0, LB_DST, LB_DST, GL_RGBA, GL_UNSIGNED_BYTE, lb_px);
}

/* Judge the picture in lb_px. */
static bool lb_judge(const struct lb_draw *d, uint32_t f)
{
	const int area = (int)(d->side * d->side), slack = d->sin != 0.0f ? 4 * (int)d->side : 0;
	const uint32_t bound = d->bound[f];
	uint32_t most[4] = { 0, 0, 0, 0 }, shown = 0, above = 0;
	int drawn = 0, mixed = 0;
	const char *verdict;

	for (uint32_t i = 0; i < LB_DST * LB_DST; i++) {
		uint8_t c[4];
		int sum = 0;
		bool over = false;

		if (!lb_px[i])
			continue;
		memcpy(c, &lb_px[i], 4);
		for (uint32_t k = 0; k < 4; k++) {
			sum += c[k];
			if (c[k] > most[k])
				most[k] = c[k];
			if (c[k] && k > shown)
				shown = k;
			over |= c[k] && k > bound;
		}
		drawn++;
		above += over;
		mixed += sum < 252 || sum > 258; /* the weights of a pixel add up to 1 */
	}
	if (drawn < area - slack || drawn > area + slack || mixed)
		verdict = "BAD PICTURE";
	else if (shown > bound)
		verdict = "FAIL above the bound";
	else if (shown < d->least)
		verdict = "FAIL no minification";
	else
		verdict = "PASS";
	pr_info("gl_test: lodbound: %s, %s: %s: shows level %u%s, bound %u; most of level 0/1/2/3+ in a pixel: "
		"%u/%u/%u/%u of 255; %u of %d pixels above the bound\n", d->name, lb_filters[f].name, verdict,
		(unsigned)shown, shown == 3 ? "+" : "", (unsigned)bound, (unsigned)most[0], (unsigned)most[1],
		(unsigned)most[2], (unsigned)most[3], (unsigned)above, drawn);
	return gl_test_check(!strcmp(verdict, "PASS"), shown, bound);
}

static int case_lodbound(void)
{
	static const float quad[12] = { -1, -1, 1, -1, 1, 1, -1, -1, 1, 1, -1, 1 };
	static const char *const names[4] = { "u_px", "u_py", "u_tx", "u_ty" };
	GLuint prog, tex[2] = { 0, 0 }, fbo = 0;
	uint32_t passed = 0;
	GLint at[4], a_pos;
	bool ok = true;

	free_all_objects();
	prog = link_program(lb_vs, lb_fs);
	if (!gl_test_check(prog != 0, prog, 1)) {
		pr_info("gl_test: lodbound: FAIL program\n");
		return -1;
	}
	glDisable(GL_DITHER);
	glClearColor(0.0f, 0.0f, 0.0f, 0.0f);

	glGenTextures(2, tex);
	glBindTexture(GL_TEXTURE_2D, tex[1]);
	glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, LB_DST, LB_DST, 0, GL_RGBA, GL_UNSIGNED_BYTE, NULL);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
	glGenFramebuffers(1, &fbo);
	glBindFramebuffer(GL_FRAMEBUFFER, fbo);
	glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex[1], 0);
	ok &= glCheckFramebufferStatus(GL_FRAMEBUFFER) == GL_FRAMEBUFFER_COMPLETE;
	glViewport(0, 0, LB_DST, LB_DST);

	glBindTexture(GL_TEXTURE_2D, tex[0]);
	lb_upload();
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);

	glUseProgram(prog);
	glUniform1i(glGetUniformLocation(prog, "u_tex"), 0);
	for (int i = 0; i < 4; i++)
		at[i] = glGetUniformLocation(prog, names[i]);
	a_pos = glGetAttribLocation(prog, "a_pos");
	glBindBuffer(GL_ARRAY_BUFFER, 0);
	glVertexAttribPointer((GLuint)a_pos, 2, GL_FLOAT, GL_FALSE, 0, quad);
	glEnableVertexAttribArray((GLuint)a_pos);
	ok &= check_gl_error("lodbound setup");

	for (uint32_t i = 0; ok && i < LB_DRAWS; i++)
		for (uint32_t f = 0; f < LB_FILTERS; f++) {
			glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, lb_filters[f].min);
			lb_draw(at, &lb_draws[i]);
			passed += lb_judge(&lb_draws[i], f);
		}
	ok &= check_gl_error("lodbound");
	pr_info("gl_test: lodbound: %u of %u draws passed\n", (unsigned)passed, (unsigned)(LB_DRAWS * LB_FILTERS));
	ok &= passed == LB_DRAWS * LB_FILTERS;

	glDisableVertexAttribArray((GLuint)a_pos);
	glBindFramebuffer(GL_FRAMEBUFFER, 0);
	glDeleteFramebuffers(1, &fbo);
	glDeleteTextures(2, tex);
	glUseProgram(0);
	glDeleteProgram(prog);
	return ok ? 0 : -1;
}
