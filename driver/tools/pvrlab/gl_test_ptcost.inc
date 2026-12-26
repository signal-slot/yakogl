// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
/* ---- case 265: what punch-through costs a map page's line draws (ptcost) ---
 * Included by gl_test.c after the other .inc cases (it uses that file's static
 * helpers and is built wherever gl_test.c is, with no build-file change).
 *
 * Issue #31633. On the Verdin AM62P a map page's line draws cost about 12 ms
 * of 3D time a frame: about 119,000 tiny triangles (about 3 fragments each)
 * into a 704x504 target, blended (ONE, ONE_MINUS_SRC_ALPHA), depth LEQUAL
 * with no depth write, stencil EQUAL (KEEP, KEEP, REPLACE, write mask 0). The
 * one line program's fragment shader has 13 varyings (26 components), 8
 * uniforms (one sampler, no texture read in these draws), a dozen `if`, six
 * `?:` and one discard behind a uniform test the draws never reach. The
 * PowerVR back end runs every object of a fragment shader that can discard
 * as PUNCH_THROUGH (src/pvr/backend.rs, the pass type choice); without the
 * discard the same draws are TRANSLUCENT. This case told whether
 * punch-through is what makes those fragments expensive (it is: arm A
 * against arm B before the fix), and now tells whether the fix holds: a draw
 * whose uniform values leave no discard reachable takes the shader compiled
 * without its discards (src/gl/draw_kill.rs,
 * src/shaderc/online/kill_guard.rs), so arm A is TRANSLUCENT as arm B and
 * should cost what B costs. A run of the commit before the fix is the
 * PUNCH_THROUGH figure to compare with.
 *
 * It draws a stand-in of that frame (its own shader text, not the map's)
 * into a 704x504 RGBA8 texture with a DEPTH24_STENCIL8 renderbuffer, in the
 * state above, as 4 glDrawElements (u16) of quads tiling the whole target:
 *
 *   small  2x3 px quads, 352 x 168 of them: 118,272 triangles a frame,
 *          354,816 fragments (3 a triangle), each pixel once;
 *   big    4x6 px quads, 176 x 84: a quarter of the triangles (29,568),
 *          the same 354,816 fragments (12 a triangle).
 *
 * Arms, each differing from another in one thing:
 *
 *   A  rich shader, discard behind u_kill (0: not reachable), small quads.
 *      Pass TRANSLUCENT since the fix (PUNCH_THROUGH before it).
 *   B  A's shader text without the discard statement. Pass TRANSLUCENT.
 *      A against B: nothing since the fix; before it, the cost of
 *      punch-through with a heavy shader.
 *   C  trivial shader (one varying, no branch) with the same unreachable
 *      discard. Pass TRANSLUCENT since the fix (PUNCH_THROUGH before it).
 *   D  C without the discard. Pass TRANSLUCENT.
 *      C against D: as A against B, with almost no shader work; A against C
 *      and B against D: the shader body and its varyings.
 *   E  B with big quads. Pass TRANSLUCENT.
 *      B against E: per-triangle against per-fragment cost.
 *
 * The pass printed is the one the arm's draws get today (u_kill 0);
 * tests/pvr_passtype_discard.rs pins it on the host with these sources, so
 * a change of the rule shows there.
 *
 * Each arm draws one warm-up frame, then PTC_FRAMES frames of clear (colour,
 * depth 1.0, stencil to the reference), the 4 draws and glFinish. Lines:
 *   gl_test: ptcost arm <a> frame <f>: TA busy <us> us, 3D busy <us> us, <k> kicks, wall <ms> ms
 *   gl_test: ptcost arm <a> (<what>, pass <PASS>): <tris> tris, <px> px, <n> draws, <f> frames, <k> kicks:
 *            TA busy median <us> us, 3D busy median <us> us, TA a kick <us> us, 3D a kick <us> us,
 *            <ns> ns 3D a fragment, wall median <ms> ms
 * and with CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF the drain's per-kick lines
 * (pvr-hwperf kick ... lane=ta / lane=3d ... gpu_ns=..,
 * docs/notes/pvr-hwperf.md) between "pvr-hwperf-case265: arm <a> begin" and
 * "... end", one drain a frame joined to its kicks. The whole case is about
 * a second on the board; keep it short (a HWPerf run past about 15 s can meet
 * the freelist recovery defect of issue #29907).
 *
 * PASS: both programs of each kind link, the target is complete, no GL error,
 * and A's picture equals B's and C's equals D's at three pixels (within 1 a
 * channel): the discard is never taken, so it must not change a pixel. The
 * times are a log only. Every GPU in effect; the pass names are the
 * PowerVR's. Not in the set; by number.
 * ------------------------------------------------------------------------- */
#define PTC_W      704u
#define PTC_H      504u
#define PTC_DRAWS  4u
#define PTC_FRAMES 6u
#define PTC_REF    0x5au /* the stencil reference, and the cleared value */

/* quad kinds: small (2x3 px) and big (4x6 px), both tiling the target */
static const struct {
	uint32_t qw, qh;
} ptc_kind[2] = { { 2u, 3u }, { 4u, 6u } };
#define PTC_COLS(k) (PTC_W / ptc_kind[k].qw)
#define PTC_ROWS(k) (PTC_H / ptc_kind[k].qh)
#define PTC_QUADS(k) (PTC_COLS(k) * PTC_ROWS(k))
#define PTC_QPD_MAX (PTC_W / 2u * (PTC_H / 3u) / PTC_DRAWS) /* 14,784 quads a draw */

/* 12 bytes: a position in pixels and four bytes the varyings are made of */
struct ptc_vertex {
	float pos[2];
	uint8_t data[4];
};

/* one row of quads at a time */
static struct ptc_vertex ptc_row_v[PTC_W / 2u * 4u];
static uint16_t ptc_row_i[PTC_W / 2u * 6u];

/* 13 varyings, 26 components: 7 vec2, 4 float, 2 vec4, each made from the
 * attributes (none a constant, so the link keeps every one the fragment
 * shader reads). */
static const char ptc_vs[] =
	"attribute vec2 a_pos;\n"
	"attribute vec4 a_data;\n"
	"uniform vec2 u_scale;\n"
	"uniform vec4 u_k;\n"
	"varying vec2 v_n;\nvarying vec2 v_w;\nvarying vec2 v_uv;\nvarying vec2 v_t0;\n"
	"varying vec2 v_t1;\nvarying vec2 v_pat;\nvarying vec2 v_mix;\n"
	"varying float v_len;\nvarying float v_side;\nvarying float v_fade;\nvarying float v_dash;\n"
	"varying vec4 v_col;\nvarying vec4 v_edge;\n"
	"void main() {\n"
	"    vec2 q = a_pos * u_scale;\n"
	"    vec4 d = a_data;\n"
	"    gl_Position = vec4(q - 1.0, 0.0, 1.0);\n"
	"    v_n = d.xy * 2.0 - 1.0;\n"
	"    v_w = vec2(0.8 + 0.2 * d.z, 1.0 + d.w * u_k.w);\n"
	"    v_uv = q * 0.5;\n"
	"    v_t0 = d.zw;\n"
	"    v_t1 = d.yx * u_k.x;\n"
	"    v_pat = d.xz;\n"
	"    v_mix = vec2(d.w * 0.5, 0.5 + 0.5 * d.y);\n"
	"    v_len = d.x + d.y * u_k.y;\n"
	"    v_side = d.z - 0.5;\n"
	"    v_fade = d.w * u_k.z;\n"
	"    v_dash = q.x * 64.0;\n"
	"    v_col = vec4(d.x, d.y, 1.0 - d.z, 0.6 + 0.4 * d.w);\n"
	"    v_edge = d.wzyx;\n"
	"}\n";

/* The rich fragment shader: ptc_fs_head, then ptc_fs_kill or nothing, then
 * ptc_fs_tail. 8 uniforms (one sampler, read only when u_mode > 2.5, never
 * here), 12 `if` and 6 `?:`, premultiplied-alpha output. */
static const char ptc_fs_head[] =
	"precision mediump float;\n"
	"uniform sampler2D u_tex;\n"
	"uniform float u_kill;\n"
	"uniform float u_mode;\n"
	"uniform float u_opacity;\n"
	"uniform float u_blur;\n"
	"uniform vec4 u_tint;\n"
	"uniform vec2 u_dash;\n"
	"uniform float u_fade;\n"
	"varying vec2 v_n;\nvarying vec2 v_w;\nvarying vec2 v_uv;\nvarying vec2 v_t0;\n"
	"varying vec2 v_t1;\nvarying vec2 v_pat;\nvarying vec2 v_mix;\n"
	"varying float v_len;\nvarying float v_side;\nvarying float v_fade;\nvarying float v_dash;\n"
	"varying vec4 v_col;\nvarying vec4 v_edge;\n"
	"void main() {\n"
	"    float dist = length(v_n) * v_w.x;\n"
	"    float edge = v_w.y > 0.0 ? v_w.y : 1.0;\n"
	"    float a = clamp((edge - dist) / max(u_blur, 0.001), 0.0, 1.0);\n"
	"    if (v_side < 0.0) a *= 0.75;\n"
	"    vec4 c = v_col;\n"
	"    if (u_mode > 0.5) c = mix(c, u_tint, v_mix.x);\n"
	"    if (u_mode > 1.5) c.rgb *= v_mix.y;\n"
	"    if (u_mode > 2.5) c *= texture2D(u_tex, v_uv);\n"
	"    if (u_dash.x > 0.0) {\n"
	"        float f = fract(v_dash * u_dash.x + v_len);\n"
	"        a *= f < u_dash.y ? 1.0 : 0.25;\n"
	"    }\n"
	"    if (v_fade > u_fade) a *= 1.0 - (v_fade - u_fade);\n"
	"    float g = v_pat.x > v_pat.y ? v_pat.x : v_pat.y;\n"
	"    if (g > 0.5) {\n"
	"        c.rgb = c.rgb * 0.9 + 0.1 * v_edge.rgb;\n"
	"    } else if (g > 0.25) {\n"
	"        c.rgb = c.rgb * 0.95 + 0.05 * v_edge.rgb;\n"
	"    }\n"
	"    if (v_t0.x + v_t1.y > 1.0) c.a *= 0.9;\n"
	"    if (v_t0.y < v_t1.x) a = min(a, 0.5 + 0.5 * v_edge.a);\n"
	"    float o = u_opacity > 0.0 ? u_opacity : 1.0;\n"
	"    if (c.a <= 0.0) c = vec4(0.0);\n"
	"    a *= o;\n";
static const char ptc_fs_kill[] =
	"    if (u_kill > 0.5) { if (a < u_kill) discard; }\n";
static const char ptc_fs_tail[] =
	"    vec3 rgb = v_len > 0.5 ? c.rgb : c.rgb * 0.98;\n"
	"    float alpha = c.a * a;\n"
	"    alpha = alpha > 1.0 ? 1.0 : alpha;\n"
	"    gl_FragColor = vec4(rgb * alpha, alpha);\n"
	"}\n";

/* The trivial fragment shader: one varying, no branch but the discard's
 * (ptc_fs_kill, the same never-taken test, between head and tail). */
static const char ptc_fs_triv_head[] =
	"precision mediump float;\n"
	"uniform float u_kill;\n"
	"varying vec4 v_col;\n"
	"void main() {\n"
	"    float a = v_col.a;\n";
static const char ptc_fs_triv_tail[] =
	"    gl_FragColor = vec4(v_col.rgb * a, a);\n"
	"}\n";

static char ptc_fsrc[4][2048];

static void ptc_fs_make(char *out, size_t n, const char *head, bool kill, const char *tail)
{
	snprintf(out, n, "%s%s%s", head, kill ? ptc_fs_kill : "", tail);
}

static void ptc_quad_vertex(struct ptc_vertex *v, uint32_t k, uint32_t q, uint32_t c)
{
	const uint32_t cols = PTC_COLS(k), col = q % cols, row = q / cols;
	const uint32_t h = (q * 2654435761u) ^ (c * 40503u);

	v->pos[0] = (float)((col + (c & 1u)) * ptc_kind[k].qw);
	v->pos[1] = (float)((row + (c >> 1)) * ptc_kind[k].qh);
	v->data[0] = (uint8_t)(h >> 24);
	v->data[1] = (uint8_t)(h >> 16);
	v->data[2] = (uint8_t)(h >> 8);
	v->data[3] = (uint8_t)(128u + (h & 127u));
}

/* the vertex buffer of kind k (draw after draw: rows in order), a row at a time */
static void ptc_upload(uint32_t k, GLuint vbo)
{
	const uint32_t cols = PTC_COLS(k);

	glBindBuffer(GL_ARRAY_BUFFER, vbo);
	glBufferData(GL_ARRAY_BUFFER, (GLsizeiptr)(PTC_QUADS(k) * 4u * sizeof(struct ptc_vertex)), NULL,
		     GL_STATIC_DRAW);
	for (uint32_t r = 0; r < PTC_ROWS(k); r++) {
		for (uint32_t x = 0; x < cols; x++)
			for (uint32_t c = 0; c < 4u; c++)
				ptc_quad_vertex(&ptc_row_v[x * 4u + c], k, r * cols + x, c);
		glBufferSubData(GL_ARRAY_BUFFER, (GLintptr)(r * cols * 4u * sizeof(struct ptc_vertex)),
				(GLsizeiptr)(cols * 4u * sizeof(struct ptc_vertex)), ptc_row_v);
	}
	glBindBuffer(GL_ARRAY_BUFFER, 0);
}

/* one index buffer for every draw: quad j is vertices 4j..4j+3, (0,1,2) (1,3,2) */
static void ptc_indices(GLuint ibo)
{
	const uint32_t per = PTC_W / 2u;

	glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ibo);
	glBufferData(GL_ELEMENT_ARRAY_BUFFER, (GLsizeiptr)(PTC_QPD_MAX * 6u * sizeof(uint16_t)), NULL, GL_STATIC_DRAW);
	for (uint32_t r = 0; r < PTC_QPD_MAX / per; r++) {
		static const uint8_t k6[6] = { 0, 1, 2, 1, 3, 2 };

		for (uint32_t x = 0; x < per; x++)
			for (uint32_t c = 0; c < 6u; c++)
				ptc_row_i[x * 6u + c] = (uint16_t)(4u * (r * per + x) + k6[c]);
		glBufferSubData(GL_ELEMENT_ARRAY_BUFFER, (GLintptr)(r * per * 6u * sizeof(uint16_t)),
				(GLsizeiptr)sizeof(ptc_row_i), ptc_row_i);
	}
}

struct ptc_arm {
	char name;
	uint8_t prog;  /* 0 rich+kill, 1 rich, 2 trivial+kill, 3 trivial */
	uint8_t kind;  /* 0 small, 1 big */
	const char *what, *pass;
};

static const struct ptc_arm ptc_arms[] = {
	{ 'A', 0, 0, "rich, discard not reachable", "TRANSLUCENT" },
	{ 'B', 1, 0, "rich, no discard", "TRANSLUCENT" },
	{ 'C', 2, 0, "trivial, discard not reachable", "TRANSLUCENT" },
	{ 'D', 3, 0, "trivial, no discard", "TRANSLUCENT" },
	{ 'E', 1, 1, "rich, no discard, 4x larger triangles", "TRANSLUCENT" },
};
#define PTC_NARMS (sizeof(ptc_arms) / sizeof(ptc_arms[0]))

/* the median of n values (sorts them) */
static uint32_t ptc_median(uint32_t *v, uint32_t n)
{
	for (uint32_t i = 1; i < n; i++)
		for (uint32_t j = i; j > 0 && v[j - 1] > v[j]; j--) {
			const uint32_t t = v[j];

			v[j] = v[j - 1];
			v[j - 1] = t;
		}
	return v[n / 2u];
}

static void ptc_frame(uint32_t k, GLint a_pos, GLint a_data)
{
	const uint32_t qpd = PTC_QUADS(k) / PTC_DRAWS;

	glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
	for (uint32_t d = 0; d < PTC_DRAWS; d++) {
		const uintptr_t at = (uintptr_t)d * qpd * 4u * sizeof(struct ptc_vertex);

		glVertexAttribPointer((GLuint)a_pos, 2, GL_FLOAT, GL_FALSE, sizeof(struct ptc_vertex), (const void *)at);
		glVertexAttribPointer((GLuint)a_data, 4, GL_UNSIGNED_BYTE, GL_TRUE, sizeof(struct ptc_vertex),
				      (const void *)(at + offsetof(struct ptc_vertex, data)));
		glDrawElements(GL_TRIANGLES, (GLsizei)(qpd * 6u), GL_UNSIGNED_SHORT, (const void *)0);
	}
	glFinish();
}

/* the pixels compared between arms (GL window coordinates) */
static const uint32_t ptc_probe[3][2] = { { 352u, 252u }, { 11u, 7u }, { 690u, 497u } };

static bool ptc_same(const char *what, const uint32_t *a, const uint32_t *b)
{
	bool ok = true;

	for (int i = 0; i < 3; i++) {
		for (int c = 0; c < 4; c++) {
			const int x = (int)((a[i] >> (8 * c)) & 0xffu), y = (int)((b[i] >> (8 * c)) & 0xffu);

			ok &= x - y <= 1 && y - x <= 1;
		}
		pr_info("gl_test: %s pixel (%u,%u): %08x %08x\n", what, ptc_probe[i][0], ptc_probe[i][1],
			(unsigned)a[i], (unsigned)b[i]);
	}
	return expect_u32(what, ok ? 1u : 0u, 1u);
}

static int case_ptcost(void)
{
	GLuint prog[4] = { 0 }, tex = 0, rb = 0, fbo = 0, ibo = 0, vbo[2] = { 0, 0 };
	uint32_t px[PTC_NARMS][3];
	bool ok = true;

	free_all_objects();
	while (glGetError() != GL_NO_ERROR)
		;
	ptc_fs_make(ptc_fsrc[0], sizeof(ptc_fsrc[0]), ptc_fs_head, true, ptc_fs_tail);
	ptc_fs_make(ptc_fsrc[1], sizeof(ptc_fsrc[1]), ptc_fs_head, false, ptc_fs_tail);
	ptc_fs_make(ptc_fsrc[2], sizeof(ptc_fsrc[2]), ptc_fs_triv_head, true, ptc_fs_triv_tail);
	ptc_fs_make(ptc_fsrc[3], sizeof(ptc_fsrc[3]), ptc_fs_triv_head, false, ptc_fs_triv_tail);
	for (int i = 0; i < 4; i++) {
		prog[i] = link_program(ptc_vs, ptc_fsrc[i]);
		if (!prog[i])
			continue;
		glUseProgram(prog[i]);
		glUniform2f(glGetUniformLocation(prog[i], "u_scale"), 2.0f / (float)PTC_W, 2.0f / (float)PTC_H);
		glUniform4f(glGetUniformLocation(prog[i], "u_k"), 0.75f, 0.25f, 0.9f, 0.5f);
		/* the unreachable discard: u_kill 0 fails the u_kill > 0.5 test */
		glUniform1f(glGetUniformLocation(prog[i], "u_kill"), 0.0f);
		glUniform1i(glGetUniformLocation(prog[i], "u_tex"), 0);
		glUniform1f(glGetUniformLocation(prog[i], "u_mode"), 2.0f);
		glUniform1f(glGetUniformLocation(prog[i], "u_opacity"), 0.8f);
		glUniform1f(glGetUniformLocation(prog[i], "u_blur"), 0.5f);
		glUniform4f(glGetUniformLocation(prog[i], "u_tint"), 0.9f, 0.6f, 0.3f, 1.0f);
		glUniform2f(glGetUniformLocation(prog[i], "u_dash"), 0.125f, 0.75f);
		glUniform1f(glGetUniformLocation(prog[i], "u_fade"), 0.7f);
	}
	/* check 1 */
	if (!expect_u32("ptcost: programs linked",
			(prog[0] ? 1u : 0u) + (prog[1] ? 1u : 0u) + (prog[2] ? 1u : 0u) + (prog[3] ? 1u : 0u), 4u)) {
		ok = false;
		goto out;
	}

	glGenTextures(1, &tex);
	glBindTexture(GL_TEXTURE_2D, tex);
	glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, PTC_W, PTC_H, 0, GL_RGBA, GL_UNSIGNED_BYTE, NULL);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
	glBindTexture(GL_TEXTURE_2D, 0);
	glGenRenderbuffers(1, &rb);
	glBindRenderbuffer(GL_RENDERBUFFER, rb);
	glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8_OES, PTC_W, PTC_H);
	glBindRenderbuffer(GL_RENDERBUFFER, 0);
	glGenFramebuffers(1, &fbo);
	glBindFramebuffer(GL_FRAMEBUFFER, fbo);
	glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
	glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb);
	glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rb);
	/* check 2 */
	if (!expect_u32("ptcost: framebuffer complete", glCheckFramebufferStatus(GL_FRAMEBUFFER),
			GL_FRAMEBUFFER_COMPLETE)) {
		ok = false;
		goto out;
	}

	glGenBuffers(1, &ibo);
	ptc_indices(ibo);
	glGenBuffers(2, vbo);
	ptc_upload(0, vbo[0]);
	ptc_upload(1, vbo[1]);

	/* the map's line state */
	glViewport(0, 0, PTC_W, PTC_H);
	glDisable(GL_SCISSOR_TEST);
	glDisable(GL_CULL_FACE);
	glColorMask(GL_TRUE, GL_TRUE, GL_TRUE, GL_TRUE);
	glEnable(GL_BLEND);
	glBlendFunc(GL_ONE, GL_ONE_MINUS_SRC_ALPHA);
	glBlendEquation(GL_FUNC_ADD);
	glEnable(GL_DEPTH_TEST);
	glDepthFunc(GL_LEQUAL);
	glDepthMask(GL_FALSE);
	glEnable(GL_STENCIL_TEST);
	glStencilFunc(GL_EQUAL, (GLint)PTC_REF, 0xffu);
	glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
	glStencilMask(0u);
	glClearColor(0.0f, 0.0f, 0.0f, 0.0f);
	glClearDepthf(1.0f);
	glClearStencil((GLint)PTC_REF);
	/* check 3 */
	if (!expect_u32("ptcost: error after the setup", glGetError(), GL_NO_ERROR)) {
		ok = false;
		goto out;
	}
	pr_info("gl_test: ptcost: %u arms, target %ux%u RGBA8 + DEPTH24_STENCIL8, %u draws a frame, %u frames an arm\n",
		(unsigned)PTC_NARMS, PTC_W, PTC_H, PTC_DRAWS, PTC_FRAMES);

	for (unsigned ai = 0; ai < PTC_NARMS; ai++) {
		const struct ptc_arm *a = &ptc_arms[ai];
		const GLuint p = prog[a->prog];
		const GLint a_pos = glGetAttribLocation(p, "a_pos"), a_data = glGetAttribLocation(p, "a_data");
		const uint32_t tris = PTC_QUADS(a->kind) * 2u, frags = PTC_W * PTC_H;
		uint32_t ta[PTC_FRAMES], td[PTC_FRAMES], wall[PTC_FRAMES], pc0[7], pc1[7], seq0, seq1;
#ifdef CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF
		struct pvr_hwperf_clock hwperf_clk = { 0 };
#endif

		glUseProgram(p);
		glBindBuffer(GL_ARRAY_BUFFER, vbo[a->kind]);
		glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ibo);
		glEnableVertexAttribArray((GLuint)a_pos);
		glEnableVertexAttribArray((GLuint)a_data);
		/* the warm-up frame: the program's first draw stays out of the arm */
		ptc_frame(a->kind, a_pos, a_data);
#ifdef CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF
		pr_info("pvr-hwperf-case265: arm %c begin\n", a->name);
		(void)pvr_fw_hwperf_drain(); /* the mark only, not measured */
#endif
		seq0 = gl_test_kicks_done();
		for (uint32_t f = 0; f < PTC_FRAMES; f++) {
			uint32_t t0, k0 = gl_test_kicks_done();

#ifdef CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF
			pvr_fw_hwperf_clock(&hwperf_clk);
#endif
			gl_test_perf_read(pc0);
			t0 = now_ms();
			ptc_frame(a->kind, a_pos, a_data);
			wall[f] = now_ms() - t0;
			gl_test_perf_read(pc1);
			ta[f] = (pc1[0] - pc0[0]) / 800u;
			td[f] = (pc1[1] - pc0[1]) / 800u;
			pr_info("gl_test: ptcost arm %c frame %u: TA busy %u us, 3D busy %u us, %u kicks, wall %u ms\n",
				a->name, f, ta[f], td[f], gl_test_kicks_done() - k0, wall[f]);
#ifdef CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF
			(void)pvr_fw_hwperf_drain_join(&hwperf_clk);
#endif
		}
		seq1 = gl_test_kicks_done();
#ifdef CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF
		pr_info("pvr-hwperf-case265: arm %c end\n", a->name);
#endif
		{
			const uint32_t kicks = seq1 - seq0, kpf = kicks / PTC_FRAMES ? kicks / PTC_FRAMES : 1u;
			const uint32_t ta_med = ptc_median(ta, PTC_FRAMES), td_med = ptc_median(td, PTC_FRAMES);
			/* hundredths of a ns */
			const uint32_t ns_frag = (uint32_t)((uint64_t)td_med * 100000u / frags);

			pr_info("gl_test: ptcost arm %c (%s, pass %s): %u tris, %u px, %u draws, %u frames, %u kicks: "
				"TA busy median %u us, 3D busy median %u us, TA a kick %u us, 3D a kick %u us, "
				"%u.%02u ns 3D a fragment, wall median %u ms\n",
				a->name, a->what, a->pass, tris, frags, PTC_DRAWS, PTC_FRAMES, kicks, ta_med, td_med,
				ta_med / kpf, td_med / kpf, ns_frag / 100u, ns_frag % 100u, ptc_median(wall, PTC_FRAMES));
		}
		for (int i = 0; i < 3; i++) {
			px[ai][i] = 0;
			glReadPixels((GLint)ptc_probe[i][0], (GLint)ptc_probe[i][1], 1, 1, GL_RGBA, GL_UNSIGNED_BYTE,
				     &px[ai][i]);
		}
		glDisableVertexAttribArray((GLuint)a_pos);
		glDisableVertexAttribArray((GLuint)a_data);
		/* checks 4..8, one an arm */
		ok &= expect_u32("ptcost: error after the arm", glGetError(), GL_NO_ERROR);
	}
	/* the never-taken discard changes no pixel (checks 9, 10) */
	ok &= ptc_same("ptcost: A = B", px[0], px[1]);
	ok &= ptc_same("ptcost: C = D", px[2], px[3]);

out:
	glDisable(GL_BLEND);
	glDisable(GL_DEPTH_TEST);
	glDepthMask(GL_TRUE);
	glDisable(GL_STENCIL_TEST);
	glStencilMask(0xffu);
	glStencilFunc(GL_ALWAYS, 0, 0xffu);
	glStencilOp(GL_KEEP, GL_KEEP, GL_KEEP);
	glClearStencil(0);
	glBindBuffer(GL_ARRAY_BUFFER, 0);
	glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
	glDeleteBuffers(2, vbo);
	glDeleteBuffers(1, &ibo);
	glBindFramebuffer(GL_FRAMEBUFFER, 0);
	glDeleteFramebuffers(1, &fbo);
	glDeleteRenderbuffers(1, &rb);
	glDeleteTextures(1, &tex);
	glViewport(0, 0, TW, TH);
	glUseProgram(0);
	for (int i = 0; i < 4; i++)
		if (prog[i])
			glDeleteProgram(prog[i]);
	return ok ? 0 : -1;
}
