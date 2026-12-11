/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* The calls of driver/src/vivante/gc_render.h that board_stm32mp2.c makes,
 * for the show model (../show_model.c defines them over the C heap). */
#ifndef MP2_SHOW_MODEL_GC_RENDER_H
#define MP2_SHOW_MODEL_GC_RENDER_H
#include <zephyr/kernel.h>

struct gc_bo {
	void *cpu;
	uint32_t gpu;
	uint64_t phys;
	size_t size;
};
int gc_render_init(const struct device *dev);
int gc_render_alloc(size_t size, size_t align, struct gc_bo *out);
void gc_render_free(struct gc_bo *bo);
#endif
