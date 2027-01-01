/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The few Zephyr names board_stm32mp2.c and display_power_mp2.c use, so that
 * the show model (../show_model.c) compiles both unchanged. The devices, the
 * display call, the cycle counter and printk are the model's.
 */
#ifndef MP2_SHOW_MODEL_ZEPHYR_KERNEL_H
#define MP2_SHOW_MODEL_ZEPHYR_KERNEL_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <errno.h>

/* zephyr/toolchain.h, zephyr/sys/util.h */
#define FUNC_NORETURN __attribute__((noreturn))
#define ARG_UNUSED(x) ((void)(x))
#define ARRAY_SIZE(a) (sizeof(a) / sizeof((a)[0]))
#define ROUND_UP(x, align) ((((x) + ((align) - 1)) / (align)) * (align))
#define MAX(a, b) (((a) > (b)) ? (a) : (b))
#define MIN(a, b) (((a) < (b)) ? (a) : (b))
#define __aligned(n) __attribute__((aligned(n)))
#define BUILD_ASSERT(cond, msg) _Static_assert(cond, msg)
/* IS_ENABLED as Zephyr spells it: 1 for a macro defined as 1, else 0 */
#define Z_IS_ENABLED_1(x) Z_IS_ENABLED_2(_XXXX##x)
#define _XXXX1 _YYYY,
#define Z_IS_ENABLED_2(one_or_two_args) Z_IS_ENABLED_3(one_or_two_args 1, 0)
#define Z_IS_ENABLED_3(ignore_this, val, ...) val
#define IS_ENABLED(config_macro) Z_IS_ENABLED_1(config_macro)

/* zephyr/sys/printk.h: the model's (it keeps the lines) */
void printk(const char *fmt, ...) __attribute__((format(printf, 1, 2)));

/* zephyr/device.h, zephyr/devicetree.h: one device per compatible */
struct device {
	const char *name;
};
extern const struct device model_dev_yakogl_stm32_ltdc;
extern const struct device model_dev_vivante_gc;
#define DT_HAS_COMPAT_STATUS_OKAY(compat) 1
#define DEVICE_DT_GET_ONE(compat) (&model_dev_##compat)
bool device_is_ready(const struct device *d);

/* zephyr/kernel.h, zephyr/sys_clock.h: the model's simulated clock */
uint64_t k_cycle_get_64(void);
uint32_t sys_clock_hw_cycles_per_sec(void);

/* zephyr/drivers/display.h */
int display_blanking_off(const struct device *dev);

/* zephyr/sys/device_mmio.h, zephyr/kernel/internal/mm.h,
 * zephyr/kernel.h: display_power_mp2.c's mappings, which the model's fake
 * crate never reads, and its delay */
typedef uintptr_t mm_reg_t;
#define K_MEM_CACHE_NONE 2
#define device_map(virt, phys, size, flags) (*(virt) = (mm_reg_t)(phys))
#define k_mem_phys_addr(virt) ((uintptr_t)(virt))
static inline void k_busy_wait(uint32_t us)
{
	(void)us;
}

/* zephyr/init.h: the model calls the init function itself, at its "boot" */
#define SYS_INIT(fn, level, prio) int (*const model_display_power_init_fn)(void) = fn

#endif
