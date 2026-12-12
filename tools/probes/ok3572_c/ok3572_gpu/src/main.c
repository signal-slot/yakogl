/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * ok3572_gpu: is the Forlinx OK3572-C's GPU the Mali-G310 the tree takes,
 * and does the pinned CSF firmware boot on it (README.md)? The pre-study's
 * B3 and B4 in one image, in the order of the Verdin iMX95's imx95_ident and
 * imx95_fw and the NanoPC-T6's t6_gpu and t6_fw:
 *   1. the SCMI clock's rate as the BL31 holds it (one CLOCK_RATE_GET)
 *   2. the GPU powered and clocked (yd_rk3572_gpu_power_on: PD_GPU, the CRU
 *      gates, SCMI clock 462); a refusal ends the run here
 *   3. the identity registers (yd_rk3572_gpu_ident, reads only) and what
 *      gpu::mali makes of them; a GPU that is not a G310 ends the run here
 *   4. the CSF firmware's boot (yd_rk3572_fw_up: the power-on again, which
 *      finds the GPU on, the soft reset, the L2, AS0 over the firmware's
 *      sections, the load, the MCU's boot, the global configuration and one
 *      PING), printed as the T6's Z3 record
 * then the verdict and the PSCI reset. Every step prints a line before it
 * starts ("... next") and a line with what it found, so a run that hangs or
 * faults is located from the last line on the console. WDT0 is armed by the
 * board glue before any of this and resets the board if the run does not
 * end. No GPU register is read before step 2 has passed.
 *
 * The firmware is fw/mali_csffw_blob.h, made in the build directory from the
 * file MALI_CSFFW names (the board glue's CMake; never committed), each
 * loaded section backed by static storage as t6_fw's, the shared section
 * __nocache.
 */
#include <zephyr/cache.h>
#include <zephyr/kernel.h>
#include <zephyr/arch/arm64/lib_helpers.h> /* read_cntfrq_el0; after kernel.h */
#include <zephyr/kernel/mm.h>
#include <zephyr/linker/section_tags.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/util.h>

#include <ok3572_c.h>
#include <ok3572_c_gpu.h>

#include "fw/mali_csffw_blob.h"

#define P(fmt, ...) printk("ok3572_gpu: " fmt "\n", ##__VA_ARGS__)

/* The GPU_ID the pre-study predicts from the vendor kernel's prints
 * (docs/notes/pre-study-ok3572-c.md, section 4.1: arch 10.12 revision 11,
 * product 4, r1p0), without the status nibble, which no source gives. */
#define GPU_ID_PREDICTED      0xacb41000u
#define GPU_ID_PREDICTED_MASK 0xfffffff0u

/* AS0's tables: nine pages for the firmware's sections, from sixteen. */
#define POOL_PAGES 16
static uint8_t pool[POOL_PAGES * 4096] __aligned(4096);

/* The pinned mali_csffw.bin (arch10.12's file is the bytes of arch10.8's):
 * seven loaded sections, as t6_fw backs them, in the order
 * fw::Image::sections() lists them. */
static uint8_t sec0[64 * 1024] __aligned(4096);
static uint8_t sec1[64 * 1024] __aligned(4096);
static uint8_t sec2[64 * 1024] __aligned(4096);
static uint8_t sec3[128 * 1024] __aligned(4096);
static uint8_t sec4[256 * 1024] __aligned(4096);
static uint8_t sec5[256 * 1024] __aligned(4096);
static __nocache uint8_t shared[64 * 1024] __aligned(4096);

static const struct {
	uint32_t va;
	uint8_t *cpu;
	size_t size;
} sections[] = {
	{ 0x00400000, sec1, sizeof(sec1) }, { 0x00410000, sec2, sizeof(sec2) },
	{ 0x00000000, sec0, sizeof(sec0) }, { 0x00800000, sec3, sizeof(sec3) },
	{ 0x02000000, sec5, sizeof(sec5) }, { 0x01000000, sec4, sizeof(sec4) },
	{ 0x04000000, shared, sizeof(shared) },
};
#define SECTIONS ARRAY_SIZE(sections)

static const char *const step_name[] = {
	[YD_T6_FW_STEP_NONE] = "none",
	[YD_T6_FW_STEP_PARSE] = "the image was refused",
	[YD_T6_FW_STEP_PLACE] = "the backings do not fit the sections",
	[YD_T6_FW_STEP_GPU] = "the power-on, identity, reset or L2 stopped",
	[YD_T6_FW_STEP_MMU] = "AS0 stopped",
	[YD_T6_FW_STEP_BOOT] = "csf::boot refused",
	[YD_T6_FW_STEP_CLEAN] = "a cache clean of the load failed",
	[YD_T6_FW_STEP_VERSION] = "the GLB version is not the image's",
};

static const char *const model_name[] = {
	[YD_RK3572_GPU_MODEL_NONE] = "not a GPU gpu::mali takes",
	[YD_RK3572_GPU_MODEL_G710] = "Mali-G710",
	[YD_RK3572_GPU_MODEL_G510] = "Mali-G510",
	[YD_RK3572_GPU_MODEL_G310] = "Mali-G310",
	[YD_RK3572_GPU_MODEL_G610] = "Mali-G610",
};

static uint32_t s_cleans;

static void delay_us(uint32_t us)
{
	k_busy_wait(us);
}

/* Every cache clean of the load says so: the lines between "firmware boot
 * next" and the Z3 record show how far the load came. */
static int clean(uintptr_t addr, size_t len)
{
	int rc = sys_cache_data_flush_range((void *)addr, len);

	s_cleans++;
	P("fw: cache clean %u: %u bytes, rc %d", s_cleans, (unsigned int)len, rc);
	return rc;
}

static void on_handover(const struct yd_t6_gpu_up *h)
{
	ARG_UNUSED(h);
	P("fw: the GPU is powered and clocked; GPU_ID, the soft reset and the L2 next");
}

static unsigned long long u64_of(const uint32_t w[2])
{
	return (unsigned long long)w[1] << 32 | w[0];
}

static void ident_lines(const struct yd_rk3572_gpu_ident *i)
{
	uint32_t id = i->gpu_id;

	P("GPU_ID = 0x%08x (arch %u.%u rev %u, product %u, r%up%u, status %u)", id, id >> 28,
	  (id >> 24) & 0xf, (id >> 20) & 0xf, (id >> 16) & 0xf, (id >> 12) & 0xf, (id >> 4) & 0xff,
	  id & 0xf);
	P("GPU_ID against the pre-study's 0x%08x (status nibble open): %s",
	  GPU_ID_PREDICTED, (id & GPU_ID_PREDICTED_MASK) == GPU_ID_PREDICTED ? "as predicted" :
									       "DIFFERENT");
	P("CORE_FEATURES = 0x%08x", i->core_features);
	P("SHADER_PRESENT = 0x%016llx", u64_of(i->shader_present));
	P("L2_FEATURES = 0x%08x", i->l2_features);
	P("TILER_FEATURES = 0x%08x", i->tiler_features);
	P("MMU_FEATURES = 0x%08x", i->mmu_features);
	P("COHERENCY_FEATURES = 0x%08x", i->coherency_features);
	P("MEM_FEATURES = 0x%08x", i->mem_features);
	P("AS_PRESENT = 0x%08x", i->as_present);
	P("CSF_ID = 0x%08x", i->csf_id);
	P("TILER_PRESENT = 0x%016llx", u64_of(i->tiler_present));
	P("L2_PRESENT = 0x%016llx", u64_of(i->l2_present));
	P("GPU_STATUS = 0x%08x", i->gpu_status);
	P("MCU_STATUS = 0x%08x", i->mcu_status);
	P("model = %s (gpu::mali::identify)",
	  i->model < ARRAY_SIZE(model_name) ? model_name[i->model] : "unknown");
	P("variant = %u (CORE_FEATURES & 0xff, the back end's model row)", i->variant);
	P("firmware directory = arch%u.%u; page tables for MMU_FEATURES: %s", i->fw_arch[0],
	  i->fw_arch[1], i->mmu_served ? "served" : "NOT served");
}

/* The Z3 record, the lines t6_fw prints at this stage. */
static void z3_record(const struct yd_t6_fw_up *o)
{
	P("Z3: image version 0x%08x, %u sections loaded, %u protected skipped, %u table pages, "
	  "%u flushes",
	  o->image_version, o->sections, o->protected_skipped, o->tables_used, o->flushed);
	P("Z3: GPU_ID 0x%08x SHADER_PRESENT 0x%08x%08x MMU_FEATURES 0x%08x shared PA 0x%08x%08x "
	  "clean rc %d",
	  o->gpu_id, o->shader_present[1], o->shader_present[0], o->mmu_features, o->shared_pa[1],
	  o->shared_pa[0], o->clean_rc);
	P("Z3: MCU_STATUS %u before, %u after, booted in %u us, JOB_INT_RAWSTAT 0x%08x",
	  o->mcu_status_before, o->mcu_status, o->boot_waited_us, o->job_raw);
	P("Z3: GLB version %u.%u.%u (0x%08x), features 0x%08x, instr 0x%08x, %u groups stride "
	  "0x%x",
	  (o->version >> 24) & 0xff, (o->version >> 16) & 0xff, o->version & 0xffff, o->version,
	  o->features, o->instr_features, o->group_num, o->group_stride);
	P("Z3: GLB input 0x%08x output 0x%08x, CSG0 in 0x%08x out 0x%08x %u streams stride 0x%x, "
	  "CS0 in 0x%08x out 0x%08x features 0x%08x",
	  o->glb_input, o->glb_output, o->csg0[0], o->csg0[1], o->csg0[2], o->csg0[3], o->cs0[0],
	  o->cs0[1], o->cs0[2]);
	P("Z3: CORE_EN 0x%08x%08x, poweroff 0x%08x progress 0x%08x idle 0x%08x, ack_irq_mask "
	  "0x%08x",
	  o->core_en_mask[1], o->core_en_mask[0], o->poweroff_timer, o->progress_timer,
	  o->idle_timer, o->ack_irq_mask);
	P("Z3: init req 0x%08x acked 0x%08x in %u us, PING %s in %u us, GLB req 0x%08x ack 0x%08x",
	  o->init_req, o->acked, o->init_ack_us, o->ping_acked ? "acked" : "NOT acked",
	  o->ping_ack_us, o->glb_req, o->glb_ack);
}

static FUNC_NORETURN void end(void)
{
	ok3572_c_reset("ok3572_gpu done");
}

int main(void)
{
	static struct yd_t6_gpu_up z1; /* hundreds of bytes: not on main()'s stack */
	static struct yd_rk3572_gpu_power power;
	struct yd_t6_fw_backing backings[SECTIONS];
	struct yd_rk3572_gpu_ident ident = { 0 };
	struct yd_t6_fw_up o = { 0 };
	struct yd_rk3572_bases b;
	uint32_t timer_hz = (uint32_t)read_cntfrq_el0();
	uint32_t hz[2] = { 0, 0 };
	mm_reg_t gpu;
	int64_t t0;
	int rc;

	P("build %s", OK3572_GPU_BUILD);
	P("WDT0 period %u ms, fed until %u ms of uptime", ok3572_c_watchdog_period_ms(),
	  ok3572_c_watchdog_deadline_ms());
	P("firmware image %u bytes, %u loaded sections, sha256 %s (mkmalifw.sh's), timer %u Hz",
	  (unsigned int)MALI_CSFFW_SIZE, (unsigned int)SECTIONS, MALI_CSFFW_SHA256, timer_hz);

	P("map next: CRU, PMU, SYS_GRF, the GPU's QoS page, the SCMI channel, the GPU");
	ok3572_c_gpu_map(&b, &gpu);
	P("mapped");

	/* 1: the BL31's rate, nothing set */
	P("SCMI clock rate next: one CLOCK_RATE_GET of clock %u over SMC 0x%08x",
	  YD_RK3572_SCMI_CLK_GPU, YD_RK3572_SCMI_SMC_ID);
	rc = yd_rk3572_gpu_clock_rate(&b, ok3572_c_smc, hz, &power);
	if (rc == 0) {
		P("SCMI clock %u at hand-over = %llu Hz", YD_RK3572_SCMI_CLK_GPU, u64_of(hz));
	} else {
		P("SCMI clock %u at hand-over: rc %d, refusal %u, message 0x%x, SCMI status %d, "
		  "detail 0x%08x%08x, SMC x0 0x%08x%08x",
		  YD_RK3572_SCMI_CLK_GPU, rc, power.refusal, power.message, power.status,
		  power.detail[1], power.detail[0], power.smc_x0[1], power.smc_x0[0]);
	}

	/* 2: the power-on */
	P("power on next");
	rc = yd_rk3572_gpu_power_on(&b, ok3572_c_smc, delay_us, ok3572_c_gpu_step, &power);
	P("power on rc %d", rc);
	ok3572_c_gpu_power_lines(&power);
	if (rc != 0) {
		P("FAIL the GPU's power-on stopped (rc %d, refusal %u): no GPU register was read",
		  rc, power.refusal);
		end();
	}

	/* 3: the identity */
	P("identity next: the first GPU register read (GPU_ID at 0x%08x)", YD_RK3572_GPU_PHYS);
	rc = yd_rk3572_gpu_ident(gpu, &ident);
	P("identity rc %d", rc);
	ident_lines(&ident);
	if (rc != 0 || ident.model != YD_RK3572_GPU_MODEL_G310) {
		P("FAIL GPU_ID 0x%08x is not a Mali-G310: the firmware was not loaded",
		  ident.gpu_id);
		end();
	}

	/* 4: the firmware's boot */
	for (size_t i = 0; i < SECTIONS; i++) {
		backings[i].pa = k_mem_phys_addr(sections[i].cpu);
		backings[i].cpu = (uintptr_t)sections[i].cpu;
		backings[i].size = sections[i].size;
	}
	P("firmware boot next: the power-on again (the GPU is on), soft reset, L2, AS0, load, "
	  "MCU boot, GLB configuration, PING");
	t0 = k_uptime_get();
	rc = yd_rk3572_fw_up(&b, ok3572_c_smc, ok3572_c_gpu_step, gpu, YD_RK3572_GPU_SIZE,
			     mali_csffw_blob, MALI_CSFFW_SIZE, backings, SECTIONS, pool, POOL_PAGES,
			     k_mem_phys_addr(pool), timer_hz, clean, delay_us, on_handover, &z1,
			     &power, &o);
	P("Z3: rc %d step %u, %lld ms", rc, o.step, (long long)(k_uptime_get() - t0));

	if (rc == -EINVAL) {
		P("FAIL yd_rk3572_fw_up refused its arguments");
	} else if (o.step == YD_T6_FW_STEP_NONE) {
		z3_record(&o);
		P("PASS Mali-G310 variant %u, GPU_ID 0x%08x, GLB %u.%u.%u, %u groups, CS features "
		  "0x%08x",
		  ident.variant, ident.gpu_id, (o.version >> 24) & 0xff, (o.version >> 16) & 0xff,
		  o.version & 0xffff, o.group_num, o.cs0[2]);
	} else {
		P("Z3: stop %u refusal %u detail 0x%08x%08x acked 0x%08x", o.stop, o.refusal,
		  o.detail[1], o.detail[0], o.acked);
		if (o.step == YD_T6_FW_STEP_GPU) {
			if (z1.stop == YD_RK3572_GPU_STOP_POWER) {
				ok3572_c_gpu_power_lines(&power);
			}
			P("Z3: GPU_ID 0x%08x, reset raw 0x%08x -> 0x%08x in %u us, L2 ready 0x%08x",
			  z1.ident[0], z1.reset[0], z1.reset[1], z1.reset[2], z1.l2_ready[0]);
		}
		if (o.step >= YD_T6_FW_STEP_BOOT) {
			z3_record(&o);
		}
		P("FAIL step %u (%s)", o.step,
		  o.step < ARRAY_SIZE(step_name) ? step_name[o.step] : "unknown");
	}
	end();
}
