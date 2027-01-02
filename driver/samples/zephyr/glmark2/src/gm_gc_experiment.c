/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2027 Signal Slot, Inc. */
/*
 * gm_gc_experiment.c - the glmark2 image's switch for the Vivante backend's
 * slow-kick experiment (issue #1281): CONFIG_GLMARK2_GC_STREAM_SLOTS.
 * Compiled only into an image that changes it (CMakeLists.txt).
 *
 * It runs before main(), so before eglInitialize brings the backend up: the
 * slot count is read there, once.
 */
#include <zephyr/init.h>
#include <zephyr/kernel.h>
#include <zephyr/sys/printk.h>

#include <stdint.h>

/* the backend's test knob (src/vivante/backend.rs): 0, or -EINVAL for a
 * value it does not know, which changes nothing */
extern int gc_debug_set_stream_slots(uint32_t slots);

static int gm_gc_experiment(void)
{
	const int slots = gc_debug_set_stream_slots(CONFIG_GLMARK2_GC_STREAM_SLOTS);

	printk("glmark2: gc experiment: gc_debug_set_stream_slots(%d)%s "
	       "(a measurement, not a score)\n",
	       CONFIG_GLMARK2_GC_STREAM_SLOTS, slots == 0 ? "" : " REFUSED");
	return 0;
}

SYS_INIT(gm_gc_experiment, APPLICATION, CONFIG_APPLICATION_INIT_PRIORITY);
