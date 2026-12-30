/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * stm32mp2_gpu.h -- the STM32MP257F's GPU power, identity and reset, from the
 * yakogl-drivers crate (driver/rust/src/soc/stm32mp2/gpu_ffi.rs; features
 * stm32mp2 and vivante). Plan #322, issues #7 and #1281.
 *
 * Every SMC, OP-TEE message frame and SCMI request and reply is handed to
 * the log callback as one line ("optee smc ...", "optee msg > ...",
 * "scmi > ...", ...), the request before it is sent. The GPU is only
 * reached below offset 0x800: an access at or above it is refused without
 * touching the bus (YD_MP2_GPU_ERR_WINDOW).
 *
 * Return values: 0, or a negative errno (Zephyr's numbering) with the reason
 * in the result's `err`.
 */
#ifndef YAKOGL_STM32MP2_GPU_H
#define YAKOGL_STM32MP2_GPU_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The memory shared with OP-TEE: three 4 KiB pages, 4 KiB aligned, normal
 * cached memory, physically contiguous. */
#define YD_MP2_GPU_SHM_SIZE  12288u
#define YD_MP2_GPU_SHM_ALIGN 4096u

/* One log line, `len` bytes, not NUL-terminated. */
typedef void (*yd_mp2_gpu_log_fn)(void *ctx, const char *line, size_t len);

struct yd_mp2_gpu {
	uintptr_t rcc_base;    /* the RCC, mapped (RCC_GPUCFGR at +0x83c) */
	uintptr_t gpu_base;    /* the GPU's registers, mapped, 0x800 bytes */
	void *shm;             /* YD_MP2_GPU_SHM_SIZE bytes, see above */
	uint64_t shm_pa;       /* its physical address */
	yd_mp2_gpu_log_fn log; /* may be NULL */
	void *log_ctx;
	uint32_t idle_reads;   /* bound of every idle poll; 0: 1000 */
	uint32_t channel;      /* the SCMI channel: 0, the only one power_on takes */
};

/* err.kind */
#define YD_MP2_GPU_ERR_NONE         0u
#define YD_MP2_GPU_ERR_OPTEE        1u  /* step 1 open, 2 close; a: the code */
#define YD_MP2_GPU_ERR_TRANSPORT    2u  /* a: the transport's code */
#define YD_MP2_GPU_ERR_REFUSED      3u  /* a: the SCMI status (negative) */
#define YD_MP2_GPU_ERR_ECHO         4u  /* a: header sent, b: received */
#define YD_MP2_GPU_ERR_LENGTH       5u  /* a: the reply's length */
#define YD_MP2_GPU_ERR_VERSION      6u  /* a: the version reported */
#define YD_MP2_GPU_ERR_READBACK     7u  /* a: wanted, b: read (identify: a the errno) */
#define YD_MP2_GPU_ERR_RCC          8u  /* a: RCC_GPUCFGR as read */
#define YD_MP2_GPU_ERR_IDLE_TIMEOUT 9u  /* a: reads made, b: last HI_IDLE_STATE */
#define YD_MP2_GPU_ERR_WINDOW       10u /* a: the GPU offset refused */

/* err.step for the SCMI kinds */
#define YD_MP2_GPU_STEP_PERF_VERSION     1u
#define YD_MP2_GPU_STEP_PERF_LEVEL_GET   2u
#define YD_MP2_GPU_STEP_PERF_LEVEL_SET   3u
#define YD_MP2_GPU_STEP_PERF_LEVEL_CHECK 4u
#define YD_MP2_GPU_STEP_POWER_VERSION    5u
#define YD_MP2_GPU_STEP_POWER_ON         6u
#define YD_MP2_GPU_STEP_POWER_ON_CHECK   7u
#define YD_MP2_GPU_STEP_POWER_OFF        8u /* yd_mp2_gpu_power_off */
#define YD_MP2_GPU_STEP_POWER_OFF_CHECK  9u

struct yd_mp2_gpu_err {
	uint32_t kind;
	uint32_t step;
	uint32_t a;
	uint32_t b;
};

struct yd_mp2_gpu_up {
	uint32_t level_before; /* the performance level found */
	uint32_t level;        /* the level set and read back */
	uint32_t rcc;          /* RCC_GPUCFGR after the reset's release */
	uint32_t idle;         /* HI_IDLE_STATE when idle */
	uint32_t idle_reads;
	struct yd_mp2_gpu_err err;
};

struct yd_mp2_gpu_id {
	uint32_t model;
	uint32_t revision;
	uint32_t product_id;
	uint32_t eco_id;
	uint32_t customer_id;
	uint32_t date;
	uint32_t time;
	uint32_t features;
	uint32_t from_table;   /* 1: a row of the hardware database matched */
	uint32_t stream_count; /* the row's, 0 without one */
	struct yd_mp2_gpu_err err;
};

struct yd_mp2_gpu_reset {
	uint32_t rcc_held; /* RCC_GPUCFGR with the reset asserted */
	uint32_t rcc;      /* and after its release */
	uint32_t idle;
	uint32_t idle_reads;
	struct yd_mp2_gpu_err err;
};

/* What the firmware holds for the GPU (yd_mp2_gpu_fw_state); `have` says
 * which fields were read (YD_MP2_GPU_FW_*). */
#define YD_MP2_GPU_FW_PD        (1u << 0) /* pd_state: POWER_STATE_GET of domain 0 */
#define YD_MP2_GPU_FW_LEVEL     (1u << 1) /* level: PERFORMANCE LEVEL_GET of domain 1 */
#define YD_MP2_GPU_FW_LIMITS    (1u << 2) /* limit_max, limit_min: LIMITS_GET */
#define YD_MP2_GPU_FW_SUSTAINED (1u << 3) /* sustained_khz: DOMAIN_ATTRIBUTES */
#define YD_MP2_GPU_FW_VGPU      (1u << 4) /* vgpu_uv: the voltage domain named like the GPU */
#define YD_MP2_GPU_FW_GPU_CLOCK (1u << 5) /* gpu_clock_hz: the clock named like the GPU */

struct yd_mp2_gpu_fw {
	uint32_t have;
	uint32_t pd_state;      /* 0 on, 0x40000000 off */
	uint32_t level;
	uint32_t limit_max;
	uint32_t limit_min;
	uint32_t sustained_khz;
	uint32_t levels;        /* levels DESCRIBE_LEVELS listed */
	int32_t vgpu_uv;
	uint32_t queries;       /* SCMI queries sent, and those that failed */
	uint32_t failed;
	uint64_t gpu_clock_hz;
	struct yd_mp2_gpu_err err; /* OP-TEE's open or close (kind OPTEE) */
};

_Static_assert(sizeof(struct yd_mp2_gpu) == 56, "struct yd_mp2_gpu is the crate's YdMp2Gpu");
_Static_assert(sizeof(struct yd_mp2_gpu_up) == 36, "struct yd_mp2_gpu_up is the crate's");
_Static_assert(sizeof(struct yd_mp2_gpu_id) == 56, "struct yd_mp2_gpu_id is the crate's");
_Static_assert(sizeof(struct yd_mp2_gpu_reset) == 32, "struct yd_mp2_gpu_reset is the crate's");
_Static_assert(sizeof(struct yd_mp2_gpu_fw) == 64, "struct yd_mp2_gpu_fw is the crate's");

/* OP-TEE opened (capabilities, the shared page registered, a session to the
 * SCMI pseudo-TA, the channel), then: PERFORMANCE domain 1 version, level
 * read, the same level set and read back; POWER domain 0 version, on, read
 * back; the RCC gate on, reset asserted and released, read back;
 * HI_IDLE_STATE until idle. The session is closed after, also on a failure.
 * A refused or failed SCMI step stops at once: no RCC write follows it.
 * -EIO (err says why), -ETIMEDOUT (not idle), -EFAULT (window), -EINVAL
 * (a NULL argument, or a channel other than 0, before any SMC: err OPTEE
 * step 1, a 0x101, b the channel). */
int32_t yd_mp2_gpu_power_on(const struct yd_mp2_gpu *g, struct yd_mp2_gpu_up *out);

/* yd_mp2_gpu_power_on with the performance level `level` set before the
 * power domain is switched on (OP-TEE refuses a change while the supply is
 * on); 0 sets the level found, as yd_mp2_gpu_power_on does. `level` is the
 * firmware's value, as yd_mp2_gpu_levels lists it: Hz on the DK. */
int32_t yd_mp2_gpu_power_on_level(const struct yd_mp2_gpu *g, uint32_t level,
				  struct yd_mp2_gpu_up *out);

/* The level for a frequency in kHz (CONFIG_YAKOGL_STM32MP2_GPU_LEVEL_KHZ):
 * khz * 1000, saturating; 0 stays 0. */
uint32_t yd_mp2_gpu_level_of_khz(uint32_t khz);

/* What the firmware holds for the GPU, changing nothing: OP-TEE opened on
 * the channel, then read-only SCMI (POWER_STATE_GET of domain 0;
 * PERFORMANCE PROTOCOL_ATTRIBUTES, DOMAIN_ATTRIBUTES, DESCRIBE_LEVELS,
 * LIMITS_GET, LEVEL_GET of domain 1; every VOLTAGE domain's name, CONFIG_GET
 * and LEVEL_GET; every CLOCK's name and RATE_GET of those named like the GPU
 * or PLL3), the session closed. The SCMI messages and one "fw ..." line per
 * finding go to the log (OP-TEE's SMCs and frames do not); a failed query is
 * a "fw ! ..." line and a clear `have` bit. 0, -EIO (OP-TEE refused: err),
 * -EINVAL. No GPU or RCC register is touched. */
int32_t yd_mp2_gpu_fw_state(const struct yd_mp2_gpu *g, struct yd_mp2_gpu_fw *out);

/* The identity registers and the hardware database row. -ENODEV when the
 * GPU does not answer (model 0, all ones, or the absent pattern). */
int32_t yd_mp2_gpu_identify(const struct yd_mp2_gpu *g, struct yd_mp2_gpu_id *out);

/* HI_INTR_ENBL: `value` written, read back into *readback, then 0 written
 * (no handler is connected). 0 when the read back equals `value`, -EIO. */
int32_t yd_mp2_gpu_intr_check(const struct yd_mp2_gpu *g, uint32_t value, uint32_t *readback);

/* The RCC reset asserted, read, released, read; then HI_IDLE_STATE until
 * idle (every module but AXI_LP). -EIO (RCC_GPUCFGR not as written),
 * -ETIMEDOUT (not idle). */
int32_t yd_mp2_gpu_reset_idle(const struct yd_mp2_gpu *g, struct yd_mp2_gpu_reset *out);

/* The operating-point sweep of the mp2_bootstate probe
 * (CONFIG_YAKOGL_STM32MP2_BOOTSTATE_SWEEP: the crate feature
 * stm32mp2-bootstate-sweep, soc::stm32mp2::gpu_sweep_ffi; no other image has
 * them). */

/* The performance levels DESCRIBE_LEVELS lists for the GPU's domain, in the
 * firmware's order and unit (Hz on the DK), into levels[0..max); *n the number
 * written. Read-only SCMI
 * (PROTOCOL_VERSION, DESCRIBE_LEVELS) in one OP-TEE session; a failed query
 * is a "fw ! ..." line and *n what was read before it. 0, -EIO (OP-TEE
 * refused: err), -EINVAL. No register is touched. */
int32_t yd_mp2_gpu_levels(const struct yd_mp2_gpu *g, uint32_t *levels, uint32_t max, uint32_t *n,
			  struct yd_mp2_gpu_err *err);

/* The GPU powered off: the RCC reset asserted and the gate off, then POWER
 * domain 0 read and, only when on, switched off and read back (the level is
 * not touched), in one OP-TEE session. Nothing may touch the GPU's registers
 * after it until a power-on (yd_mp2_gpu_power_on_level, which can then set
 * another level: OP-TEE refuses a change while the supply is on). 0, -EIO
 * (err: YD_MP2_GPU_STEP_POWER_OFF / _CHECK for the SCMI kinds), -EINVAL. */
int32_t yd_mp2_gpu_power_off(const struct yd_mp2_gpu *g, struct yd_mp2_gpu_err *err);

#ifdef __cplusplus
}
#endif

#endif /* YAKOGL_STM32MP2_GPU_H */
