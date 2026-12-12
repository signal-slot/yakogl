/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * ok3572_c_gpu.h -- the Forlinx OK3572-C's part of the Mali-G310's power-on
 * (ok3572_c_gpu.c), shared by the Mali OSAL's board half (ok3572_c_mali.c)
 * and the board's GPU probe (tools/probes/ok3572_c/ok3572_gpu): the RK3572's
 * blocks mapped, the SMC conduit, and the console lines of the power-on.
 *
 * Every line starts with "ok3572_c: gpu: ". The steps themselves are the
 * drivers crate's (yd_rk3572_*, yakogl_drivers.h).
 */
#ifndef YAKOGL_OK3572_C_GPU_H
#define YAKOGL_OK3572_C_GPU_H

#include <stdint.h>
#include <zephyr/sys/device_mmio.h>

#include <yakogl_drivers.h>

/* Map the CRU, the PMU, SYS_GRF, the GPU's QoS page, the SCMI channel's
 * shared memory and the GPU's block (YD_RK3572_*_PHYS), once; `b` and `gpu`
 * get the mappings on every call. */
void ok3572_c_gpu_map(struct yd_rk3572_bases *b, mm_reg_t *gpu);

/* The image's SMC conduit: x0 = fid, x1..x7 = 0; returns x0. */
uint64_t ok3572_c_smc(uint32_t fid);

/* The progress hook of yd_rk3572_gpu_power_on, yd_rk3572_fw_up and
 * yd_rk3572_osal_up: one line before each step, with what the step before
 * it found. */
void ok3572_c_gpu_step(uint32_t step, const struct yd_rk3572_gpu_power *so_far);

/* The lines after a power-on: what was found and done, the SCMI clock's
 * rate (the value the board measures), or where it stopped. */
void ok3572_c_gpu_power_lines(const struct yd_rk3572_gpu_power *p);

#endif /* YAKOGL_OK3572_C_GPU_H */
