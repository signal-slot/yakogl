/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* Host stub for v3d_board_tap_mock.c: the kernel calls v3d_board.c makes.
 * Time is the test's clock; a delayable work item runs only when the test
 * fires it (v3d_board_tap_mock.c). */
#ifndef DEQP_STUB_ZEPHYR_KERNEL_H
#define DEQP_STUB_ZEPHYR_KERNEL_H
#include <stdint.h>
#include <stdbool.h>
#include <stddef.h>
#include <zephyr/sys/atomic.h>

#define __weak __attribute__((weak))
#define ARG_UNUSED(x) (void)(x)
#define ARRAY_SIZE(a) (sizeof(a) / sizeof((a)[0]))
#ifndef MIN
#define MIN(a, b) ((a) < (b) ? (a) : (b))
#endif
#ifndef MAX
#define MAX(a, b) ((a) > (b) ? (a) : (b))
#endif

/* a timeout: milliseconds, absolute when abs is set; K_FOREVER is -1 */
typedef struct {
	int64_t ms;
	bool abs;
} k_timeout_t;
#define K_MSEC(n) ((k_timeout_t){ .ms = (n), .abs = false })
#define K_TIMEOUT_ABS_MS(n) ((k_timeout_t){ .ms = (n), .abs = true })
#define K_FOREVER ((k_timeout_t){ .ms = -1, .abs = false })

struct k_work;
typedef void (*k_work_handler_t)(struct k_work *work);
struct k_work {
	k_work_handler_t handler;
};
struct k_work_delayable {
	struct k_work work;
	bool scheduled;
	int64_t due_ms; /* uptime it would run at */
};
#define K_WORK_DELAYABLE_DEFINE(name, fn) struct k_work_delayable name = { .work = { .handler = (fn) } }
int k_work_schedule(struct k_work_delayable *dwork, k_timeout_t delay);

int64_t k_uptime_get(void);
int32_t k_sleep(k_timeout_t t);
bool k_is_in_isr(void);

#endif
