/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * noua.h -- what an image leaves for the Linux that boots after its reset, on
 * a unit without UART access (noua.c; tools/probes/orangepi_zero2w/noua).
 *
 * The status word, in an RTC general-purpose register (NOUA_GP_ZEPHYR):
 *   31:24 NOUA_MARK, 23:16 the verdict, 15:8 the application's step,
 *   7:0 the stage. noua_log.py reads the same values.
 */
#ifndef YAKOGL_ORANGEPI_ZERO2W_NOUA_H
#define YAKOGL_ORANGEPI_ZERO2W_NOUA_H

#include <stddef.h>
#include <stdint.h>

/* The RTC's general-purpose registers this route uses: words 4-7 of the
 * eight at RTC + 0x100 (Linux v6.18 drivers/rtc/rtc-sun6i.c:74-75). */
#define NOUA_GP(n)     (0x100u + 4u * (n))
#define NOUA_GP_CMD    NOUA_GP(4) /* the one-shot token: Linux sets, U-Boot clears */
#define NOUA_GP_RUN    NOUA_GP(5) /* the run id: Linux sets */
#define NOUA_GP_UBOOT  NOUA_GP(6) /* the U-Boot script's status */
#define NOUA_GP_ZEPHYR NOUA_GP(7) /* the image's status word */

#define NOUA_MARK 0x5au

enum noua_stage {
	NOUA_STAGE_EL2 = 1,         /* EL2 init done, MMU and D-cache off */
	NOUA_STAGE_EL1 = 2,         /* EL1, MMU off */
	NOUA_STAGE_LOG = 3,         /* MMU on, watchdog armed, the RAM log open */
	NOUA_STAGE_CONSOLE = 4,     /* the RAM log chained before the console */
	NOUA_STAGE_POST_KERNEL = 5, /* the kernel is up */
	NOUA_STAGE_APP = 6,         /* the application, at `step` */
	NOUA_STAGE_END = 7,         /* halted: the watchdog's turn */
	NOUA_STAGE_QUIESCE = 8,     /* the end's hook is running */
	NOUA_STAGE_UNFED = 9,       /* the main loop hangs on purpose (opi_wdt_stuck) */
	NOUA_STAGE_FATAL = 14,      /* a fatal error, before its report */
};

enum noua_verdict {
	NOUA_VERDICT_NONE = 0,
	NOUA_VERDICT_PASS = 1,
	NOUA_VERDICT_FAIL = 2,
	NOUA_VERDICT_FATAL = 3,
};

#ifdef CONFIG_YAKOGL_ORANGEPI_ZERO2W_NOUA
/* Each keeps the word's other fields. Any context. */
void noua_stage(enum noua_stage stage);
void noua_step(uint8_t step); /* and the stage NOUA_STAGE_APP */
void noua_verdict(enum noua_verdict verdict);
/* Four words of the log's region, uncached, for the last GPU access
 * (struct yd_h618_tri's trace); noua_log.py prints them. */
uint32_t *noua_trace(void);
/* How many more characters of console fit before the log loses its middle. */
uint32_t noua_log_room(void);
/* From now on the log takes `bytes` more characters and drops the rest;
 * NOUA_LOG_ALL: all. Returns how many it dropped since the last call. A fatal
 * error and the run's end lift the limit themselves. */
#define NOUA_LOG_ALL UINT32_MAX
uint32_t noua_log_limit(uint32_t bytes);
#else
#define NOUA_LOG_ALL UINT32_MAX
static inline void noua_stage(enum noua_stage stage)
{
	(void)stage;
}
static inline void noua_step(uint8_t step)
{
	(void)step;
}
static inline void noua_verdict(enum noua_verdict verdict)
{
	(void)verdict;
}
static inline uint32_t *noua_trace(void)
{
	return NULL;
}
static inline uint32_t noua_log_limit(uint32_t bytes)
{
	(void)bytes;
	return 0;
}
#endif

#endif /* YAKOGL_ORANGEPI_ZERO2W_NOUA_H */
