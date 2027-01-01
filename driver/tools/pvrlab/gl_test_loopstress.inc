// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
/* ---- case 281: one vertex loop drawn many thousand times (loopstress) -------
 * Included by gl_test.c after gl_test_offscreen800.inc (it uses that file's
 * band buffer and gl_test.c's static helpers; no build-file change).
 *
 * The GC7000UL of the i.MX 8M Nano (revision 0x6203) and of the i.MX8MP
 * (0x6204) hangs rarely in glmark2's [loop] scenes with fragment-loop=false
 * and fragment-uniform=false, on the Nano about once in 11,000 frames (issue
 * #36745). This case gives the GPU the same kind of frame without a display:
 *
 *   mesh      32 x 32 squares as 6144 vertices of GL_TRIANGLES, one vec3
 *             stream, side 5 with gaps of 0.02, 5 units before the camera,
 *             turned by a quarter of a degree a frame
 *   target    800x600, RGBA8 with a 24-bit depth and 8-bit stencil buffer;
 *             depth test LEQUAL, back faces culled, both cleared each frame
 *   loop      the vertex shader runs t = fract(3 t) in a loop whose limit is
 *             a uniform, set to 5
 *   control   the same vertex shader with the five steps written out
 *   fragment  five such steps written out, in every arm
 *
 * Two more arms, each only when LOOPSTRESS_ARMS has its bit:
 *
 *   loop-1pass    the loop arm's program with the limit set to 1, as in
 *                 glmark2's vertex-steps=1, which hung the Nano more often
 *   loop-noguard  the loop arm compiled without our compiler's hidden pass
 *                 counter and its two jumps, which Mesa's loop does not have
 *                 (gc_debug_set_loop_unguarded, a test knob of the library:
 *                 Vivante only)
 *
 * LOOPSTRESS_ARMS is a sum of 1 loop, 2 loop-1pass, 4 loop-noguard and 8
 * control; the arms run in this order. Without it: 9, loop and control.
 *
 * The shaders do what glmark2's do; the text is this file's own (glmark2 is
 * GPL-3.0-or-later). Our compiler gives all three the instruction words it
 * gives glmark2's (compared for the Nano's profile, 2027-01-01). That needs
 * the statement order here and the pass count declared where it is not used.
 *
 * Each frame is one clear and one draw, ended by eglSwapBuffers on a pbuffer:
 * it submits the frame and waits for the frame before it, as the swap of a
 * double-buffered window does, and shows nothing. Each arm draws
 * LOOPSTRESS_FRAMES frames (Zephyr: -DCONFIG_COMPILER_OPT='"-DLOOPSTRESS_FRAMES=<n>u"'
 * sets another count; "-DLOOPSTRESS_ARMS=<sum>u -DLOOPSTRESS_FRAMES=<n>u"
 * there sets both). Frame 1 goes into a target of
 * its own, the others into a second one, and the last frame has frame 1's
 * angle: at the end the two targets are read back and compared exactly.
 *
 * The lines:
 *   loopstress: <arm>: frame <n> of <N>, GPU resets <r>, lost work <l>, <t> ms
 *       about every 1000 frames
 *   loopstress: <arm>: HANG by frame <n>: ...
 *       when a count went up (the swap of frame n waits for frame n - 1)
 *   loopstress: <arm>: VERDICT <clean|HUNG|BAD PICTURE>: <n> frames, ...
 *       one an arm. HUNG: a reset or lost work, whatever the picture is
 * Resets are the driver's count (Vivante on Zephyr, PowerVR); elsewhere the
 * line says "not counted". Lost work is yakogl_gpu_work_lost(), on every GPU:
 * each wait that failed. An arm ends early after LOOPSTRESS_MAX_LOST of them.
 *
 * tests/gc_loop_stress.rs checks on the host what each arm's vertex program
 * is; it reads this file's shader strings and its table of arms.
 *
 * PASS: every arm run clean and no GL error. Every GPU. Not in the set; by number.
 * ------------------------------------------------------------------------- */
#ifndef LOOPSTRESS_FRAMES
#define LOOPSTRESS_FRAMES 20000u        /* frames an arm, 2 or more */
#endif
#define LS_ARM_LOOP     1u
#define LS_ARM_ONE_PASS 2u
#define LS_ARM_NO_GUARD 4u
#define LS_ARM_CONTROL  8u
#ifndef LOOPSTRESS_ARMS
#define LOOPSTRESS_ARMS (LS_ARM_LOOP | LS_ARM_CONTROL)
#endif
#if LOOPSTRESS_ARMS < 1 || LOOPSTRESS_ARMS > 15
#error "LOOPSTRESS_ARMS is a sum of 1 (loop), 2 (loop-1pass), 4 (loop-noguard) and 8 (control)"
#endif
#if LOOPSTRESS_ARMS & LS_ARM_NO_GUARD
#if !defined(GL_TEST_VIVANTE) || !defined(GL_TEST_KNOBS)
#error "the loop-noguard arm (LOOPSTRESS_ARMS bit 4) needs the Vivante library with its test knobs"
#endif
extern int gc_debug_set_loop_unguarded(int on); /* src/shaderc/online/select/loop_unguarded.rs */
#endif
#define LOOPSTRESS_MAX_LOST 16u
#define LS_W      800u
#define LS_H      600u
#define LS_GRID   32u
#define LS_NV     (LS_GRID * LS_GRID * 6u)
#define LS_TURN   1440u                 /* frames a turn */
#define LS_PASSES 5
#define LS_ROWS   (O8_BAND / 2u)        /* rows of each target held at a time */

static const char ls_vs_loop[] =
	"attribute vec3 a_pos;\n"
	"uniform mat4 u_mvp;\n"
	"uniform int u_passes;\n"
	"varying vec4 v_spare;\n"
	"void main() {\n"
	"    v_spare = vec4(1.0);\n"
	"    float t = fract(a_pos.x);\n"
	"    for (int n = 0; n < u_passes; n++)\n"
	"        t = fract(3.0 * t);\n"
	"    gl_Position = u_mvp * vec4(a_pos.x, a_pos.y + 0.1 * t * fract(a_pos.x), a_pos.z, 1.0);\n"
	"}\n";

static const char ls_vs_control[] =
	"attribute vec3 a_pos;\n"
	"uniform mat4 u_mvp;\n"
	"uniform int u_passes;\n"
	"varying vec4 v_spare;\n"
	"void main() {\n"
	"    v_spare = vec4(1.0);\n"
	"    float t = fract(a_pos.x);\n"
	"    t = fract(3.0 * t);\n"
	"    t = fract(3.0 * t);\n"
	"    t = fract(3.0 * t);\n"
	"    t = fract(3.0 * t);\n"
	"    t = fract(3.0 * t);\n"
	"    gl_Position = u_mvp * vec4(a_pos.x, a_pos.y + 0.1 * t * fract(a_pos.x), a_pos.z, 1.0);\n"
	"}\n";

static const char ls_fs[] =
	"precision mediump float;\n"
	"uniform int u_fs_passes;\n"
	"varying vec4 v_spare;\n"
	"void main() {\n"
	"    highp vec2 at = gl_FragCoord.xy;\n"
	"    float t = fract(at.x * at.y * 0.0001);\n"
	"    t = fract(3.0 * t);\n"
	"    t = fract(3.0 * t);\n"
	"    t = fract(3.0 * t);\n"
	"    t = fract(3.0 * t);\n"
	"    t = fract(3.0 * t);\n"
	"    gl_FragColor = vec4(t, t, t, 1.0);\n"
	"}\n";

#if defined(CONFIG_YAKOGL_DRV_GPU_VIVANTE)
extern uint32_t gc_render_resets(void); /* driver/src/vivante/gc_render.h */
#define LS_RESETS_COUNTED 1
static uint32_t ls_resets(void) { return gc_render_resets(); }
#elif defined(GL_TEST_PVR)
#define LS_RESETS_COUNTED 1
static uint32_t ls_resets(void) { return pvr_render_hwr_recoveries(); }
#else
#define LS_RESETS_COUNTED 0
static uint32_t ls_resets(void) { return 0; }
#endif

extern uint32_t yakogl_gpu_work_lost(void);

/* The arms, in the order they run. */
static const struct ls_arm_def {
	uint32_t bit;           /* of LOOPSTRESS_ARMS */
	const char *name, *vs;
	GLint passes;           /* u_passes; the control has no loop and ignores it */
	bool unguarded;         /* compiled without the loop's hidden counter */
} ls_arms[] = {
	{ LS_ARM_LOOP, "loop", ls_vs_loop, LS_PASSES, false },
	{ LS_ARM_ONE_PASS, "loop-1pass", ls_vs_loop, 1, false },
	{ LS_ARM_NO_GUARD, "loop-noguard", ls_vs_loop, LS_PASSES, true },
	{ LS_ARM_CONTROL, "control", ls_vs_control, LS_PASSES, false },
};

/* The mesh into the bound array buffer, a column of squares at a time. */
static void ls_mesh(void)
{
	static const uint8_t corner[6][2] = { { 0, 0 }, { 0, 1 }, { 1, 0 }, { 0, 1 }, { 1, 1 }, { 1, 0 } };
	static float col[LS_GRID * 6u * 3u];
	const float gap = 0.02f, side = (5.0f - 31.0f * gap) / 32.0f;

	glBufferData(GL_ARRAY_BUFFER, (GLsizeiptr)(LS_GRID * sizeof(col)), NULL, GL_STATIC_DRAW);
	for (uint32_t i = 0; i < LS_GRID; i++) {
		float *p = col;

		for (uint32_t j = 0; j < LS_GRID; j++)
			for (uint32_t k = 0; k < 6u; k++, p += 3) {
				p[0] = -2.5f + (float)i * (side + gap) + (corner[k][0] ? side : 0.0f);
				p[1] = 2.5f - (float)j * (side + gap) - (corner[k][1] ? side : 0.0f);
				p[2] = 0.0f;
			}
		glBufferSubData(GL_ARRAY_BUFFER, (GLintptr)(i * sizeof(col)), (GLsizeiptr)sizeof(col), col);
	}
}

/* A 60 degree perspective of 4:3, near 1 and far 1024, times the mesh turned
 * by the angle (c, s) at z = -5; column-major. */
static void ls_mvp(float c, float s, float m[16])
{
	const float py = 1.7320508f, px = py * (float)LS_H / (float)LS_W;
	const float pz = -1025.0f / 1023.0f, pw = -2048.0f / 1023.0f;

	memset(m, 0, 16 * sizeof(m[0]));
	m[0] = px * c;
	m[1] = py * s;
	m[4] = -px * s;
	m[5] = py * c;
	m[10] = pz;
	m[11] = -1.0f;
	m[14] = -5.0f * pz + pw;
	m[15] = 5.0f;
}

/* Compare the two targets whole; *drawn gets frame 1's pixels that are not
 * the clear colour. */
static uint32_t ls_compare(const GLuint fbo[2], uint32_t *drawn)
{
	uint32_t *first = o8_band, *last = o8_band + LS_W * LS_ROWS, bad = 0;

	*drawn = 0;
	glPixelStorei(GL_PACK_ALIGNMENT, 4);
	for (uint32_t y = 0; y < LS_H; y += LS_ROWS) {
		/* a read the library withholds leaves the halves different */
		memset(first, 0x00, LS_W * LS_ROWS * 4u);
		memset(last, 0xff, LS_W * LS_ROWS * 4u);
		glBindFramebuffer(GL_FRAMEBUFFER, fbo[0]);
		glReadPixels(0, (GLint)y, LS_W, LS_ROWS, GL_RGBA, GL_UNSIGNED_BYTE, first);
		glBindFramebuffer(GL_FRAMEBUFFER, fbo[1]);
		glReadPixels(0, (GLint)y, LS_W, LS_ROWS, GL_RGBA, GL_UNSIGNED_BYTE, last);
		for (uint32_t i = 0; i < LS_W * LS_ROWS; i++) {
			bad += first[i] != last[i];
			*drawn += first[i] != 0xff000000u;
		}
	}
	return bad;
}

static bool ls_arm(EGLDisplay dpy, EGLSurface pb, const GLuint fbo[2], const struct ls_arm_def *def)
{
	const char *arm = def->name;
	const float dc = 0.9999904807f, ds = 0.0043633093f; /* a quarter of a degree */
	const uint32_t resets0 = ls_resets(), lost0 = yakogl_gpu_work_lost();
	uint32_t resets = 0, lost = 0, n, bad, drawn, t0 = now_ms();
	GLuint prog = link_program(def->vs, ls_fs);
	float c = 1.0f, s = 0.0f, m[16];
	GLint a_pos, u_mvp;
	bool swapped = true, hung;
	char count[24];

	if (!expect_u32("loopstress: program linked", prog ? 1u : 0u, 1u))
		return false;
	glUseProgram(prog);
	u_mvp = glGetUniformLocation(prog, "u_mvp");
	glUniform1i(glGetUniformLocation(prog, "u_passes"), def->passes); /* -1, ignored, in the control */
	a_pos = glGetAttribLocation(prog, "a_pos");
	glVertexAttribPointer((GLuint)a_pos, 3, GL_FLOAT, GL_FALSE, 12, (const void *)0);
	glEnableVertexAttribArray((GLuint)a_pos);

	for (n = 1; n <= LOOPSTRESS_FRAMES && swapped && lost < LOOPSTRESS_MAX_LOST; n++) {
		uint32_t r, l;

		if ((n - 1u) % LS_TURN == 0u || n == LOOPSTRESS_FRAMES) {
			c = 1.0f;
			s = 0.0f;
		}
		ls_mvp(c, s, m);
		glBindFramebuffer(GL_FRAMEBUFFER, fbo[n == 1u ? 0 : 1]);
		glUniformMatrix4fv(u_mvp, 1, GL_FALSE, m);
		glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
		glDrawArrays(GL_TRIANGLES, 0, LS_NV);
		swapped = eglSwapBuffers(dpy, pb);
		if (n == LOOPSTRESS_FRAMES)
			glFinish(); /* the last frame's own end is counted too */
		r = ls_resets() - resets0;
		l = yakogl_gpu_work_lost() - lost0;
		if (r != resets || l != lost) {
			pr_info("gl_test: loopstress: %s: HANG by frame %u: GPU resets %u, lost work %u\n",
				arm, (unsigned)n, (unsigned)r, (unsigned)l);
			swapped = true; /* the swap reported the loss; go on */
		}
		resets = r;
		lost = l;
		if (n % 1000u == 0u)
			pr_info("gl_test: loopstress: %s: frame %u of %u, GPU resets %u, lost work %u, %u ms\n",
				arm, (unsigned)n, (unsigned)LOOPSTRESS_FRAMES, (unsigned)resets, (unsigned)lost,
				(unsigned)(now_ms() - t0));
		{
			const float nc = c * dc - s * ds;

			s = s * dc + c * ds;
			c = nc;
		}
	}
	n--; /* the frames drawn */
	t0 = now_ms() - t0;
	bad = ls_compare(fbo, &drawn);
	resets = ls_resets() - resets0;
	lost = yakogl_gpu_work_lost() - lost0;
	hung = resets || lost;
	if (LS_RESETS_COUNTED)
		snprintf(count, sizeof(count), "%u", (unsigned)resets);
	else
		snprintf(count, sizeof(count), "not counted");
	pr_info("gl_test: loopstress: %s: VERDICT %s: %u frames, GPU resets %s, lost work %u, %u px differ from frame 1 "
		"(%u px drawn), %u ms\n", arm, hung ? "HUNG" : bad || !drawn ? "BAD PICTURE" : "clean", (unsigned)n,
		count, (unsigned)lost, (unsigned)bad, (unsigned)drawn, (unsigned)t0);

	glDisableVertexAttribArray((GLuint)a_pos);
	glUseProgram(0);
	glDeleteProgram(prog);
	return expect_u32("loopstress: GPU resets", resets, 0) & expect_u32("loopstress: lost work", lost, 0) &
	       expect_u32("loopstress: frames drawn", n, LOOPSTRESS_FRAMES) &
	       expect_u32("loopstress: pixels that differ", bad, 0) &
	       expect_u32("loopstress: something drawn", drawn ? 1u : 0u, 1u) &
	       expect_u32("loopstress: GL error", glGetError(), GL_NO_ERROR);
}

static int case_loopstress(void)
{
	static const EGLint cfg_attribs[] = {
		EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_NONE,
	};
	static const EGLint pb_attribs[] = { EGL_WIDTH, TW, EGL_HEIGHT, TH, EGL_NONE };
	static const EGLint ctx_attribs[] = { EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE };
	EGLDisplay dpy = eglGetDisplay(EGL_DEFAULT_DISPLAY);
	GLuint fbo[2] = { 0, 0 }, tex[2] = { 0, 0 }, ds = 0, vbo = 0;
	EGLSurface pb;
	EGLContext ctx;
	EGLConfig cfg;
	EGLint n = 0;
	bool ok = true;

	release_harness_context();
	if (!eglInitialize(dpy, NULL, NULL) || !eglChooseConfig(dpy, cfg_attribs, &cfg, 1, &n) || n != 1)
		return -1;
	pb = eglCreatePbufferSurface(dpy, cfg, pb_attribs);
	ctx = eglCreateContext(dpy, cfg, EGL_NO_CONTEXT, ctx_attribs);
	if (pb == EGL_NO_SURFACE || ctx == EGL_NO_CONTEXT || !eglMakeCurrent(dpy, pb, pb, ctx)) {
		pr_err("gl_test: loopstress: surface/context failed (0x%x)\n", eglGetError());
		eglTerminate(dpy);
		return -1;
	}
	eglSwapInterval(dpy, 0);

	glGenRenderbuffers(1, &ds);
	glBindRenderbuffer(GL_RENDERBUFFER, ds);
	glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, LS_W, LS_H);
	glGenTextures(2, tex);
	glGenFramebuffers(2, fbo);
	for (int i = 0; i < 2; i++) {
		glBindTexture(GL_TEXTURE_2D, tex[i]);
		glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, LS_W, LS_H, 0, GL_RGBA, GL_UNSIGNED_BYTE, NULL);
		glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
		glBindFramebuffer(GL_FRAMEBUFFER, fbo[i]);
		glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex[i], 0);
		glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, ds);
		glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, ds);
		ok &= expect_u32("loopstress: framebuffer complete", glCheckFramebufferStatus(GL_FRAMEBUFFER),
				 GL_FRAMEBUFFER_COMPLETE);
	}
	glBindTexture(GL_TEXTURE_2D, 0);
	glGenBuffers(1, &vbo);
	glBindBuffer(GL_ARRAY_BUFFER, vbo);
	ls_mesh();

	glViewport(0, 0, LS_W, LS_H);
	glEnable(GL_DEPTH_TEST);
	glDepthFunc(GL_LEQUAL);
	glEnable(GL_CULL_FACE);
	glCullFace(GL_BACK);
	glClearColor(0.0f, 0.0f, 0.0f, 1.0f);
	if (ok) {
		for (uint32_t i = 0; i < sizeof(ls_arms) / sizeof(ls_arms[0]); i++) {
			if (!(LOOPSTRESS_ARMS & ls_arms[i].bit))
				continue;
#if LOOPSTRESS_ARMS & LS_ARM_NO_GUARD
			/* for the whole arm: a program may be compiled as late as its first draw */
			gc_debug_set_loop_unguarded(ls_arms[i].unguarded);
#endif
			ok &= ls_arm(dpy, pb, fbo, &ls_arms[i]);
		}
#if LOOPSTRESS_ARMS & LS_ARM_NO_GUARD
		gc_debug_set_loop_unguarded(0);
#endif
	}

	/* the context takes its objects with it; the walk makes the harness's again */
	eglMakeCurrent(dpy, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
	eglTerminate(dpy);
	return ok ? 0 : -1;
}
