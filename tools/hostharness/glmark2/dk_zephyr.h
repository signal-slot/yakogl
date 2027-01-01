/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * dk_zephyr.h - the Zephyr names src/osal/zephyr_gc.c uses and the render
 * service's host shim (driver/src/vivante/host/shim) lacks, so that
 * dk-build.sh compiles that file unchanged for GM2_DK_POOL=1 (gcc -include; README.md,
 * "The STM32MP257F-DK's addresses").
 */
#ifndef GM2_DK_ZEPHYR_H
#define GM2_DK_ZEPHYR_H

#include <stdarg.h>
#include <zephyr/kernel.h>

/* zephyr/sys/printk.h */
void printk(const char *fmt, ...) __attribute__((format(printf, 1, 2)));
#define snprintk snprintf
#define osal_vsnprintk vsnprintf

/* zephyr/sys/util.h, zephyr/logging/log.h */
#define MAX(a, b) ((a) > (b) ? (a) : (b))
#define MIN(a, b) ((a) < (b) ? (a) : (b))
#define LOG_MODULE_REGISTER(...)

/* zephyr/devicetree.h: the one vivante,gc device (dk_pool.c) */
extern const struct device gm2_dk_gpu;
#define DEVICE_DT_GET_ONE(compat) (&gm2_dk_gpu)

/* the shim's clock counts microseconds */
#define k_cyc_to_us_floor64(c) ((uint64_t)(c))
/* dk_pool.c puts linux.c's thread_id in the table in place of the one that
 * asks this */
#define k_current_get() ((void *)0)

#endif
