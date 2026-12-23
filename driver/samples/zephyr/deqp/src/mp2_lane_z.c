/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The STM32MP257F-DK's lane-z level of this boot, before the first case
 * (CONFIG_DEQP_MP2_LANE_Z_LEVEL; docs/notes/stm32mp257f-dk-lane-z.md
 * sections 5 and 6). Each GPU power-on lands in one of two lane-z gains,
 * low (x1.3125) or high (x1.875), on one fixed half of the pixels, and each
 * dEQP shard is its own boot: a shard's Fail is read against its boot's
 * level, so the console names it.
 *
 * The draw and the classifier are mp2_bootstate's (lanez_level.c, included
 * here as mp2_bootstate_sweep includes that probe's main.c): the scaled texel
 * frame, texture2D(s, uv) * u_colorScale + u_colorBias of a 2x2 RGBA8
 * texture of 128s with scale 1 and bias 0 (dEQP's TextureRenderer form),
 * every pixel of a 64x64 EGL pbuffer, each pixel's blue 128 / 168 / 240
 * (+-2) read as exact / low / high. The EGL display is initialised for the
 * draw and terminated after it; dEQP initialises it again for its cases.
 *
 * Console:
 *   deqp: lane-z level=<exact|low|high|other|n/a> texel=0x<centre pixel>
 *     even=<e>/<l>/<h>/<o> odd=<e>/<l>/<h>/<o> alpha=<none|excess|short>
 * <e>/<l>/<h>/<o> counts the frame's exact, low, high and other blues in the
 * even and the odd 2-pixel column pairs (2048 pixels each). The level is
 * mp2_bootstate's verdict word over the frame, its "none" printed as
 * "exact"; alpha is mp2_bootstate's alpha word of the centre pixel
 * (docs/notes/stm32mp257f-dk-lane-z.md), last on the line; n/a when the frame was not drawn, with "step=<step> rc=<rc>".
 * The ST row splits fragment mul/mad z and w by default (section 6.8), which
 * hides the fault, so the level program is compiled with the lane-z knob in
 * mode 2 (no split; the mode before it is restored right after the compile)
 * under CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT. Without it nothing is drawn and
 * the line is "level=n/a step=unsplit-off rc=0": the level cannot be read.
 * Then the knob mode the cases run under (CONFIG_DEQP_MP2_LANE_Z_MODE):
 *   deqp: lane-z mode=0
 * or, for a mode other than 0, set through gc_debug_set_lane_z_literals
 * after the level was read, the previous mode and the same frame drawn again
 * under the mode (its program compiled anew):
 *   deqp: lane-z mode=<n> was=<p> level=<..> texel=0x.. even=.. odd=..
 */
#include <errno.h>
#include <zephyr/kernel.h>
#include <zephyr/sys/printk.h>
#include <EGL/egl.h>
#include <GLES2/gl2.h>

#define LANEZ_TAG "deqp: lane-z"
#include "../../../../../tools/probes/stm32mp257f_dk/mp2_bootstate/src/lanez_level.c"

#ifdef CONFIG_DEQP_MP2_LANE_Z_KNOB
#define LANE_Z_MODE CONFIG_DEQP_MP2_LANE_Z_MODE
/* the library's test knob (CONFIG_YAKOGL_TEST_KNOBS, src/core/gpu/vivante/knobs_lane_z.rs) */
int gc_debug_set_lane_z_literals(int mode);
#endif

#ifdef CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT
/* The same knob, for the level draw's own compile (see deqp_mp2_lane_z). */
int gc_debug_set_lane_z_literals(int mode);
/* knobs_lane_z.rs mode 2: float literals in the constant file, and none of
 * the profile's own fragment mul/mad z/w split (the ST row splits by
 * default, which hides the fault the level reads). */
#define LANE_Z_LEVEL_MODE 2
#endif

void deqp_mp2_lane_z(void);

/* The alpha byte of the centre pixel against the want's, as mp2_bootstate's
 * alpha_word (its main.c) words it: none within the tolerance, excess above,
 * short below. */
static const char *lane_z_alpha_word(uint32_t px)
{
	int d = (int)(px >> 24) - (int)(texel_scaled.want >> 24);

	if (d >= -(int)texel_scaled.tol && d <= (int)texel_scaled.tol) {
		return "none";
	}
	return d > 0 ? "excess" : "short";
}

/* One reading of the scaled texel frame drawn with `p`: the counts by
 * column-pair parity and the centre pixel into `line`, the word returned
 * (NULL when the frame was not drawn). */
static const char *lane_z_read(GLuint p, char *line, size_t size)
{
	uint32_t n[2][CLS_N] = { { 0 } };
	const char *w;

	memset(s_seen, 0, sizeof(s_seen));
	if (!draw_full(p)) {
		return NULL;
	}
	for (uint32_t y = 0; y < TH; y++) {
		for (uint32_t x = 0; x < TW; x++) {
			enum cls c = classify(&texel_scaled, s_px[y * TW + x]);

			n[(x / 2u) & 1u][c]++;
			s_seen[c] = true;
		}
	}
	snprintk(line, size, "texel=0x%08x even=%u/%u/%u/%u odd=%u/%u/%u/%u alpha=%s",
		 s_px[(TH / 2u) * TW + TW / 2u], n[0][0], n[0][1], n[0][2], n[0][3], n[1][0],
		 n[1][1], n[1][2], n[1][3], lane_z_alpha_word(s_px[(TH / 2u) * TW + TW / 2u]));
	w = level_word(true);
	return strcmp(w, "none") == 0 ? "exact" : w;
}

void deqp_mp2_lane_z(void)
{
	static const EGLint cfg_attribs[] = {
		EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT,
		EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8, EGL_NONE,
	};
	static const EGLint pb_attribs[] = { EGL_WIDTH, TW, EGL_HEIGHT, TH, EGL_NONE };
	static const EGLint ctx_attribs[] = { EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE };
	EGLDisplay dpy = eglGetDisplay(EGL_DEFAULT_DISPLAY);
	EGLSurface pb = EGL_NO_SURFACE;
	EGLContext ctx = EGL_NO_CONTEXT;
	EGLConfig cfg;
	EGLint n = 0;
	GLuint p = 0, tex = 0;
	const char *step = "egl-initialize", *w = NULL;
	char line[96];
	int rc = 0;

#ifndef CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT
	/* Without the unsplit level draw the frame would be compiled with the
	 * ST row's default z/w split, which hides the fault, and read "exact"
	 * on every boot: say the level cannot be read instead. */
	dpy = EGL_NO_DISPLAY;
	step = "unsplit-off";
	goto out;
#endif
	if (!eglInitialize(dpy, NULL, NULL)) {
		rc = eglGetError();
		goto out;
	}
	step = "egl-config";
	if (!eglChooseConfig(dpy, cfg_attribs, &cfg, 1, &n) || n != 1) {
		rc = eglGetError();
		goto out;
	}
	step = "egl-pbuffer";
	pb = eglCreatePbufferSurface(dpy, cfg, pb_attribs);
	ctx = eglCreateContext(dpy, cfg, EGL_NO_CONTEXT, ctx_attribs);
	if (pb == EGL_NO_SURFACE || ctx == EGL_NO_CONTEXT || !eglMakeCurrent(dpy, pb, pb, ctx)) {
		rc = eglGetError();
		goto out;
	}
	step = "compile";
#ifdef CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT
	/* the level program compiles with the split off; the mode before it is
	 * back before anything else compiles (the cases run on the default) */
	int prev = gc_debug_set_lane_z_literals(LANE_Z_LEVEL_MODE);

	p = program(tex_vs_src, tex_scaled_fs_src);
	gc_debug_set_lane_z_literals(prev);
#else
	p = program(tex_vs_src, tex_scaled_fs_src);
#endif
	if (!p) {
		rc = -EINVAL;
		goto out;
	}
	step = "texture";
	texel_texture(&tex);
	rc = (int)glGetError();
	if (rc != GL_NO_ERROR) {
		goto out;
	}
	texel_scaled_uniforms(p);
	step = "draw";
	w = lane_z_read(p, line, sizeof(line));
	if (!w) {
		rc = -EIO;
	}
out:
	if (w) {
		printk("deqp: lane-z level=%s %s\n", w, line);
	} else {
		printk("deqp: lane-z level=n/a step=%s rc=%d\n", step, rc);
	}
#ifdef CONFIG_DEQP_MP2_LANE_Z_KNOB
	/* the mode for every case from here on; the frame again under it, when
	 * the level frame was drawn */
	int was = gc_debug_set_lane_z_literals(LANE_Z_MODE);

	if (w) {
		GLuint pm = program(tex_vs_src, tex_scaled_fs_src);
		const char *wm = NULL;

		if (pm) {
			texel_scaled_uniforms(pm);
			wm = lane_z_read(pm, line, sizeof(line));
		}
		if (wm) {
			printk("deqp: lane-z mode=%d was=%d level=%s %s\n", LANE_Z_MODE, was, wm, line);
		} else {
			printk("deqp: lane-z mode=%d was=%d level=n/a step=draw-under-mode\n", LANE_Z_MODE,
			       was);
		}
	} else {
		printk("deqp: lane-z mode=%d was=%d\n", LANE_Z_MODE, was);
	}
#else
	printk("deqp: lane-z mode=0\n");
#endif
	if (dpy != EGL_NO_DISPLAY) {
		eglMakeCurrent(dpy, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
		if (ctx != EGL_NO_CONTEXT) {
			eglDestroyContext(dpy, ctx);
		}
		if (pb != EGL_NO_SURFACE) {
			eglDestroySurface(dpy, pb);
		}
		eglTerminate(dpy);
	}
}
