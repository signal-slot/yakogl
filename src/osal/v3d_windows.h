/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * v3d_windows.h - the windows map_phys opened in the V3D OSALs
 * (zephyr_v3d.c, zephyr_v3d71.c): each one's physical range, GPU range,
 * memory attributes and CPU view. Plain C with no Zephyr in it, so the host
 * checks it (tests/v3d_osal_windows.rs), as v3d_granules.h is checked.
 *
 * A call for a range that one view with the same attributes covers gets that
 * view again, so an application that makes a surface or an image of the same
 * buffers again and again takes one view a buffer. A range that overlaps a
 * view only in part, or one with other attributes, takes a view of its own.
 *
 * A view is shared with no count of its users, because no view is ever taken
 * away: the OSALs have no unmap. gpu_free of a window's descriptor clears
 * the descriptor and leaves the pages in the GPU's page table and the CPU
 * view, and the address space is not given back. Whatever adds an unmap has
 * to count the users of each view first.
 */
#ifndef V3D_WINDOWS_H
#define V3D_WINDOWS_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "gles_osal.h"

#define V3D_WINDOWS 32

struct v3d_window {
	uint64_t phys;      /* the first page */
	uint32_t va, span;  /* the GPU address of `phys`; the bytes mapped */
	uint32_t attr;      /* what the pages were mapped with */
	uint8_t *cpu;       /* the CPU view of `phys`, or NULL */
};

struct v3d_windows {
	struct v3d_window at[V3D_WINDOWS];
	uint32_t n;
	uintptr_t handles;  /* the descriptors answered so far */
	bool full_said;
};

/* A new page table (init): no view of before is in it. */
static inline void v3d_windows_reset(struct v3d_windows *t)
{
	t->n = 0;
	t->full_said = false;
}

/* The view with `attr` that covers all of [phys, phys + size), or NULL. */
static inline const struct v3d_window *v3d_windows_find(const struct v3d_windows *t, uint64_t phys,
							uint64_t size, uint32_t attr)
{
	for (uint32_t i = 0; i < t->n; i++) {
		const struct v3d_window *w = &t->at[i];

		if (w->attr == attr && phys >= w->phys && size <= w->span &&
		    phys - w->phys <= w->span - size)
			return w;
	}
	return NULL;
}

static inline bool v3d_windows_full(const struct v3d_windows *t)
{
	return t->n == V3D_WINDOWS;
}

/* True the first time, for the one log line about a full table. */
static inline bool v3d_windows_say_full(struct v3d_windows *t)
{
	const bool first = !t->full_said;

	t->full_said = true;
	return first;
}

/* Keep a view just mapped. The table is not full. */
static inline const struct v3d_window *v3d_windows_add(struct v3d_windows *t, uint64_t phys,
						       uint32_t va, uint32_t span, uint32_t attr,
						       uint8_t *cpu)
{
	struct v3d_window *w = &t->at[t->n++];

	*w = (struct v3d_window){ .phys = phys, .va = va, .span = span, .attr = attr, .cpu = cpu };
	return w;
}

/* map_phys's answer for [phys, phys + size), which `w` covers. impl is each
 * answer's own, also where the view is shared: the GL core tells the
 * storage of two EGLImages apart by it (storage_slot, src/gl/egl.rs). */
static inline void v3d_windows_answer(struct v3d_windows *t, const struct v3d_window *w,
				      uint64_t phys, size_t size, struct osal_gpu_mem *out)
{
	const uint32_t off = (uint32_t)(phys - w->phys);

	out->cpu = w->cpu ? w->cpu + off : NULL;
	out->gpu = w->va + off;
	out->phys = phys;
	out->size = size;
	out->impl = (void *)++t->handles;
}

/* The CPU view of `n` bytes at a GPU address inside a window, or NULL. */
static inline uint8_t *v3d_windows_cpu_of(const struct v3d_windows *t, uint32_t va, uint32_t n)
{
	for (uint32_t i = 0; i < t->n; i++) {
		const struct v3d_window *w = &t->at[i];

		if (w->cpu && va >= w->va && (uint64_t)va - w->va + n <= w->span)
			return w->cpu + (va - w->va);
	}
	return NULL;
}

#endif /* V3D_WINDOWS_H */
