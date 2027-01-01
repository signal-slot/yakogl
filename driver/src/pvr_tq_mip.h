/*
 * SPDX-License-Identifier: Apache-2.0
 * SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
 *
 * pvr_tq_mip.h -- a glGenerateMipmap chain on the transfer queue: one TQ_3D
 * blit a level instead of one render kick a level (issue #1199 candidate 8,
 * docs/notes/pvr-tq-mipmap.md). <stdint.h> only: the OSAL hands these
 * structures through its query() (src/osal/osal_internal.h,
 * OSAL_QUERY_PVR_TQ_CHAIN and OSAL_QUERY_PVR_TQ_WAIT) and the library
 * mirrors them (src/core/osal/mod.rs).
 *
 * The two functions exist only with CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP
 * (default y on the AM62P, n elsewhere; driver/zephyr/Kconfig); without it
 * pvr_tq_mip.c is empty and nothing may call them.
 */
#ifndef PVR_TQ_MIP_H
#define PVR_TQ_MIP_H

#include <stdint.h>

/* The levels of the longest chain (4096 texels a side). */
#define PVR_TQ_MIP_MAX_LEVELS 13u

/* One level of a 2D RGBA8 chain as the TPU walks it from level 0's address:
 * `off` bytes from level 0, the GL extent `w` x `h` in the top-left of a
 * `pitch` x `rows` texel level (src/pvr/backend.rs, mip_chain_layout). */
struct pvr_tq_mip_level {
	uint32_t off;
	uint32_t w, h;
	uint32_t pitch, rows;
};

/* A chain: `levels` entries of `lv`, level 0 first (2..13); level l is made
 * from level l - 1 for l = 1 .. levels - 1. `base_gpu` is level 0's device
 * address in the GENERAL heap. `after` is the render kick (its fence) the
 * chain runs after: the kick that made level 0, or the last one submitted;
 * 0 for none. `fence` is the answer: the transfer context's fence of the
 * chain's last blit, what pvr_tq_mip_wait takes. */
struct pvr_tq_mip_chain {
	uint64_t base_gpu;
	uint32_t levels;
	uint32_t after;
	struct pvr_tq_mip_level lv[PVR_TQ_MIP_MAX_LEVELS];
	uint32_t fence;
};

/* A wait for transfer fence `fence`: for `timeout_us` microseconds, 0 for
 * one look. `completed` is the answer: the last fence the firmware wrote. */
struct pvr_tq_mip_wait {
	uint32_t fence;
	uint32_t timeout_us;
	uint32_t completed;
};

_Static_assert(sizeof(struct pvr_tq_mip_level) == 20, "struct pvr_tq_mip_level");
_Static_assert(sizeof(struct pvr_tq_mip_chain) == 280, "struct pvr_tq_mip_chain");
_Static_assert(sizeof(struct pvr_tq_mip_wait) == 12, "struct pvr_tq_mip_wait");

/* Queue the chain's blits behind render kick `after` with one KICK of the
 * transfer context, built the first time (the render service must be up).
 * The caller submits no render kick until the chain has completed: the
 * firmware tests the chain's fence on kick `after` for equality with the
 * render service's fence word, which every render kick overwrites.
 * 0 and c->fence; -EINVAL for a chain this path does not make (the level
 * count, a size of 0 or over 4096, a pitch under the width, a level one
 * texel a row with rows under it: the PBE writes pixel pairs); -EBUSY when
 * the blits before it have not let go of their programs or of the command
 * buffer within 100 ms; -ENOMEM, -ESHUTDOWN, -ETIMEDOUT as the transfer
 * context answers. On any error nothing was queued, and the caller draws the
 * chain with render kicks. */
int pvr_tq_mip_chain(struct pvr_tq_mip_chain *c);

/* 0 when the transfer context has reached w->fence; -EAGAIN after one look
 * that found it short (timeout_us 0); -ETIMEDOUT after w->timeout_us, with
 * one line in the driver's log; -EINVAL before the first chain. */
int pvr_tq_mip_wait(struct pvr_tq_mip_wait *w);

#endif /* PVR_TQ_MIP_H */
