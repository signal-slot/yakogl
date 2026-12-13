/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * mp2_bootstate_sweep: the STM32MP257F-DK's lane-z level at each GPU state
 * the probe can set within one boot (issues #7 and #1281; README.md beside
 * this directory). mp2_bootstate reads the level once per boot; the level
 * differs between boots. This probe steps one boot through:
 *
 *   step 0  boot       the state the boot left (the board layer's power-on);
 *   step 1  rcc-reset  the core reset again through RCC_GPUCFGR bit 0 alone
 *                      (yd_mp2_gpu_reset_idle), the power domain and the
 *                      level left as they are;
 *   step 2  rcc-gate   the RCC's GPU kernel clock gate (RCC_GPUCFGR bit 1)
 *                      off and on with the reset held, then the reset pulsed;
 *   step 3  mcg=<b>    the GC's module clock gating (PM_POWER_CONTROLS bit
 *                      0) flipped from what yd_gc_hw_init left;
 *   step 4  mcg=<b>    and set back;
 *   step 5.. level:<kHz>  every SCMI performance level DESCRIBE_LEVELS lists
 *                      for the GPU's domain, then the level the boot set
 *                      (the board ends where it started), each through a
 *                      power cycle (yd_mp2_gpu_power_off, the level set while
 *                      the supply is off, yd_mp2_gpu_power_on_level).
 *
 * Steps 1, 2 and 5.. go through the driver's re-init entry gc_reinit
 * (CONFIG_YAKOGL_STM32MP2_BOOTSTATE_SWEEP, gpu_vivante_gc_rust.c): the GPU
 * idle, its interrupt masked, the core reset, the step's own cycle, then
 * yd_gc_reset, yd_gc_hw_init, the MMU and the ring again. Steps 3 and 4 write
 * the one register between draws, with the GPU idle.
 *
 * At each step the probe reads what mp2_bootstate reads (the controls, the
 * GPU clock both ways, the register window as the hw-init point again, the
 * RCC's gate word) and draws the lane-z level draw in three variants, every
 * pixel of the 64x64 frame, CONFIG_MP2_BOOTSTATE_SWEEP_REPEATS times each:
 *
 *   mul   gl_FragColor = vec4(u_c.xyz * 0.5, 1.0)          want 0xff303050
 *   mad   gl_FragColor = vec4(u_c.xyz * 0.5 + u_d.xyz, 1.0) want 0xff404060
 *   vary  the same mul of a varying the vertex shader copies from u_c
 *
 * with u_c = (0.625, 0.375, 0.375, 1), u_d = (0.0625, 0.0625, 0.0625, 0): the
 * literal 0.5 in lane z is what the DK reads as 0.65625 (x1.3125) or 0.9375
 * (x1.875). Then one line per step, in mp2_bootstate's verdict format with a
 * step field ahead and the counts behind:
 *
 *   bootstate: step=<n> action=<a> rc=<errno> level=<none|low|high|other|n/a>
 *     found=<kHz> set=<kHz> clk=<MHz> vgpu=<mV> pd_before=<..> regs=<hash>
 *     counter=<MHz> gpucfgr=<hex> pwrctl=<hex> fscale=<n> reps=<n>
 *     mul.even=<e>/<l>/<h>/<o> mul.odd=.. mad.even=.. mad.odd=.. vary.even=..
 *     vary.odd=.. lane.even=<r>/<g>/<b>/<a> lane.odd=..
 *
 * <e>/<l>/<h>/<o>: the blue reads exact / x1.3125 / x1.875 / other (+-1),
 * summed over the repeats, in the even and the odd 2-pixel column pairs;
 * lane.*: for each of R, G, B, A, the reads of every variant and repeat off
 * the variant's want by more than 1. The last lines are
 * "mp2_bootstate_sweep: PASS: <n> steps" or "mp2_bootstate_sweep: FAIL:
 * <step> <err>", and the layer's end line through mp2_reset_to_linux.
 * verdicts.py reads them back.
 *
 * mp2_bootstate's sources are shared, not copied: its main.c is compiled in
 * here whole, its main() renamed and never called, so its readers, its GL
 * helpers and its sweep's power cycle are the ones used below and its own
 * image is unchanged.
 */
#define main mp2_bootstate_main
int mp2_bootstate_main(void);
#include "../../mp2_bootstate/src/main.c"
#undef main

#define SNAME "mp2_bootstate_sweep"
#define REPS  ((uint32_t)CONFIG_MP2_BOOTSTATE_SWEEP_REPEATS)

/* The RCC gate (RCC_GPUCFGR bit 1) and reset (bit 0), as read_rcc names them. */
#define GPUCFGR_RESET BIT(0)
#define GPUCFGR_GATE  BIT(1)
/* VIVS_PM_POWER_CONTROLS_ENABLE_MODULE_CLOCK_GATING (regs.rs) */
#define PWRCTL_MCG BIT(0)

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

/* The variants: blue 0.1875 (mul, vary) and 0.25 (mad) at each level. */
static const struct level_ref s_ref[VAR_N] = {
	{ "mul", 0xff303050u, { 0x30, 0x3f, 0x5a }, 1 },
	{ "mad", 0xff404060u, { 0x40, 0x4f, 0x6a }, 1 },
	{ "vary", 0xff303050u, { 0x30, 0x3f, 0x5a }, 1 },
};

static GLuint s_prog[VAR_N];

/* One step's draws: blue classes per variant and column parity, and the
 * reads off their want per lane and column parity. */
struct tally {
	uint32_t cls[VAR_N][2][CLS_N];
	uint32_t lane[2][4];
};

/* The state the steps carry: the level the GPU runs at as far as the probe
 * set or found it. */
static uint32_t s_cur_found, s_cur_set;
static bool s_cur_known;

static int sweep_programs(void)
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

/* The frame in s_px into `t` for variant `v`. */
static void tally_frame(int v, struct tally *t)
{
	const struct level_ref *r = &s_ref[v];

	for (uint32_t y = 0; y < TH; y++) {
		for (uint32_t x = 0; x < TW; x++) {
			uint32_t px = s_px[y * TW + x], k = (x / 2u) & 1u;

			t->cls[v][k][classify(r, px)]++;
			for (uint32_t l = 0; l < 4u; l++) {
				int d = (int)((px >> (8u * l)) & 0xffu) -
					(int)((r->want >> (8u * l)) & 0xffu);

				if (d < -(int)r->tol || d > (int)r->tol) {
					t->lane[k][l]++;
				}
			}
		}
	}
}

/* Every variant REPS times into `t`; 0 or -EIO (*step names the draw). */
static int sweep_draws(struct tally *t, const char **step)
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

/* mp2_bootstate's level_word over one step's counts; the boot-wide s_seen
 * is not this probe's, so it is borrowed and cleared. */
static const char *tally_level(const struct tally *t)
{
	memset(s_seen, 0, sizeof(s_seen));
	for (int v = 0; v < VAR_N; v++) {
		for (int k = 0; k < 2; k++) {
			for (int c = 0; c < CLS_N; c++) {
				if (t->cls[v][k][c] != 0u) {
					s_seen[c] = true;
				}
			}
		}
	}
	return level_word(true);
}

/* "n/a" or the number. */
static void num(char *buf, size_t len, bool have, uint32_t v)
{
	if (have) {
		snprintk(buf, len, "%u", (unsigned int)v);
	} else {
		snprintk(buf, len, "n/a");
	}
}

/* The step's readings, its draws when `drawn`, and its one line. */
static void step_line(uint32_t n, const char *action, int rc, bool drawn, const struct tally *t,
		      int clock_rc, uint32_t khz, int counter_rc, uint32_t counter_khz)
{
	const struct mp2_bootstate *bs = mp2_bootstate_get();
	const struct mp2_bootstate_point *hw = &bs->point[MP2_BOOTSTATE_HW_INIT];
	struct yd_mp2_gpu g = sweep_gpu(0); /* the RCC mapped once */
	char found[12], set[12], clk[12], counter[12], vgpu[12] = "n/a", regs[12] = "n/a";
	char cnt[VAR_N][2][48], lane[2][48];
	const char *pd = "n/a";
	uint32_t pwrctl = 0, cc = 0;
	bool alive = rc == 0;

	num(found, sizeof(found), s_cur_known, s_cur_found);
	num(set, sizeof(set), s_cur_known, s_cur_set);
	num(clk, sizeof(clk), alive && clock_rc == 0, khz / 1000u);
	num(counter, sizeof(counter), alive && counter_rc == 0, counter_khz / 1000u);
	if (bs->fw_read && (bs->fw.have & YD_MP2_GPU_FW_VGPU)) {
		snprintk(vgpu, sizeof(vgpu), "%d", (int)(bs->fw.vgpu_uv / 1000));
	}
	if (bs->fw_read && (bs->fw.have & YD_MP2_GPU_FW_PD)) {
		pd = bs->fw.pd_state == 0u ? "on" : bs->fw.pd_state == 0x40000000u ? "off" : "other";
	}
	if (alive && hw->read) {
		snprintk(regs, sizeof(regs), "%08x", (unsigned int)hw->hash);
	}
	if (alive) {
		pwrctl = gpu_rd(PM_POWER_CONTROLS);
		cc = gpu_rd(HI_CLOCK_CONTROL);
	}
	for (int v = 0; v < VAR_N; v++) {
		for (int k = 0; k < 2; k++) {
			if (drawn) {
				snprintk(cnt[v][k], sizeof(cnt[v][k]), "%u/%u/%u/%u",
					 t->cls[v][k][0], t->cls[v][k][1], t->cls[v][k][2],
					 t->cls[v][k][3]);
			} else {
				snprintk(cnt[v][k], sizeof(cnt[v][k]), "n/a");
			}
		}
	}
	for (int k = 0; k < 2; k++) {
		if (drawn) {
			snprintk(lane[k], sizeof(lane[k]), "%u/%u/%u/%u", t->lane[k][0],
				 t->lane[k][1], t->lane[k][2], t->lane[k][3]);
		} else {
			snprintk(lane[k], sizeof(lane[k]), "n/a");
		}
	}
	printk("bootstate: step=%u action=%s rc=%d level=%s found=%s set=%s clk=%s vgpu=%s "
	       "pd_before=%s regs=%s counter=%s gpucfgr=0x%08x pwrctl=",
	       (unsigned int)n, action, rc, drawn ? tally_level(t) : "n/a", found, set, clk, vgpu,
	       pd, regs, counter, sys_read32(g.rcc_base + RCC_GPUCFGR));
	if (alive) {
		printk("0x%08x fscale=%u", pwrctl, (unsigned int)((cc >> 2) & 0x7fu));
	} else {
		printk("n/a fscale=n/a");
	}
	printk(" reps=%u mul.even=%s mul.odd=%s mad.even=%s mad.odd=%s vary.even=%s vary.odd=%s "
	       "lane.even=%s lane.odd=%s\n",
	       (unsigned int)REPS, cnt[VAR_MUL][0], cnt[VAR_MUL][1], cnt[VAR_MAD][0],
	       cnt[VAR_MAD][1], cnt[VAR_VARY][0], cnt[VAR_VARY][1], lane[0], lane[1]);
}

/* ---- the steps' actions ------------------------------------------------------ */

/* gc_reinit's cycle for rcc-reset: the RCC reset pulsed and the core idle,
 * the power domain and the level untouched. */
static int reset_cycle(mm_reg_t regs, void *ctx)
{
	struct yd_mp2_gpu g = sweep_gpu(regs);
	struct yd_mp2_gpu_reset r = { 0 };
	int rc;

	ARG_UNUSED(ctx);
	rc = yd_mp2_gpu_reset_idle(&g, &r);
	printk("bootstate: step rcc reset held 0x%08x released 0x%08x idle 0x%08x reads %u rc %d "
	       "err kind %u step %u a 0x%x b 0x%x\n",
	       (unsigned int)r.rcc_held, (unsigned int)r.rcc, (unsigned int)r.idle,
	       (unsigned int)r.idle_reads, rc, (unsigned int)r.err.kind, (unsigned int)r.err.step,
	       (unsigned int)r.err.a, (unsigned int)r.err.b);
	return rc;
}

/* gc_reinit's cycle for rcc-gate: the reset held, the kernel clock gate
 * off for 10 us and on again, then reset_cycle. */
static int gate_cycle(mm_reg_t regs, void *ctx)
{
	struct yd_mp2_gpu g = sweep_gpu(regs);
	uint32_t v = sys_read32(g.rcc_base + RCC_GPUCFGR), off;

	sys_write32(v | GPUCFGR_RESET, g.rcc_base + RCC_GPUCFGR);
	sys_write32((v | GPUCFGR_RESET) & ~GPUCFGR_GATE, g.rcc_base + RCC_GPUCFGR);
	off = sys_read32(g.rcc_base + RCC_GPUCFGR);
	k_busy_wait(10);
	sys_write32(v | GPUCFGR_RESET | GPUCFGR_GATE, g.rcc_base + RCC_GPUCFGR);
	printk("bootstate: step rcc gate found 0x%08x off 0x%08x on 0x%08x\n", (unsigned int)v,
	       (unsigned int)off, (unsigned int)sys_read32(g.rcc_base + RCC_GPUCFGR));
	if (off & GPUCFGR_GATE) {
		return -EIO; /* the gate did not go off: the RCC refused the write */
	}
	return reset_cycle(regs, ctx);
}

/* One step: the action, then the readings, the draws and the line. */
static int run_step(const struct device *gpu, uint32_t n, const char *action,
		    int (*cycle)(mm_reg_t regs, void *ctx), void *ctx, int32_t mcg,
		    const char **step)
{
	static struct tally t;
	uint32_t khz = 0, counter_khz = 0;
	int clock_rc = -ENODEV, counter_rc = -ENODEV, rc = 0;
	bool drawn = false;

	printk("bootstate: step %u %s: begin\n", (unsigned int)n, action);
	if (cycle != NULL) {
		*step = "reinit";
		rc = gc_reinit(gpu, CONFIG_MP2_BOOTSTATE_WAIT_MS, cycle, ctx);
		if (cycle == sweep_cycle) {
			const struct sweep_step *s = ctx;

			/* what the power-on read back, or unknown when it did not run */
			s_cur_known = rc == 0;
			s_cur_found = s->up.level_before;
			s_cur_set = s->up.level;
		}
	} else if (mcg >= 0) {
		uint32_t p = gpu_rd(PM_POWER_CONTROLS);

		p = mcg ? (p | PWRCTL_MCG) : (p & ~PWRCTL_MCG);
		sys_write32(p, gpu_regs() + PM_POWER_CONTROLS);
		(void)gpu_rd(PM_POWER_CONTROLS);
	}
	if (rc == 0) {
		read_controls();
		mp2_bootstate_regs(MP2_BOOTSTATE_HW_INIT); /* the window again, as hw-init */
		/* the clocks are readings, not steps: n/a goes on */
		clock_rc = measure_clock(&khz);
		counter_rc = counter_clock(&counter_khz);
		rc = sweep_draws(&t, step);
		drawn = rc == 0;
	}
	step_line(n, action, rc, drawn, &t, clock_rc, khz, counter_rc, counter_khz);
	return rc;
}

static int run_sweep(const char **step)
{
	const struct device *gpu = DEVICE_DT_GET_ONE(vivante_gc);
	const struct mp2_bootstate *bs = mp2_bootstate_get();
	struct yd_mp2_gpu g = sweep_gpu(0);
	struct yd_mp2_gpu_err err = { 0 };
	uint32_t levels[SWEEP_MAX_LEVELS + 1u], nlev = 0, n = 0, pwr;
	char action[24];
	int rc;

	printk(SNAME ": build %s, %u WAITs, %u repeats, lifetime %u ms\n", MP2_BOOTSTATE_BUILD,
	       (unsigned int)CONFIG_MP2_BOOTSTATE_CLOCK_WAITS, (unsigned int)REPS,
	       mp2_lifetime_ms());
	if (IS_ENABLED(CONFIG_MP2_BOOTSTATE_RCC)) {
		read_rcc();
	}
	*step = "gpu-device";
	if (!device_is_ready(gpu) || !gc_alive(gpu)) {
		return -ENODEV;
	}
	read_identity();
	*step = "gpu-render-init";
	rc = gc_render_init(gpu); /* the board layer's "regs hw-init" reading */
	if (rc) {
		return rc;
	}
	s_cur_known = bs->powered;
	s_cur_found = bs->level_found;
	s_cur_set = bs->level_set;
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
	rc = sweep_programs();
	if (rc) {
		return rc;
	}
	/* the levels: read-only SCMI; none listed leaves the level steps out */
	*step = "levels";
	rc = yd_mp2_gpu_levels(&g, levels, SWEEP_MAX_LEVELS, &nlev, &err);
	if (rc != 0) {
		printk("bootstate: step levels rc %d err kind %u step %u a 0x%x b 0x%x\n", rc,
		       (unsigned int)err.kind, (unsigned int)err.step, (unsigned int)err.a,
		       (unsigned int)err.b);
		nlev = 0;
	}
	if (nlev != 0u && bs->powered) {
		levels[nlev++] = bs->level_set; /* back to the boot's level */
	} else {
		nlev = 0;
	}
	printk("bootstate: step plan %u levels%s\n", (unsigned int)nlev,
	       nlev ? ", the boot's last" : " (none listed or no level set: no level step)");

	rc = run_step(gpu, n++, "boot", NULL, NULL, -1, step);
	if (rc == 0) {
		rc = run_step(gpu, n++, "rcc-reset", reset_cycle, NULL, -1, step);
	}
	if (rc == 0) {
		rc = run_step(gpu, n++, "rcc-gate", gate_cycle, NULL, -1, step);
	}
	if (rc == 0) {
		pwr = gpu_rd(PM_POWER_CONTROLS) & PWRCTL_MCG;
		snprintk(action, sizeof(action), "mcg=%u", pwr ? 0u : 1u);
		rc = run_step(gpu, n++, action, NULL, NULL, pwr ? 0 : 1, step);
		if (rc == 0) {
			snprintk(action, sizeof(action), "mcg=%u", pwr ? 1u : 0u);
			rc = run_step(gpu, n++, action, NULL, NULL, pwr ? 1 : 0, step);
		}
	}
	for (uint32_t i = 0; rc == 0 && i < nlev; i++) {
		struct sweep_step s = { .khz = levels[i] };

		snprintk(action, sizeof(action), "level:%u", (unsigned int)levels[i]);
		rc = run_step(gpu, n++, action, sweep_cycle, &s, -1, step);
	}
	if (rc == 0) {
		printk(SNAME ": PASS: %u steps\n", (unsigned int)n);
	}
	return rc;
}

int main(void)
{
	const char *step = "start";
	int rc = run_sweep(&step);

	if (rc != 0) {
		printk(SNAME ": FAIL: %s %d\n", step, rc);
	}
	mp2_reset_to_linux(SNAME " done");
}
