// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
/* ---- case 267: what a 3D job costs a TA job that runs beside it (ta3d) -----
 * Included by gl_test.c after gl_test_ptcost.inc: it draws that case's mesh
 * with that case's program (ptc_vs, the rich fragment shader without the
 * discard, ptc_upload, ptc_indices) and uses gl_test.c's static helpers.
 *
 * Issue #33927. On the Verdin AM62P the TA job of a map page's frame ran
 * about 4 ms longer when a 3D job of a second context (a window drawn 60
 * times a second) overlapped it, and the extra time did not grow with the
 * overlap. This case is the stand-in: two contexts on one thread, the kicks
 * posted in a chosen order, each job's start and end read from the
 * firmware's HWPerf stream.
 *
 *   A  the harness context. One frame is ptcost's small-quad mesh (2x3 px
 *      quads, 29,568 triangles a draw) with ptcost's 13-varying program
 *      into a 704x504 RGBA8 texture, opaque: one draw of 2816 quads that
 *      reach the tiles, then a number of whole draws that are culled after
 *      their vertices are shaded (118,272 visible triangles of 30 output
 *      dwords do not fit the parameter buffer: the freelist stops at 1536
 *      pages and the kick never completes). The count of culled draws is
 *      set once from the TA busy counter (frames of 2 and of 6) to come
 *      nearest TA3D_A_TA_US; after that every frame has the same draws and
 *      vertices, so the TA work is constant. One kick a frame.
 *   B  a second context (gl_context_create). One frame is a clear and a
 *      number of blended full-target quads (and a last partial one) into an
 *      800x600 RGBA8 texture: four vertices a quad, 480,000 fragments a
 *      layer. Two fills: "tex" reads a 512x512 texture one texel a pixel,
 *      "math" computes its colour and reads no texture. The layers are
 *      chosen from a calibration (two frames of 2 and of 8 layers a fill,
 *      3D busy time) so that B's 3D job lasts a given share of A's TA time.
 *      Each B frame in a job has its own target, so no B kick waits for
 *      another's target.
 *
 * The firmware runs one TA job at a time and each kick is one TA and one 3D
 * command (render.rs submit: GEOM has no fence, 3D waits for its own
 * geometry). So a B kick posted after A's waits for A's TA: a 3D job can
 * overlap A's TA only when B's kick was posted before A's. B's TA is a few
 * quads; its 3D then starts as A's TA does, or after the B 3D before it. A
 * 3D job that starts inside A's TA with the 3D lane idle before it cannot be
 * made from render kicks; the variants cover what can:
 *
 *   none     A alone                                     0 starts, 0 ends
 *   cover    one B of 3 times A's TA time, posted        0 starts, 0 ends,
 *            1.5 ms before A                             covered whole
 *   endstart a B of 140 % and a B of 3 times A's TA      1 end and 1 start,
 *            time behind it, A right behind (the host    covered whole
 *            takes about 5 ms to build the second B
 *            and A, so the first B has to last)
 *   end45    one B of 45 %, 1 ms before A                1 end
 *   end80    one B of 80 %, 1 ms before A                1 end
 *   short3   three B of 15 % each, A right behind        3 ends, 2 starts
 *   coverm   cover with the "math" fill, 5 times A's TA time
 *   end45m   end45 with the "math" fill
 *   covermq  coverm with the fence wait's 20 ms re-post off
 *            (pvr_render_wait_repost; the Zephyr image only): a job of
 *            cover, endstart and coverm waits past 20 ms, so the kick is
 *            posted again while A's TA job runs
 *
 * (cover against endstart: one more end and start at the same cover; end45
 * against short3: two more of each at about the same cover; none, end45,
 * end80, cover: the cover alone; tex against math: a fill that reads memory
 * against one that only computes. The shares are of A's TA time alone: a TA
 * job that runs slower beside a 3D job is covered for longer than the share
 * says, which is why the covering B is 3 and 5 times A's time.)
 *
 * Each variant runs 2 warm-up jobs and TA3D_JOBS measured ones. A job: B's
 * frames (glFlush each), the lead, A's frame (glFlush), glFinish on both.
 * Lines:
 *   gl_test: ta3d: A <q> visible quads and <n> culled draws (<t> tris): TA busy <us> us, 3D busy <us> us, <k> kicks a frame
 *   gl_test: ta3d: B <fill>: 3D busy <us> us at 2 layers, <us> us at 8: <us> us a layer + <us> us
 *   gl_test: ta3d variant <name> begin: <spec>
 *   gl_test: ta3d variant <name> busy: <n> jobs, TA busy us median <m> p10 <a> p90 <b> min <c> max <d>,
 *            3D busy us median <m>, wall us median <m>, reposts <r>
 * "TA busy" is the GPU's own busy counter over the whole job (A's TA and B's
 * small ones). With CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF each job is followed by
 * one drain joined to its kicks (pvr_fw_hwperf_drain_kicks: the numbers of
 * the "pvr-hwperf kick" lines, docs/notes/pvr-hwperf.md), and A's TA job
 * (the longest TA task of the job) is read against the 3D tasks of the other
 * kicks: queued is its kick's post to its start, run its start to its end,
 * a 3D start or end inside is one strictly between the two, covered the
 * part of the run with such a 3D task running. Then:
 *   gl_test: ta3d variant <name> job <j> kick seq <s> lane <ta|3d> ctx <c> queued <us> start <us> end <us>
 *            (the first TA3D_SHOWN jobs: every task of the job, times from the drain's first packet)
 *   gl_test: ta3d variant <name> hwperf: <n> jobs, <bad> not read:
 *            queued us median <m> p10 <a> p90 <b> min <c> max <d>; run us median <m> p10 .. max <d>;
 *            covered us median <m> p10 <a> p90 <b>; 3D starts inside 0:<n> 1:<n> 2:<n> 3+:<n>;
 *            3D ends inside 0:<n> 1:<n> 2:<n> 3+:<n>; B 3D us median <m> (first), <m> (last)
 *   gl_test: ta3d variant <name> run us histogram from <lo> step 250: <n> <n> ...
 *
 * PASS: the programs link, the targets are complete, every frame is one kick
 * and no GL error. The times are a log only. Every GPU in effect; the
 * meaning is the PowerVR's. SKIP when the pool has no free context for B.
 * Not in the set; by number. TA3D_JOBS (208) and TA3D_A_TA_US (11500, the TA
 * time A's culled draw count aims at) may be set at compile time.
 * ------------------------------------------------------------------------- */
#ifndef TA3D_JOBS
#define TA3D_JOBS 208u
#endif
#ifndef TA3D_A_TA_US
#define TA3D_A_TA_US 11500u
#endif
#define TA3D_WARM   2u
#define TA3D_BW     800u
#define TA3D_BH     600u
#define TA3D_BTEX   512u
#define TA3D_BMAX   3u  /* B frames in a job: with A's, the back end's four frame sets */
#define TA3D_A_MAX  96u /* culled draws a frame at most */
#define TA3D_A_VIS  2816u /* quads of the visible draw: 8 rows of 352 */

static const char ta3d_b_vs[] =
	"attribute vec2 a_pos;\n"
	"uniform float u_h;\n"
	"uniform vec2 u_uv;\n"
	"varying vec2 v_uv;\n"
	"void main() {\n"
	"    vec2 p = vec2(a_pos.x, a_pos.y * u_h);\n"
	"    v_uv = p * u_uv;\n"
	"    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);\n"
	"}\n";
static const char ta3d_b_fs_tex[] =
	"precision mediump float;\n"
	"uniform sampler2D u_tex;\n"
	"varying vec2 v_uv;\n"
	"void main() {\n"
	"    gl_FragColor = texture2D(u_tex, v_uv) * 0.5;\n"
	"}\n";
static const char ta3d_b_fs_math[] =
	"precision mediump float;\n"
	"varying vec2 v_uv;\n"
	"void main() {\n"
	"    vec2 p = fract(v_uv * 7.0);\n"
	"    float a = dot(p, vec2(0.37, 0.61));\n"
	"    float b = fract(a * 13.0 + p.x * p.y);\n"
	"    vec3 c = vec3(a, b, 1.0 - a) * (0.5 + 0.5 * b);\n"
	"    c = mix(c, c.zxy, fract(b * 5.0));\n"
	"    gl_FragColor = vec4(c, 1.0) * 0.5;\n"
	"}\n";

/* one B frame: a 3D job of pct % of A's TA time plus plus_us */
struct ta3d_bjob {
	uint16_t pct;
	uint16_t plus_us;
};

struct ta3d_variant {
	const char *name;
	uint8_t fill;      /* 0 tex, 1 math */
	uint8_t nb;        /* B frames a job */
	uint16_t lead_us;  /* from B's last flush to A's frame */
	uint8_t norepost;  /* the fence wait's 20 ms re-post off for the variant */
	struct ta3d_bjob b[TA3D_BMAX];
};

static const struct ta3d_variant ta3d_variants[] = {
	{ "none", 0, 0, 0, 0, { { 0, 0 } } },
	{ "cover", 0, 1, 1500, 0, { { 300, 0 } } },
	{ "endstart", 0, 2, 0, 0, { { 140, 0 }, { 300, 0 } } },
	{ "end45", 0, 1, 1000, 0, { { 45, 0 } } },
	{ "end80", 0, 1, 1000, 0, { { 80, 0 } } },
	{ "short3", 0, 3, 0, 0, { { 15, 0 }, { 15, 0 }, { 15, 0 } } },
	{ "coverm", 1, 1, 1500, 0, { { 500, 0 } } },
	{ "end45m", 1, 1, 1000, 0, { { 45, 0 } } },
	{ "covermq", 1, 1, 1500, 1, { { 500, 0 } } },
};
#define TA3D_NVARIANTS (sizeof(ta3d_variants) / sizeof(ta3d_variants[0]))

struct ta3d_state {
	/* A */
	GLint a_pos, a_data;
	uint32_t a_draws;
	/* B */
	GLuint b_prog[2], b_fbo[TA3D_BMAX];
	GLint b_h[2];
	uint32_t b_layer_us[2], b_base_us[2]; /* 3D time: base + layers * layer */
};

/* The lead between B's flush and A's frame. Only the Zephyr image has a
 * microsecond wait; the hosted builds and the host harness's copy (no GPU
 * runs a kick there) go straight on. */
static void ta3d_delay(uint32_t us)
{
#ifdef __ZEPHYR__
	if (us)
		k_busy_wait(us);
#else
	(void)us;
#endif
}

static uint32_t ta3d_wall_us(void)
{
#ifdef __ZEPHYR__
	return (uint32_t)k_cyc_to_us_floor64(k_cycle_get_64());
#else
	return now_ms() * 1000u;
#endif
}

/* A's frame: the same draws every time; no flush. The first draw is
 * TA3D_A_VIS quads that reach the tiles; the a_draws after it are culled
 * (every quad is counter-clockwise, and GL_FRONT is culled): their vertices
 * are shaded and their triangles set up and dropped, which is TA time with
 * no parameter-buffer memory. */
static void ta3d_a_frame(const struct ta3d_state *s)
{
	const uint32_t qpd = PTC_QUADS(0) / PTC_DRAWS;

	glClear(GL_COLOR_BUFFER_BIT);
	glDisable(GL_CULL_FACE);
	for (uint32_t d = 0; d <= s->a_draws; d++) {
		const uintptr_t at = (uintptr_t)(d % PTC_DRAWS) * qpd * 4u * sizeof(struct ptc_vertex);

		glVertexAttribPointer((GLuint)s->a_pos, 2, GL_FLOAT, GL_FALSE, sizeof(struct ptc_vertex),
				      (const void *)at);
		glVertexAttribPointer((GLuint)s->a_data, 4, GL_UNSIGNED_BYTE, GL_TRUE, sizeof(struct ptc_vertex),
				      (const void *)(at + offsetof(struct ptc_vertex, data)));
		glDrawElements(GL_TRIANGLES, (GLsizei)((d ? qpd : TA3D_A_VIS) * 6u), GL_UNSIGNED_SHORT,
			       (const void *)0);
		if (d == 0)
			glEnable(GL_CULL_FACE);
	}
	glDisable(GL_CULL_FACE);
}

/* B's frame into target t: `milli` thousandths of a layer; no flush */
static void ta3d_b_frame(const struct ta3d_state *s, uint32_t fill, uint32_t t, uint32_t milli)
{
	glBindFramebuffer(GL_FRAMEBUFFER, s->b_fbo[t]);
	glUseProgram(s->b_prog[fill]);
	glClear(GL_COLOR_BUFFER_BIT);
	glUniform1f(s->b_h[fill], 1.0f);
	for (uint32_t l = 0; l < milli / 1000u; l++)
		glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
	if (milli % 1000u >= 20u) {
		glUniform1f(s->b_h[fill], (float)(milli % 1000u) / 1000.0f);
		glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
	}
}

/* thousandths of a layer for a B 3D job of `us` (at least a fifth of a layer) */
static uint32_t ta3d_b_milli(const struct ta3d_state *s, uint32_t fill, uint32_t us)
{
	const uint32_t over = us > s->b_base_us[fill] ? us - s->b_base_us[fill] : 0u;
	const uint32_t m = (uint32_t)((uint64_t)over * 1000u / (s->b_layer_us[fill] ? s->b_layer_us[fill] : 1u));

	return m < 200u ? 200u : m;
}

static void ta3d_sort(uint32_t *v, uint32_t n)
{
	for (uint32_t i = 1; i < n; i++)
		for (uint32_t j = i; j > 0 && v[j - 1] > v[j]; j--) {
			const uint32_t x = v[j];

			v[j] = v[j - 1];
			v[j - 1] = x;
		}
}

#define TA3D_SHOWN 3u /* jobs whose tasks are printed, a variant */
#define TA3D_HIST 40u /* bins of 250 us */

/* per job: TA busy, 3D busy, wall; then from HWPerf: queued, run, covered,
 * the first and the last B 3D task's time (us), 3D starts and ends inside */
static uint32_t ta3d_v[8][TA3D_JOBS];

/* v sorted: "median <m> p10 <a> p90 <b> min <c> max <d>" */
static void ta3d_spread(char *out, size_t cap, uint32_t *v, uint32_t n)
{
	if (!n) {
		snprintf(out, cap, "none");
		return;
	}
	ta3d_sort(v, n);
	snprintf(out, cap, "median %u p10 %u p90 %u min %u max %u", v[n / 2u], v[n / 10u], v[n * 9u / 10u], v[0],
		 v[n - 1u]);
}

#ifdef CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF
static uint8_t ta3d_ns[TA3D_JOBS], ta3d_ne[TA3D_JOBS];

/* Read one job's tasks: A's TA job against the other kicks' 3D tasks. Row i
 * of the job's figures; false when the job has no TA task joined to its
 * kick's post, or the drain did not give a TA and a 3D task for every kick
 * of the job (counted as "not read"). */
static bool ta3d_read(const struct yd_pvr_hwperf_kick *k, uint32_t n, uint32_t want, uint32_t i)
{
	const struct yd_pvr_hwperf_kick *ta = NULL;
	uint64_t cov = 0, first = 0, last = 0;
	uint32_t ns = 0, ne = 0;

	for (uint32_t j = 0; j < n; j++)
		if (k[j].lane == 0u && (!ta || k[j].end_ns - k[j].start_ns > ta->end_ns - ta->start_ns))
			ta = &k[j];
	/* a drain that did not give the job's every task (the stretch crossed
	 * the buffer's wrap and the reader stopped: the drain's warning line) */
	if (n != want || !ta || !(ta->flags & 1u))
		return false;
	for (uint32_t j = 0; j < n; j++) {
		const uint64_t b0 = k[j].start_ns, b1 = k[j].end_ns;
		const uint64_t lo = b0 > ta->start_ns ? b0 : ta->start_ns, hi = b1 < ta->end_ns ? b1 : ta->end_ns;

		if (k[j].lane != 1u || k[j].seq == ta->seq)
			continue;
		if (!first)
			first = b1 - b0;
		last = b1 - b0;
		ns += b0 > ta->start_ns && b0 < ta->end_ns;
		ne += b1 > ta->start_ns && b1 < ta->end_ns;
		if (hi > lo)
			cov += hi - lo;
	}
	ta3d_v[3][i] = (uint32_t)(ta->k2s_ns / 1000u);
	ta3d_v[4][i] = (uint32_t)((ta->end_ns - ta->start_ns) / 1000u);
	ta3d_v[5][i] = (uint32_t)(cov / 1000u);
	ta3d_v[6][i] = (uint32_t)(first / 1000u);
	ta3d_v[7][i] = (uint32_t)(last / 1000u);
	ta3d_ns[i] = (uint8_t)ns;
	ta3d_ne[i] = (uint8_t)ne;
	return true;
}
#endif

static int case_ta3d(void)
{
	struct gl_context *a = s_harness_ctx, *b = NULL;
	struct ta3d_state s = { 0 };
	GLuint a_prog = 0, a_tex = 0, a_fbo = 0, a_ibo = 0, a_vbo = 0;
	GLuint b_tex[TA3D_BMAX] = { 0 }, b_src = 0, b_vbo = 0;
	static const float quad[8] = { 0.0f, 0.0f, 1.0f, 0.0f, 0.0f, 1.0f, 1.0f, 1.0f };
	uint32_t pc0[7], pc1[7], a_ta_us = 0, kicks_bad = 0, jobs = TA3D_JOBS;
	bool ok = true, skip = false;

	if (!a) {
		pr_err("gl_test: ta3d: no harness context\n");
		return -1;
	}
	gl_context_set_current(a);
	free_all_objects();
	while (glGetError() != GL_NO_ERROR)
		;

	/* ---- A: ptcost's rich program without the discard, its small quads ---- */
	ptc_fs_make(ptc_fsrc[1], sizeof(ptc_fsrc[1]), ptc_fs_head, false, ptc_fs_tail);
	a_prog = link_program(ptc_vs, ptc_fsrc[1]);
	/* check 1 */
	if (!expect_u32("ta3d: A's program linked", a_prog ? 1u : 0u, 1u))
		return -1;
	glUseProgram(a_prog);
	glUniform2f(glGetUniformLocation(a_prog, "u_scale"), 2.0f / (float)PTC_W, 2.0f / (float)PTC_H);
	glUniform4f(glGetUniformLocation(a_prog, "u_k"), 0.75f, 0.25f, 0.9f, 0.5f);
	glUniform1i(glGetUniformLocation(a_prog, "u_tex"), 0);
	glUniform1f(glGetUniformLocation(a_prog, "u_mode"), 2.0f);
	glUniform1f(glGetUniformLocation(a_prog, "u_opacity"), 0.8f);
	glUniform1f(glGetUniformLocation(a_prog, "u_blur"), 0.5f);
	glUniform4f(glGetUniformLocation(a_prog, "u_tint"), 0.9f, 0.6f, 0.3f, 1.0f);
	glUniform2f(glGetUniformLocation(a_prog, "u_dash"), 0.125f, 0.75f);
	glUniform1f(glGetUniformLocation(a_prog, "u_fade"), 0.7f);
	s.a_pos = glGetAttribLocation(a_prog, "a_pos");
	s.a_data = glGetAttribLocation(a_prog, "a_data");
	glGenTextures(1, &a_tex);
	glBindTexture(GL_TEXTURE_2D, a_tex);
	glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, PTC_W, PTC_H, 0, GL_RGBA, GL_UNSIGNED_BYTE, NULL);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
	glBindTexture(GL_TEXTURE_2D, 0);
	glGenFramebuffers(1, &a_fbo);
	glBindFramebuffer(GL_FRAMEBUFFER, a_fbo);
	glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, a_tex, 0);
	/* check 2 */
	if (!expect_u32("ta3d: A's framebuffer complete", glCheckFramebufferStatus(GL_FRAMEBUFFER),
			GL_FRAMEBUFFER_COMPLETE)) {
		ok = false;
		goto out_a;
	}
	glGenBuffers(1, &a_ibo);
	ptc_indices(a_ibo);
	glGenBuffers(1, &a_vbo);
	ptc_upload(0, a_vbo);
	glBindBuffer(GL_ARRAY_BUFFER, a_vbo);
	glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, a_ibo);
	glEnableVertexAttribArray((GLuint)s.a_pos);
	glEnableVertexAttribArray((GLuint)s.a_data);
	glViewport(0, 0, PTC_W, PTC_H);
	glDisable(GL_BLEND);
	glDisable(GL_DEPTH_TEST);
	glDisable(GL_STENCIL_TEST);
	glDisable(GL_SCISSOR_TEST);
	glDisable(GL_CULL_FACE);
	glClearColor(0.0f, 0.0f, 0.0f, 0.0f);

	/* A's culled draw count: the TA busy time at 2 and at 6 culled draws,
	 * then the count that comes nearest TA3D_A_TA_US, measured again */
	glCullFace(GL_FRONT);
	glFrontFace(GL_CCW);
	{
		static const uint32_t trial[2] = { 2u, 6u };
		uint32_t at[3] = { 0, 0, 0 };

		for (int pass = 0; pass < 3; pass++) {
			uint32_t ta[5], td[5], k0, k1 = 0;

			if (pass < 2) {
				s.a_draws = trial[pass];
			} else if (at[1] > at[0]) {
				const uint32_t per = (at[1] - at[0]) / 4u, base = at[0] > 2u * per ? at[0] - 2u * per : 0u;
				const uint32_t n = TA3D_A_TA_US > base ? (TA3D_A_TA_US - base + per / 2u) / per : 1u;

				s.a_draws = n < 1u ? 1u : n > TA3D_A_MAX ? TA3D_A_MAX : n;
			}
			ta3d_a_frame(&s);
			glFinish(); /* warm-up */
			for (int f = 0; f < 5; f++) {
				k0 = gl_test_kicks_done();
				gl_test_perf_read(pc0);
				ta3d_a_frame(&s);
				glFinish();
				gl_test_perf_read(pc1);
				k1 = gl_test_kicks_done() - k0;
				ta[f] = (pc1[0] - pc0[0]) / 800u;
				td[f] = (pc1[1] - pc0[1]) / 800u;
			}
			ta3d_sort(ta, 5);
			ta3d_sort(td, 5);
			at[pass] = ta[2];
			pr_info("gl_test: ta3d: A %u visible quads and %u culled draws (%u tris): TA busy %u us, 3D busy %u us, %u kicks a frame\n",
				TA3D_A_VIS, s.a_draws, (TA3D_A_VIS + s.a_draws * (PTC_QUADS(0) / PTC_DRAWS)) * 2u, ta[2],
				td[2], k1);
			if (pass == 2 && k1 > 1u)
				kicks_bad++;
		}
		a_ta_us = at[2];
	}
	if (!a_ta_us) {
		/* no busy counter (not the PowerVR, or the host): nothing to
		 * measure; the variants' shares are of the aim, two jobs each */
		a_ta_us = TA3D_A_TA_US;
		jobs = 2u;
	}
	/* check 3 */
	ok &= expect_u32("ta3d: error after A's setup", glGetError(), GL_NO_ERROR);

	/* ---- B: its own context, programs, targets ---------------------------- */
	b = gl_context_create(TW, TH);
	if (!b) {
		gl_context_set_current(a);
		pr_info("gl_test: case 267 ta3d: SKIP (no free context slot for B)\n");
		skip = true;
		goto out_a;
	}
	s.b_prog[0] = link_program(ta3d_b_vs, ta3d_b_fs_tex);
	s.b_prog[1] = link_program(ta3d_b_vs, ta3d_b_fs_math);
	/* check 4 */
	if (!expect_u32("ta3d: B's programs linked", (s.b_prog[0] ? 1u : 0u) + (s.b_prog[1] ? 1u : 0u), 2u)) {
		ok = false;
		goto out_b;
	}
	glGenTextures(1, &b_src);
	glBindTexture(GL_TEXTURE_2D, b_src);
	glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, TA3D_BTEX, TA3D_BTEX, 0, GL_RGBA, GL_UNSIGNED_BYTE, NULL);
	for (uint32_t y = 0; y < TA3D_BTEX; y++) {
		static uint32_t row[TA3D_BTEX];

		for (uint32_t x = 0; x < TA3D_BTEX; x++)
			row[x] = ((x * 2654435761u) ^ (y * 40503u * 65537u)) | 0xff000000u;
		glTexSubImage2D(GL_TEXTURE_2D, 0, 0, (GLint)y, TA3D_BTEX, 1, GL_RGBA, GL_UNSIGNED_BYTE, row);
	}
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_REPEAT);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_REPEAT);
	glGenFramebuffers(TA3D_BMAX, s.b_fbo);
	glGenTextures(TA3D_BMAX, b_tex);
	for (uint32_t t = 0; t < TA3D_BMAX; t++) {
		glBindTexture(GL_TEXTURE_2D, b_tex[t]);
		glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, TA3D_BW, TA3D_BH, 0, GL_RGBA, GL_UNSIGNED_BYTE, NULL);
		glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
		glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
		glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
		glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
		glBindFramebuffer(GL_FRAMEBUFFER, s.b_fbo[t]);
		glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, b_tex[t], 0);
		/* checks 5..7 */
		ok &= expect_u32("ta3d: B's framebuffer complete", glCheckFramebufferStatus(GL_FRAMEBUFFER),
				 GL_FRAMEBUFFER_COMPLETE);
	}
	if (!ok)
		goto out_b;
	glBindTexture(GL_TEXTURE_2D, b_src);
	glGenBuffers(1, &b_vbo);
	glBindBuffer(GL_ARRAY_BUFFER, b_vbo);
	glBufferData(GL_ARRAY_BUFFER, sizeof(quad), quad, GL_STATIC_DRAW);
	for (int f = 0; f < 2; f++) {
		const GLint pos = glGetAttribLocation(s.b_prog[f], "a_pos");

		glUseProgram(s.b_prog[f]);
		/* one texel a pixel, wrapped */
		glUniform2f(glGetUniformLocation(s.b_prog[f], "u_uv"), (float)TA3D_BW / (float)TA3D_BTEX,
			    (float)TA3D_BH / (float)TA3D_BTEX);
		if (f == 0)
			glUniform1i(glGetUniformLocation(s.b_prog[f], "u_tex"), 0);
		s.b_h[f] = glGetUniformLocation(s.b_prog[f], "u_h");
		glVertexAttribPointer((GLuint)pos, 2, GL_FLOAT, GL_FALSE, 0, (const void *)0);
		glEnableVertexAttribArray((GLuint)pos);
	}
	glViewport(0, 0, TA3D_BW, TA3D_BH);
	glEnable(GL_BLEND);
	glBlendFunc(GL_ONE, GL_ONE_MINUS_SRC_ALPHA);
	glClearColor(0.0f, 0.0f, 0.0f, 0.0f);

	/* B's 3D time: 2 layers and 8 layers a fill */
	for (uint32_t f = 0; f < 2; f++) {
		uint32_t at[2] = { 0, 0 };

		for (int p = 0; p < 2; p++) {
			const uint32_t milli = p ? 8000u : 2000u;
			uint32_t td[5];

			ta3d_b_frame(&s, f, 0, milli);
			glFinish(); /* warm-up */
			for (int i = 0; i < 5; i++) {
				gl_test_perf_read(pc0);
				ta3d_b_frame(&s, f, 0, milli);
				glFinish();
				gl_test_perf_read(pc1);
				td[i] = (pc1[1] - pc0[1]) / 800u;
			}
			ta3d_sort(td, 5);
			at[p] = td[2];
		}
		s.b_layer_us[f] = at[1] > at[0] ? (at[1] - at[0]) / 6u : 0u;
		s.b_base_us[f] = at[0] > 2u * s.b_layer_us[f] ? at[0] - 2u * s.b_layer_us[f] : 0u;
		pr_info("gl_test: ta3d: B %s: 3D busy %u us at 2 layers, %u us at 8: %u us a layer + %u us\n",
			f ? "math" : "tex", at[0], at[1], s.b_layer_us[f], s.b_base_us[f]);
		if (!s.b_layer_us[f])
			s.b_layer_us[f] = 1000u; /* no busy counter on this GPU: a layer count only */
	}
	/* check 8 */
	ok &= expect_u32("ta3d: error after B's setup", glGetError(), GL_NO_ERROR);
	gl_context_set_current(a);

	/* ---- the variants ------------------------------------------------------ */
	for (unsigned vi = 0; vi < TA3D_NVARIANTS; vi++) {
		const struct ta3d_variant *v = &ta3d_variants[vi];
		uint32_t milli[TA3D_BMAX] = { 0 }, rep0 = gl_test_reposts_total();
#ifdef CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF
		struct pvr_hwperf_clock hwperf_clk = { 0 };
		uint32_t hw_n = 0, hw_bad = 0;
#endif

		for (uint32_t i = 0; i < v->nb; i++)
			milli[i] = ta3d_b_milli(&s, v->fill,
						(uint32_t)((uint64_t)a_ta_us * v->b[i].pct / 100u) + v->b[i].plus_us);
		pr_info("gl_test: ta3d variant %s begin: %u B frames (%s) of %u, %u, %u thousandths of a layer, lead %u us, %u jobs\n",
			v->name, v->nb, v->fill ? "math" : "tex", milli[0], milli[1], milli[2], v->lead_us,
			jobs);
#if defined(__ZEPHYR__) && defined(GL_TEST_PVR)
		const bool repost0 = pvr_render_wait_repost;

		if (v->norepost)
			pvr_render_wait_repost = false;
#endif
		for (uint32_t j = 0; j < TA3D_WARM + jobs; j++) {
			const bool timed = j >= TA3D_WARM;
			uint32_t k0, t0, wall;

#ifdef CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF
			if (j == TA3D_WARM)
				(void)pvr_fw_hwperf_drain(); /* the mark only, not measured */
			pvr_fw_hwperf_clock(&hwperf_clk);
#endif
			k0 = gl_test_kicks_done();
			gl_test_perf_read(pc0);
			t0 = ta3d_wall_us();
			if (v->nb) {
				gl_context_set_current(b);
				for (uint32_t i = 0; i < v->nb; i++) {
					ta3d_b_frame(&s, v->fill, i, milli[i]);
					glFlush();
				}
				ta3d_delay(v->lead_us);
				gl_context_set_current(a);
			}
			ta3d_a_frame(&s);
			glFlush();
			glFinish();
			if (v->nb) {
				gl_context_set_current(b);
				glFinish();
				gl_context_set_current(a);
			}
			wall = ta3d_wall_us() - t0;
			gl_test_perf_read(pc1);
			if (!timed)
				continue;
			/* one kick a frame (where the render service counts them) */
			if (jobs == TA3D_JOBS && gl_test_kicks_done() - k0 != 1u + v->nb)
				kicks_bad++;
			ta3d_v[0][j - TA3D_WARM] = (pc1[0] - pc0[0]) / 800u;
			ta3d_v[1][j - TA3D_WARM] = (pc1[1] - pc0[1]) / 800u;
			ta3d_v[2][j - TA3D_WARM] = wall;
#ifdef CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF
			{
				static struct yd_pvr_hwperf_kick kk[16];
				uint32_t nk = 0;

				(void)pvr_fw_hwperf_drain_kicks(&hwperf_clk, kk, 16u, &nk);
				if (ta3d_read(kk, nk, 2u * (1u + v->nb), hw_n))
					hw_n++;
				else
					hw_bad++;
				for (uint32_t i = 0; j - TA3D_WARM < TA3D_SHOWN && i < nk; i++)
					pr_info("gl_test: ta3d variant %s job %u kick seq %u lane %s ctx %u queued %u start %u end %u\n",
						v->name, j - TA3D_WARM, kk[i].seq,
						kk[i].lane == 0u ? "ta" : kk[i].lane == 1u ? "3d" : "other", kk[i].ctx,
						(unsigned)(kk[i].k2s_ns / 1000u), (unsigned)(kk[i].start_ns / 1000u),
						(unsigned)(kk[i].end_ns / 1000u));
			}
#endif
		}
#if defined(__ZEPHYR__) && defined(GL_TEST_PVR)
		pvr_render_wait_repost = repost0;
#endif
		{
			char sp[3][96];

			for (int i = 0; i < 3; i++)
				ta3d_spread(sp[i], sizeof(sp[i]), ta3d_v[i], jobs);
			pr_info("gl_test: ta3d variant %s busy: %u jobs, TA busy us %s, 3D busy us median %u, wall us median %u, reposts %u\n",
				v->name, jobs, sp[0], ta3d_v[1][jobs / 2u], ta3d_v[2][jobs / 2u],
				gl_test_reposts_total() - rep0);
		}
#ifdef CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF
		{
			char sp[3][96], hist[TA3D_HIST * 5u + 8u];
			uint32_t cs[4] = { 0 }, ce[4] = { 0 }, bins[TA3D_HIST] = { 0 }, lo, at = 0;

			for (uint32_t i = 0; i < hw_n; i++) {
				cs[ta3d_ns[i] > 3u ? 3u : ta3d_ns[i]]++;
				ce[ta3d_ne[i] > 3u ? 3u : ta3d_ne[i]]++;
			}
			for (int i = 0; i < 3; i++)
				ta3d_spread(sp[i], sizeof(sp[i]), ta3d_v[3 + i], hw_n);
			ta3d_sort(ta3d_v[6], hw_n);
			ta3d_sort(ta3d_v[7], hw_n);
			pr_info("gl_test: ta3d variant %s hwperf: %u jobs, %u not read: queued us %s; run us %s\n",
				v->name, hw_n, hw_bad, sp[0], sp[1]);
			pr_info("gl_test: ta3d variant %s hwperf: covered us %s; 3D starts inside 0:%u 1:%u 2:%u 3+:%u; "
				"3D ends inside 0:%u 1:%u 2:%u 3+:%u; B 3D us median %u (first), %u (last)\n",
				v->name, sp[2], cs[0], cs[1], cs[2], cs[3], ce[0], ce[1], ce[2], ce[3],
				hw_n ? ta3d_v[6][hw_n / 2u] : 0u, hw_n ? ta3d_v[7][hw_n / 2u] : 0u);
			/* the run times (sorted by ta3d_spread) in bins of 250 us from the least */
			lo = hw_n ? ta3d_v[4][0] / 250u * 250u : 0u;
			for (uint32_t i = 0; i < hw_n; i++) {
				const uint32_t bin = (ta3d_v[4][i] - lo) / 250u;

				bins[bin < TA3D_HIST ? bin : TA3D_HIST - 1u]++;
			}
			hist[0] = 0;
			for (uint32_t i = 0; i < TA3D_HIST && at + 6u < sizeof(hist); i++)
				at += (uint32_t)snprintf(hist + at, sizeof(hist) - at, " %u", bins[i]);
			while (at >= 2u && hist[at - 1u] == '0' && hist[at - 2u] == ' ') {
				at -= 2u; /* the empty bins at the end */
				hist[at] = 0;
			}
			pr_info("gl_test: ta3d variant %s run us histogram from %u step 250:%s\n", v->name, lo, hist);
		}
#endif
		/* checks 9.., one a variant */
		ok &= expect_u32("ta3d: error after the variant (A)", glGetError(), GL_NO_ERROR);
	}
	/* the last check: each frame was one kick */
	ok &= expect_u32("ta3d: jobs whose frames were not one kick each", kicks_bad, 0u);

out_b:
	gl_context_set_current(b);
	ok &= expect_u32("ta3d: error at the end (B)", glGetError(), GL_NO_ERROR);
	glFinish();
	glBindFramebuffer(GL_FRAMEBUFFER, 0);
	glDeleteFramebuffers(TA3D_BMAX, s.b_fbo);
	glDeleteTextures(TA3D_BMAX, b_tex);
	glDeleteTextures(1, &b_src);
	glDeleteBuffers(1, &b_vbo);
	glUseProgram(0);
	for (int f = 0; f < 2; f++)
		if (s.b_prog[f])
			glDeleteProgram(s.b_prog[f]);
	gl_context_set_current(a);
	gl_context_destroy(b);
	gl_context_set_current(a);
out_a:
	glFinish();
	glBindBuffer(GL_ARRAY_BUFFER, 0);
	glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
	if (s.a_pos >= 0)
		glDisableVertexAttribArray((GLuint)s.a_pos);
	if (s.a_data >= 0)
		glDisableVertexAttribArray((GLuint)s.a_data);
	glDeleteBuffers(1, &a_vbo);
	glDeleteBuffers(1, &a_ibo);
	glBindFramebuffer(GL_FRAMEBUFFER, 0);
	glDeleteFramebuffers(1, &a_fbo);
	glDeleteTextures(1, &a_tex);
	glViewport(0, 0, TW, TH);
	glUseProgram(0);
	glDeleteProgram(a_prog);
	if (skip)
		return -3; /* skipped by name: no context for B */
	return ok ? 0 : -1;
}
