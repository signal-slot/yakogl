/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * gpu_vivante_gc_rust.c -- the Zephyr side of the Vivante GC7000 kernel side
 * whose register logic is Rust (driver/rust, gpu::vivante; built whenever
 * CONFIG_YAKOGL_DRV_GPU_VIVANTE is, the only kernel side since the C one was
 * deleted).
 *
 * What is here is what only Zephyr can do: the device (DEVICE_DT_INST_DEFINE,
 * device_map of the GPU, GPC and CCM blocks), the interrupt (IRQ_CONNECT to
 * an ISR that calls the Rust handler), the kernel objects (the spinlock
 * around the event bitmap and the interrupt's bookkeeping, the semaphore an
 * event allocation sleeps on), the clock (gc_now_ns) and the log. Every
 * register sequence is a yd_gc_* call. The functions keep gc.h's and
 * gc_internal.h's names and signatures, so gc_render.c and gc_draw.c build
 * unchanged against either implementation.
 */
#define DT_DRV_COMPAT vivante_gc

#include <zephyr/kernel.h>
#include <zephyr/device.h>
#include <zephyr/devicetree.h>
#include <zephyr/irq.h>
#include <zephyr/logging/log.h>
#include <zephyr/sys/util.h>
#include <zephyr/sys/sys_io.h>
#if DT_HAS_COMPAT_STATUS_OKAY(arm_gic)
#include <zephyr/drivers/interrupt_controller/gic.h>
#endif
#include <errno.h>
#include <string.h>

#include <yakogl_drivers.h>
#include <yakogl_drv/yd_env.h>

#include "gc.h"
#include "gc_internal.h"

LOG_MODULE_REGISTER(gpu_gc, CONFIG_YAKOGL_DRV_GPU_VIVANTE_LOG_LEVEL);

/* struct gc_dev's prefix is the Rust GcCore (src/ffi/vivante.rs asserts the
 * same numbers); struct gc_identity and struct gc_submit are GcIdentity and
 * GcSubmit. */
BUILD_ASSERT(offsetof(struct gc_dev, regs) == 16, "gc_dev.regs");
BUILD_ASSERT(offsetof(struct gc_dev, carveout) == 24, "gc_dev.carveout");
BUILD_ASSERT(offsetof(struct gc_dev, carveout_phys) == 32, "gc_dev.carveout_phys");
BUILD_ASSERT(offsetof(struct gc_dev, carveout_size) == 40, "gc_dev.carveout_size");
BUILD_ASSERT(offsetof(struct gc_dev, mtlb) == 48, "gc_dev.mtlb");
BUILD_ASSERT(offsetof(struct gc_dev, pta) == 56, "gc_dev.pta");
BUILD_ASSERT(offsetof(struct gc_dev, stlb_used) == 64, "gc_dev.stlb_used");
BUILD_ASSERT(offsetof(struct gc_dev, import_va) == 68, "gc_dev.import_va");
BUILD_ASSERT(offsetof(struct gc_dev, mmu_on) == 72, "gc_dev.mmu_on");
BUILD_ASSERT(offsetof(struct gc_dev, ring) == 80, "gc_dev.ring");
BUILD_ASSERT(offsetof(struct gc_dev, ring_gpu) == 88, "gc_dev.ring_gpu");
BUILD_ASSERT(offsetof(struct gc_dev, ring_pos) == 92, "gc_dev.ring_pos");
BUILD_ASSERT(offsetof(struct gc_dev, wait_pos) == 96, "gc_dev.wait_pos");
BUILD_ASSERT(offsetof(struct gc_dev, fe_running) == 100, "gc_dev.fe_running");
BUILD_ASSERT(offsetof(struct gc_dev, event_free) == 104, "gc_dev.event_free");
BUILD_ASSERT(offsetof(struct gc_dev, event_fence) == 108, "gc_dev.event_fence");
BUILD_ASSERT(offsetof(struct gc_dev, fence_next) == 228, "gc_dev.fence_next");
BUILD_ASSERT(offsetof(struct gc_dev, fence_done) == 232, "gc_dev.fence_done");
BUILD_ASSERT(offsetof(struct gc_dev, irq_errors) == 236, "gc_dev.irq_errors");
BUILD_ASSERT(offsetof(struct gc_dev, event_t0_ns) == 272, "gc_dev.event_t0_ns");
BUILD_ASSERT(offsetof(struct gc_dev, perf_last_done_ns) == 512, "gc_dev.perf_last_done_ns");
BUILD_ASSERT(offsetof(struct gc_dev, perf_busy_ns) == 520, "gc_dev.perf_busy_ns");
BUILD_ASSERT(offsetof(struct gc_dev, perf_kicks_done) == 528, "gc_dev.perf_kicks_done");
BUILD_ASSERT(offsetof(struct gc_dev, dump_seen) == 564, "gc_dev.dump_seen");
BUILD_ASSERT(sizeof(struct gc_identity) == 124, "struct gc_identity");
BUILD_ASSERT(offsetof(struct gc_identity, minor_features) == 32, "gc_identity.minor_features");
BUILD_ASSERT(offsetof(struct gc_identity, secure_ahb) == 80, "gc_identity.secure_ahb");
BUILD_ASSERT(offsetof(struct gc_identity, from_table) == 81, "gc_identity.from_table");
BUILD_ASSERT(offsetof(struct gc_identity, stream_count) == 84, "gc_identity.stream_count");
BUILD_ASSERT(offsetof(struct gc_identity, varyings_count) == 120, "gc_identity.varyings_count");
BUILD_ASSERT(sizeof(struct gc_submit) == 12, "struct gc_submit");

#define CORE(g) ((struct yd_gc_core *)(g))

/* The core clock the idle loop's WAIT delay is derived from. */
/* The i.MX 8M Nano's 400 MHz diagnosis (lib/board/imx8mn/Kconfig) sets the
 * GPU's clock below the devicetree's clock-frequency. */
#if defined(CONFIG_YAKOGL_IMX8MN_GC_CLOCK_400)
#define GC_CLOCK_HZ 400000000U
#else
#define GC_CLOCK_HZ DT_PROP(DT_INST(0, vivante_gc), clock_frequency)
#endif

/* ---- the log: the Rust lines under this driver's module and level ---- */

static void gc_env_log(void *ctx, uint32_t level, const uint8_t *buf, size_t len)
{
	char line[161];

	ARG_UNUSED(ctx);
	if (len >= sizeof(line)) {
		len = sizeof(line) - 1;
	}
	memcpy(line, buf, len);
	line[len] = '\0';
	switch (level) {
	case 1:
		LOG_ERR("%s", line);
		break;
	case 2:
		LOG_WRN("%s", line);
		break;
	case 3:
		LOG_INF("%s", line);
		break;
	default:
		LOG_DBG("%s", line);
		break;
	}
}

static struct yd_env gc_env;

static const struct yd_env *env(void)
{
	if (gc_env.log == NULL) {
		yd_env_init(&gc_env, NULL);
		gc_env.log = gc_env_log;
	}
	return &gc_env;
}

/* ---- the device (gc.h) ---- */

struct gc_config {
	uintptr_t reg_phys;
	size_t reg_size;
	uintptr_t gpc_phys;
	size_t gpc_size;
	uintptr_t ccm_phys;
	size_t ccm_size;
	uint64_t carveout_phys;
	size_t carveout_size;
	uint32_t clock_hz;
};

struct gc_data {
	mm_reg_t regs;
	mm_reg_t gpc;
	mm_reg_t ccm;
	struct gc_identity id;
	bool alive;
};

uint32_t gc_read(const struct device *dev, uint32_t reg)
{
	return sys_read32(((struct gc_data *)dev->data)->regs + reg);
}

void gc_write(const struct device *dev, uint32_t reg, uint32_t val)
{
	sys_write32(val, ((struct gc_data *)dev->data)->regs + reg);
}

const struct gc_identity *gc_identity(const struct device *dev)
{
	return &((struct gc_data *)dev->data)->id;
}

bool gc_alive(const struct device *dev)
{
	return ((struct gc_data *)dev->data)->alive;
}

int gc_bringup_reset(mm_reg_t regs, const struct gc_identity *idp)
{
	return yd_gc_reset(regs, env(), idp);
}

static struct gc_data gc_attached;

int gc_bringup_attach(mm_reg_t regs, const struct gc_identity **id_out)
{
	struct gc_data *d = &gc_attached;
	int rc;

	d->regs = regs;
	d->alive = false;
	rc = yd_gc_identify(regs, env(), &d->id);
	if (rc) {
		return rc;
	}
	rc = yd_gc_reset(regs, env(), &d->id);
	if (rc) {
		return rc;
	}
	d->alive = true;
	if (id_out) {
		*id_out = &d->id;
	}
	return 0;
}

/*
 * How far the device init got, reported as it happens: `step` 0 = entered,
 * 1..7 = entering gpu::vivante::power::step `step` of the power-up,
 * GC_INIT_MARK_IDENTIFY / _RESET = entering that call, GC_INIT_MARK_DONE =
 * returned with `value` = rc. A weak no-op here, like gc_render_mark(); a
 * board that keeps a record across the reset overrides it (gc_board's
 * gc_sample.c: the kind STAGE breadcrumbs 0x30 + step of gc_result.h). It
 * must not touch the GPU, the GPC or the CCM.
 */
#define GC_INIT_MARK_IDENTIFY 8u
#define GC_INIT_MARK_RESET    9u
#define GC_INIT_MARK_DONE     10u
__weak void gc_init_mark(unsigned int step, int value)
{
	ARG_UNUSED(step);
	ARG_UNUSED(value);
}

static void gc_power_mark(void *ctx, uint32_t step)
{
	ARG_UNUSED(ctx);
	gc_init_mark(step, 0);
}

/*
 * A node without the "gpc" and "ccm" ranges (the STM32MP257F's) is powered by
 * its board layer: this is called with the mapped GPU block in place of
 * gpu::vivante::power, before the identify. 0 or a negative errno. The weak
 * one refuses: a board without the ranges has to provide it
 * (lib/board/stm32mp2/gc_power_mp2.c).
 */
int gc_board_power_on(mm_reg_t regs);
__weak int gc_board_power_on(mm_reg_t regs)
{
	ARG_UNUSED(regs);
	return -ENOTSUP;
}

/*
 * A node with the "gpc" and "ccm" ranges is powered here: this is called once
 * the power-up succeeded, before the identify, for the board layer's choices
 * about the driver's later inits (lib/board/imx8mp/gc_diag_imx8mp.c). The
 * weak one chooses nothing.
 */
void gc_board_gpu_powered(void);
__weak void gc_board_gpu_powered(void)
{
}

static int gc_init_steps(const struct device *dev)
{
	const struct gc_config *cfg = dev->config;
	struct gc_data *d = dev->data;
	int rc;

	device_map(&d->regs, cfg->reg_phys, cfg->reg_size, K_MEM_CACHE_NONE);
	if (cfg->gpc_size != 0u) {
		device_map(&d->gpc, cfg->gpc_phys, cfg->gpc_size, K_MEM_CACHE_NONE);
		device_map(&d->ccm, cfg->ccm_phys, cfg->ccm_size, K_MEM_CACHE_NONE);
		gc_init_mark(0, 0);

		rc = yd_gc_power_on(d->ccm, d->gpc, env(), gc_power_mark, NULL);
		if (rc == 0) {
			gc_board_gpu_powered();
		}
	} else {
		gc_init_mark(0, 0);
		rc = gc_board_power_on(d->regs);
	}
	if (rc) {
		return rc;
	}
	gc_init_mark(GC_INIT_MARK_IDENTIFY, 0);
	rc = yd_gc_identify(d->regs, env(), &d->id);
	if (rc) {
		return rc;
	}
	gc_init_mark(GC_INIT_MARK_RESET, 0);
	rc = yd_gc_reset(d->regs, env(), &d->id);
	if (rc) {
		return rc;
	}
	d->alive = true;
	gc_dev_publish(dev, d->regs, cfg->carveout_phys, cfg->carveout_size, &d->id);
	LOG_INF("GC%x bring-up milestone 1 complete (Rust; core clock %u Hz, carveout 0x%llx+%zuM)",
		d->id.model, cfg->clock_hz, (unsigned long long)cfg->carveout_phys,
		cfg->carveout_size / (1024 * 1024));
	return 0;
}

static int gc_init(const struct device *dev)
{
	int rc = gc_init_steps(dev);

	gc_init_mark(GC_INIT_MARK_DONE, rc);
	return rc;
}

#define GC_DEFINE(inst)                                                                      \
	static struct gc_data gc_data_##inst;                                                \
	static const struct gc_config gc_config_##inst = {                                   \
		.reg_phys = DT_INST_REG_ADDR_BY_NAME(inst, gpu),                             \
		.reg_size = DT_INST_REG_SIZE_BY_NAME(inst, gpu),                             \
		.gpc_phys = DT_INST_REG_ADDR_BY_NAME_OR(inst, gpc, 0),                       \
		.gpc_size = DT_INST_REG_SIZE_BY_NAME_OR(inst, gpc, 0),                       \
		.ccm_phys = DT_INST_REG_ADDR_BY_NAME_OR(inst, ccm, 0),                       \
		.ccm_size = DT_INST_REG_SIZE_BY_NAME_OR(inst, ccm, 0),                       \
		.carveout_phys = DT_REG_ADDR(DT_INST_PHANDLE(inst, memory_region)),          \
		.carveout_size = DT_REG_SIZE(DT_INST_PHANDLE(inst, memory_region)),          \
		.clock_hz = GC_CLOCK_HZ,                                                    \
	};                                                                                   \
	DEVICE_DT_INST_DEFINE(inst, gc_init, NULL, &gc_data_##inst, &gc_config_##inst,       \
			      POST_KERNEL, CONFIG_YAKOGL_DRV_GPU_VIVANTE_INIT_PRIORITY, NULL);

DT_INST_FOREACH_STATUS_OKAY(GC_DEFINE)

/* ---- the rest of gc_internal.h, over gpu::vivante ---- */

uint32_t gc_rd_fe(struct gc_dev *g, uint32_t off)
{
	return yd_gc_rd_fe(CORE(g), off);
}

int gc_hw_init(struct gc_dev *g)
{
	return yd_gc_hw_init(CORE(g), env());
}

int gc_mmu_init(struct gc_dev *g)
{
	return yd_gc_mmu_init(CORE(g), env());
}

int gc_mmu_map(struct gc_dev *g, uint32_t gpu_va, uint64_t phys, size_t size)
{
	return yd_gc_mmu_map(CORE(g), env(), gpu_va, phys, size);
}

int gc_mmu_enable(struct gc_dev *g)
{
	return yd_gc_mmu_enable(CORE(g), env());
}

void gc_mmu_dump(struct gc_dev *g)
{
	yd_gc_mmu_dump(CORE(g), env());
}

void gc_idle_state_decode(uint32_t idle)
{
	yd_gc_idle_state_decode(env(), idle);
}

void gc_fe_start(struct gc_dev *g, uint32_t address, uint32_t prefetch)
{
	yd_gc_fe_start(CORE(g), address, prefetch);
}

int gc_fe_wait_idle(struct gc_dev *g, uint32_t timeout_ms)
{
	return yd_gc_fe_wait_idle(CORE(g), env(), timeout_ms);
}

uint32_t gc_cmd_build_pta_config(struct gc_dev *g, uint32_t pta_index)
{
	return yd_gc_cmd_build_pta_config(CORE(g), pta_index);
}

int gc_ring_init(struct gc_dev *g)
{
	return yd_gc_ring_init(CORE(g), env(), GC_CLOCK_HZ);
}

int gc_ring_submit(struct gc_dev *g, const struct gc_submit *s, uint32_t event, uint32_t fence)
{
	return yd_gc_ring_submit(CORE(g), env(), s, event, fence, GC_CLOCK_HZ);
}

void gc_ring_dump(struct gc_dev *g)
{
	yd_gc_ring_dump(CORE(g), env());
}

/* Claim a free event for `fence`, sleeping on the event semaphore up to
 * `timeout_ms` while all 30 are in flight. The id or a negative errno. */
int gc_event_alloc(struct gc_dev *g, uint32_t fence, uint32_t timeout_ms)
{
	int64_t t0 = k_uptime_get();

	while (true) {
		k_spinlock_key_t key = k_spin_lock(&g->lock);
		int id = yd_gc_event_claim(CORE(g), fence);

		k_spin_unlock(&g->lock, key);
		if (id >= 0) {
			g->wait_ms += (uint32_t)(k_uptime_get() - t0);
			return id;
		}
		if (id != -EAGAIN) {
			LOG_ERR("event: bitmap offered an id the hardware does not have (0x%08x)",
				g->event_free);
			return id;
		}
		if (k_sem_take(&g->event_room, K_MSEC(timeout_ms)) != 0) {
			g->event_busy++;
			g->wait_ms += (uint32_t)(k_uptime_get() - t0);
			LOG_ERR("event: all %u events in flight for %u ms", GC_EVENT_COUNT,
				timeout_ms);
			return -EBUSY;
		}
	}
}

bool gc_irq_handle(struct gc_dev *g)
{
	uint32_t freed = 0;
	k_spinlock_key_t key = k_spin_lock(&g->lock);
	bool ours = yd_gc_irq_handle(CORE(g), gc_now_ns(), &freed);

	k_spin_unlock(&g->lock, key);
	while (freed-- > 0) {
		k_sem_give(&g->event_room);
	}
	if (ours) {
		gc_render_irq_wake(g);
	}
	return ours;
}

uint64_t gc_render_set_retire_hook(gc_retire_hook hook, uint32_t base[GC_RETIRE_COUNTERS])
{
	struct gc_dev *g = gc_dev_get();
	uint64_t now = 0;

	K_SPINLOCK(&g->lock) {
		now = gc_now_ns();
		yd_gc_set_retire_hook(CORE(g), hook, base);
	}
	return now;
}

int gc_render_perf_ungate(uint32_t mode)
{
	struct gc_dev *g = gc_dev_get();
	int rc = -EBUSY;

	if (!gc_render_ready()) {
		return -ENODEV;
	}
	/* No submit and no recovery meanwhile. */
	k_mutex_lock(&g->submit_lock, K_FOREVER);
	if (gc_render_completed() == gc_render_issued()) {
		rc = yd_gc_perf_ungate(CORE(g), env(), mode);
	}
	k_mutex_unlock(&g->submit_lock);
	return rc;
}

/* Entries of the ISR, for the stall dump (gc_irq_dump). */
static volatile uint32_t gc_isr_entries;

static void gc_isr(const void *arg)
{
	gc_isr_entries++;
	(void)gc_irq_handle((struct gc_dev *)arg);
}

/* The stall dump's GIC line: the distributor's ISPENDR and ISENABLER bits of
 * the GPU's interrupt (its INTID from the devicetree, the GIC's base from the
 * node that Zephyr's gic.h names) and how often the ISR was entered. */
void gc_irq_dump(struct gc_dev *g)
{
	ARG_UNUSED(g);
#if DT_HAS_COMPAT_STATUS_OKAY(arm_gic)
	uint32_t irq = DT_INST_IRQN(0);
	uint32_t word = (irq / 32u) * 4u;
	uint32_t bit = BIT(irq % 32u);

	LOG_ERR("irq: line %u GIC pend %u enable %u, isr entered %u times", irq,
		(sys_read32(GICD_ISPENDRn + word) & bit) ? 1u : 0u,
		(sys_read32(GICD_ISENABLERn + word) & bit) ? 1u : 0u, gc_isr_entries);
#else
	LOG_ERR("irq: isr entered %u times (no GIC in the devicetree)", gc_isr_entries);
#endif
}

#ifdef CONFIG_YAKOGL_STM32MP2_GPU
/* The STM32MP257F-DK's board layer prints the GIC's state of the line as
 * this image reads it (lib/board/stm32mp2/gc_irq_mp2.c). */
void gc_board_irq_connected(unsigned int irq);
#endif

void gc_irq_connect(struct gc_dev *g)
{
	ARG_UNUSED(g);
	IRQ_CONNECT(DT_INST_IRQN(0), DT_INST_IRQ(0, priority), gc_isr, &g_gc,
		    DT_INST_IRQ(0, flags));
	irq_enable(DT_INST_IRQN(0));
	LOG_INF("irq %d connected", DT_INST_IRQN(0));
#ifdef CONFIG_YAKOGL_STM32MP2_GPU
	gc_board_irq_connected(DT_INST_IRQN(0));
#endif
}

#ifdef CONFIG_YAKOGL_STM32MP2_BOOTSTATE_SWEEP
/*
 * The GPU re-initialised in place around a power cycle the caller supplies:
 * the mp2_bootstate probe's operating-point sweep (lib/board/stm32mp2/Kconfig,
 * tools/probes/stm32mp257f_dk/mp2_bootstate), which sets each SCMI
 * performance level in one boot. Only with that option; no other image has it.
 *
 *  1. idle: the submit lock taken (no writer of the ring from here on) and
 *     every fence handed out waited for, up to `timeout_ms` (-EBUSY when a
 *     submit held the lock that long, -ETIMEDOUT when the work did not
 *     retire: nothing has been touched then);
 *  2. the GPU's interrupt masked at the GIC: the core is reset and powered
 *     off below, and no handler may read its registers meanwhile;
 *  3. the core reset (yd_gc_reset, every boot's): the front end's WAIT/LINK
 *     loop stops fetching before the power goes;
 *  4. `cycle(regs, ctx)`: the caller powers the GPU off, sets what it wants
 *     (the SCMI level) and powers it on with the RCC reset pulsed and the
 *     core idle (soc::stm32mp2::power power_down, power_up);
 *  5. yd_gc_reset, the interrupt unmasked, yd_gc_hw_init, the MMU and the
 *     ring (gc_mmu_enable, gc_ring_init), in gc_render_init_dev's order.
 *
 * The MMU's page tables are not built again (gc_mmu_init): they are in the
 * carveout, DDR that the GPU's power domain does not hold, so they are as
 * they were; rebuilding them would rewind the import window under its
 * holders. Only the MMU hardware is set up again from them, as
 * gc_render_recover's reset_reinit does after a core reset. The fences go on
 * from where they were and every event is free: nothing was in flight.
 *
 * 0, or the first failure's negative errno; after a failure from step 3 on,
 * the device is marked not alive and the GPU's state is unknown (the probe
 * then ends the boot).
 */
int gc_reinit(const struct device *dev, uint32_t timeout_ms,
	      int (*cycle)(mm_reg_t regs, void *ctx), void *ctx);
int gc_reinit(const struct device *dev, uint32_t timeout_ms,
	      int (*cycle)(mm_reg_t regs, void *ctx), void *ctx)
{
	struct gc_data *d = dev->data;
	struct gc_dev *g = gc_dev_get();
	const int64_t t0 = k_uptime_get();
	uint32_t last;
	int rc;

	if (!d->alive || !gc_render_ready() || cycle == NULL) {
		return -ENODEV;
	}
	if (k_mutex_lock(&g->submit_lock, K_MSEC(timeout_ms)) != 0) {
		LOG_ERR("reinit: a submit held the ring for %u ms", timeout_ms);
		return -EBUSY;
	}
	last = g->fence_next - 1u;
	while ((int32_t)(g->fence_done - last) < 0) {
		if (k_uptime_get() - t0 >= (int64_t)timeout_ms) {
			LOG_ERR("reinit: fences through %u submitted, %u done after %u ms", last,
				g->fence_done, timeout_ms);
			k_mutex_unlock(&g->submit_lock);
			return -ETIMEDOUT;
		}
		k_sleep(K_MSEC(1));
	}

	irq_disable(DT_INST_IRQN(0));
	g->fe_running = false;
	g->mmu_on = false;
	rc = yd_gc_reset(d->regs, env(), &d->id);
	if (rc == 0) {
		rc = cycle(d->regs, ctx);
	}
	if (rc == 0) {
		rc = yd_gc_reset(d->regs, env(), &d->id);
	}
	if (rc == 0) {
		irq_enable(DT_INST_IRQN(0));
		rc = gc_hw_init(g);
	}
	if (rc == 0) {
		rc = gc_mmu_enable(g);
	}
	if (rc == 0) {
		rc = gc_ring_init(g);
	}
	if (rc == 0) {
		g->event_free = GC_EVENT_ALL;
		LOG_INF("reinit: GPU power-cycled and re-initialised; fences go on from %u", last);
	} else {
		d->alive = false;
		LOG_ERR("reinit: failed (%d); the GPU is left unusable", rc);
	}
	k_mutex_unlock(&g->submit_lock);
	return rc;
}
#endif /* CONFIG_YAKOGL_STM32MP2_BOOTSTATE_SWEEP */
