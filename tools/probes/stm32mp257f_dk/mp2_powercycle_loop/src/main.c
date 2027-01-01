/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * mp2_powercycle_loop: is the STM32MP257F-DK's lane-z level decided at each
 * GPU power-on or once per SoC boot (issues #7 and #1281; README.md beside
 * this directory)? mp2_bootstate_sweep power-cycles the GPU only in its level
 * steps. This probe does it CONFIG_MP2_POWERCYCLE_LOOP_CYCLES times in one
 * boot.
 *
 * After the boot's own state (a "boot" line, no cycle) and after each cycle
 * (the driver's re-init entry gc_reinit: GPU idle, core reset, SCMI power
 * off, power on at the level the boot set, yd_gc_reset, yd_gc_hw_init, the
 * MMU and the ring) it draws the sweep's three lane-z variants (mul, mad,
 * vary; every pixel of the 64x64 frame, REPEATS frames each) and prints one
 * line. The ring init runs the PPU flop reset first unless the image is built
 * with CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET=n (the board option, default y):
 *
 *   mp2_powercycle_loop: cycle <i> rc <errno> level <none|low|high|other|n/a>
 *     blue <b> exact <e> low <l> high <h> other <o> lane <r>/<g>/<b>/<a>
 *     set <Hz> found <Hz> pd <on|off|other|n/a> flop <on|off>
 *
 * and "boot" in place of "cycle <i>" for the line before the first cycle.
 * `blue` is the blue byte of the mul draw's centre pixel (0x30 exact, 0x3f
 * x1.3125 low, 0x5a x1.875 high); exact/low/high/other count the blue reads of all
 * variants and repeats; lane is, for R, G, B, A, the reads off their want by
 * more than 1 (the alpha lane too). The last lines are
 *
 *   mp2_powercycle_loop: summary cycles <n> ok <n> failed <n> low <n> high <n>
 *     none <n> other <n> flop <on|off>
 *   mp2_powercycle_loop: PASS: <n> cycles   (or FAIL: <step> <err>)
 *
 * mp2_bootstate's sources are shared, not copied, as mp2_bootstate_sweep
 * does: its main.c is compiled in whole, its main() renamed and never called.
 */
#define main mp2_bootstate_main
int mp2_bootstate_main(void);
#include "../../mp2_bootstate/src/main.c"
#undef main

#define SNAME  "mp2_powercycle_loop"
#define REPS   ((uint32_t)CONFIG_MP2_POWERCYCLE_LOOP_REPEATS)
#define CYCLES ((uint32_t)CONFIG_MP2_POWERCYCLE_LOOP_CYCLES)
#define FLOP   (IS_ENABLED(CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET) ? "on" : "off")

/* The sweep's three lane-z variants (u_c = (0.625, 0.375, 0.375, 1)). */
static const char mul_fs_src[] = "#version 100\n"
				 "precision highp float;\n"
				 "uniform vec4 u_c;\n"
				 "void main() { gl_FragColor = vec4(u_c.xyz * 0.5, 1.0); }\n";

static const char mad_fs_src[] =
	"#version 100\n"
	"precision highp float;\n"
	"uniform vec4 u_c, u_d;\n"
	"void main() { gl_FragColor = vec4(u_c.xyz * 0.5 + u_d.xyz, 1.0); }\n";

static const char vary_vs_src[] = "#version 100\n"
				  "attribute vec4 a_pos;\n"
				  "uniform vec4 u_c;\n"
				  "varying vec4 v_c;\n"
				  "void main() { gl_Position = a_pos; v_c = u_c; }\n";

static const char vary_fs_src[] = "#version 100\n"
				  "precision highp float;\n"
				  "varying vec4 v_c;\n"
				  "void main() { gl_FragColor = vec4(v_c.xyz * 0.5, 1.0); }\n";

enum { VAR_MUL, VAR_MAD, VAR_VARY, VAR_N };

static const struct level_ref s_ref[VAR_N] = {
	{ "mul", 0xff303050u, { 0x30, 0x3f, 0x5a }, 1 },
	{ "mad", 0xff404060u, { 0x40, 0x4f, 0x6a }, 1 },
	{ "vary", 0xff303050u, { 0x30, 0x3f, 0x5a }, 1 },
};

static GLuint s_prog[VAR_N];

/* One point's draws: blue classes over all variants, reads off the want per
 * lane, and the mul draw's centre pixel. */
struct tally {
	uint32_t cls[CLS_N];
	uint32_t lane[4];
	uint32_t centre;
};

static int loop_programs(void)
{
	s_prog[VAR_MUL] = program(vs_src, mul_fs_src);
	s_prog[VAR_MAD] = program(vs_src, mad_fs_src);
	s_prog[VAR_VARY] = program(vary_vs_src, vary_fs_src);
	for (int i = 0; i < VAR_N; i++) {
		if (!s_prog[i]) {
			return -EINVAL;
		}
		glUseProgram(s_prog[i]);
		glUniform4f(glGetUniformLocation(s_prog[i], "u_c"), 0.625f, 0.375f, 0.375f, 1.0f);
		glUniform4f(glGetUniformLocation(s_prog[i], "u_d"), 0.0625f, 0.0625f, 0.0625f, 0.0f);
	}
	return glGetError() == GL_NO_ERROR ? 0 : -EIO;
}

static void tally_frame(int v, struct tally *t)
{
	const struct level_ref *r = &s_ref[v];

	for (uint32_t y = 0; y < TH; y++) {
		for (uint32_t x = 0; x < TW; x++) {
			uint32_t px = s_px[y * TW + x];

			t->cls[classify(r, px)]++;
			for (uint32_t l = 0; l < 4u; l++) {
				int d = (int)((px >> (8u * l)) & 0xffu) -
					(int)((r->want >> (8u * l)) & 0xffu);

				if (d < -(int)r->tol || d > (int)r->tol) {
					t->lane[l]++;
				}
			}
		}
	}
	if (v == VAR_MUL) {
		t->centre = s_px[(TH / 2u) * TW + TW / 2u];
	}
}

/* Every variant REPS times into `t`; 0 or -EIO (*step names the draw). */
static int loop_draws(struct tally *t, const char **step)
{
	static const char *const steps[VAR_N] = { "draw-mul", "draw-mad", "draw-vary" };

	memset(t, 0, sizeof(*t));
	for (int v = 0; v < VAR_N; v++) {
		*step = steps[v];
		for (uint32_t i = 0; i < REPS; i++) {
			if (!draw_full(s_prog[v])) {
				return -EIO;
			}
			tally_frame(v, t);
		}
	}
	return 0;
}

/* mp2_bootstate's level_word over one point's counts. */
static const char *tally_level(const struct tally *t)
{
	for (int c = 0; c < CLS_N; c++) {
		s_seen[c] = t->cls[c] != 0u;
	}
	return level_word(true);
}

/* The level the boot's power-on set, which every cycle sets again. */
static uint32_t s_boot_set;

static void point_line(const char *label, uint32_t i, int rc, bool drawn, const struct tally *t,
		       const struct sweep_step *s)
{
	const struct mp2_bootstate *bs = mp2_bootstate_get();
	const char *pd = "n/a";
	char set[12] = "n/a", found[12] = "n/a", blue[8] = "n/a";

	if (s != NULL ? rc == 0 : bs->powered) {
		snprintk(set, sizeof(set), "%u", (unsigned int)(s ? s->up.level : bs->level_set));
		snprintk(found, sizeof(found), "%u",
			 (unsigned int)(s ? s->up.level_before : bs->level_found));
	}
	if (drawn) {
		snprintk(blue, sizeof(blue), "0x%02x", (unsigned int)((t->centre >> 16) & 0xffu));
	}
	if (bs->fw_read && (bs->fw.have & YD_MP2_GPU_FW_PD)) {
		pd = bs->fw.pd_state == 0u ? "on" : bs->fw.pd_state == 0x40000000u ? "off" : "other";
	}
	printk(SNAME ": %s", label);
	if (i != 0u) {
		printk(" %u", (unsigned int)i);
	}
	printk(" rc %d level %s blue %s exact %u low %u high %u other %u lane %u/%u/%u/%u "
	       "set %s found %s pd %s flop %s\n",
	       rc, drawn ? tally_level(t) : "n/a", blue, drawn ? t->cls[CLS_EXACT] : 0u,
	       drawn ? t->cls[CLS_LOW] : 0u, drawn ? t->cls[CLS_HIGH] : 0u,
	       drawn ? t->cls[CLS_OTHER] : 0u, drawn ? t->lane[0] : 0u, drawn ? t->lane[1] : 0u,
	       drawn ? t->lane[2] : 0u, drawn ? t->lane[3] : 0u, set, found, pd, FLOP);
}

static int run_loop(const char **step)
{
	static struct tally t;
	const struct device *gpu = DEVICE_DT_GET_ONE(vivante_gc);
	const struct mp2_bootstate *bs = mp2_bootstate_get();
	uint32_t n_low = 0, n_high = 0, n_none = 0, n_other = 0, n_ok = 0, n_fail = 0;
	int rc;

	printk(SNAME ": build %s, %u cycles, %u repeats, flop %s, lifetime %u ms\n",
	       MP2_BOOTSTATE_BUILD, (unsigned int)CYCLES, (unsigned int)REPS, FLOP,
	       mp2_lifetime_ms());
	*step = "gpu-device";
	if (!device_is_ready(gpu) || !gc_alive(gpu)) {
		return -ENODEV;
	}
	read_identity();
	*step = "gpu-render-init";
	rc = gc_render_init(gpu);
	if (rc) {
		return rc;
	}
	if (!bs->powered) {
		*step = "no-level"; /* the board layer did not power the GPU */
		return -ENODEV;
	}
	s_boot_set = bs->level_set;
	*step = "osal-init";
	rc = g_osal->init(NULL);
	if (rc) {
		return rc;
	}
	*step = "backend-init";
	rc = yakogl_backend_init();
	if (rc) {
		return rc;
	}
	*step = "context";
	if (!gl_context_create(TW, TH) || !gl_default_surface()) {
		return -ENOMEM;
	}
	*step = "compile";
	rc = loop_programs();
	if (rc) {
		return rc;
	}

	/* the boot's own state, before any cycle of ours */
	rc = loop_draws(&t, step);
	point_line("boot", 0, rc, rc == 0, &t, NULL);
	if (rc) {
		return rc;
	}

	for (uint32_t i = 1; i <= CYCLES; i++) {
		struct sweep_step s = { .level = s_boot_set };
		bool drawn = false;

		*step = "reinit";
		rc = gc_reinit(gpu, CONFIG_MP2_BOOTSTATE_WAIT_MS, sweep_cycle, &s);
		if (rc == 0) {
			rc = loop_draws(&t, step);
			drawn = rc == 0;
		}
		point_line("cycle", i, rc, drawn, &t, &s);
		if (rc != 0) {
			n_fail++;
			break; /* a failed cycle leaves the GPU in an unknown state */
		}
		n_ok++;
		switch (tally_level(&t)[0]) {
		case 'l':
			n_low++;
			break;
		case 'h':
			n_high++;
			break;
		case 'n':
			n_none++;
			break;
		default:
			n_other++;
			break;
		}
	}
	printk(SNAME ": summary cycles %u ok %u failed %u low %u high %u none %u other %u flop %s\n",
	       (unsigned int)CYCLES, (unsigned int)n_ok, (unsigned int)n_fail, (unsigned int)n_low,
	       (unsigned int)n_high, (unsigned int)n_none, (unsigned int)n_other, FLOP);
	if (n_fail == 0u) {
		printk(SNAME ": PASS: %u cycles\n", (unsigned int)n_ok);
	}
	return n_fail ? rc : 0;
}

int main(void)
{
	const char *step = "start";
	int rc = run_loop(&step);

	if (rc != 0) {
		printk(SNAME ": FAIL: %s %d\n", step, rc);
	}
	mp2_reset_to_linux(SNAME " done");
}
