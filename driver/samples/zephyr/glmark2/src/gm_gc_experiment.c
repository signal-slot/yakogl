/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2027 Signal Slot, Inc. */
/*
 * gm_gc_experiment.c - the glmark2 image's switches for the Vivante backend's
 * slow-kick experiment (issue #1281): CONFIG_GLMARK2_GC_STREAM_SLOTS and
 * CONFIG_GLMARK2_GC_KICK_INVALIDATE. Compiled only into an image that sets
 * one of them (CMakeLists.txt).
 *
 * It runs before main(), so before eglInitialize brings the backend up: the
 * slot count is read there, once.
 */
#include <zephyr/init.h>
#include <zephyr/kernel.h>
#include <zephyr/sys/printk.h>

#include <stdint.h>

/* the backend's test knobs (src/vivante/backend.rs): 0, or -EINVAL for a
 * value they do not know, which changes nothing */
extern int gc_debug_set_stream_slots(uint32_t slots);
extern int gc_debug_set_kick_invalidate(uint32_t mask);

static int gm_gc_experiment(void)
{
	const int slots = gc_debug_set_stream_slots(CONFIG_GLMARK2_GC_STREAM_SLOTS);
	const int inval = gc_debug_set_kick_invalidate(CONFIG_GLMARK2_GC_KICK_INVALIDATE);

	printk("glmark2: gc experiment: gc_debug_set_stream_slots(%d)%s, "
	       "gc_debug_set_kick_invalidate(0x%03x)%s (a measurement, not a score)\n",
	       CONFIG_GLMARK2_GC_STREAM_SLOTS, slots == 0 ? "" : " REFUSED",
	       (unsigned int)CONFIG_GLMARK2_GC_KICK_INVALIDATE, inval == 0 ? "" : " REFUSED");
	return 0;
}

SYS_INIT(gm_gc_experiment, APPLICATION, CONFIG_APPLICATION_INIT_PRIORITY);
