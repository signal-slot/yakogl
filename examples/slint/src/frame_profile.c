/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * Where a frame's time goes on the Orange Pi Zero 2W
 * (CONFIG_SLINT_FRAME_PROFILE). The console is a log in RAM with room for one
 * or two lines a second, so the frames are summed and five lines printed
 * every ten seconds, all of them microseconds a frame:
 *
 *   prof: frame  the four parts of a frame, which are all of it: the drawing
 *                (Slint, FemtoVG and the GL calls), the swap (the frame's end,
 *                submitted), the wait for the frame before it, its show (the
 *                wait for the blanking)
 *   prof: GPU    beside them: its two chains, from start to end; how long it
 *                had no kick; all the CPU's waits for it, the one above among
 *                them; the kicks in flight at a submit, the new one counted,
 *                in hundredths; the chain ends the interrupt saw and those a
 *                wait saw first, in the whole period
 *   prof: draw   the drawing: the vehicle's properties, Slint's timers and
 *                render(), and how much of render() is in GL calls
 *   prof: gl     those calls by kind, each with its number: buffer and
 *                texture uploads, uniforms, draws, the rest
 *   prof: steps  the draw calls by step (src/core/draw_steps.rs), the GL
 *                core's, then the back end's
 *
 * What is measured costs a few clock reads a draw, so the frame is a little longer
 * than without.
 */
#include <stdbool.h>
#include <stddef.h>
#include <string.h>

#include <zephyr/cache.h>
#include <zephyr/kernel.h>
#include <zephyr/sys/barrier.h>
#include <zephyr/sys/printk.h>

#include <yakogl_drivers.h>

#include "frame_profile.h"

/* src/osal/osal_internal.h, src/gl/timing.rs, rust/src/lib.rs */
#define STEPS 12u
bool osal_draw_stats(uint64_t ns[STEPS], uint32_t *untimed);
uint64_t osal_mali_waited_us(void);
int yakogl_gl_timing_row(int i, const char **name, uint32_t *calls, uint64_t *us);
void slint_sample_phase_ticks(uint64_t *out);

#define PERIOD_US (10u * USEC_PER_SEC)

/* ---- the start ----------------------------------------------------------- */

/* The CPU's clock, from additions that each need the one before: one cycle
 * each on the A53, whatever else it can do in the same cycle. No PMU, which
 * EL2 may have closed. The loop's own two instructions are under 2 %. */
static uint32_t cpu_khz(void)
{
	const uint32_t rounds = 20000u;
	uint32_t n = rounds;
	uint64_t x = 0;
	unsigned int key = arch_irq_lock();
	uint64_t t0 = k_cycle_get_64();

	__asm__ volatile("1:\n"
			 ".rept 64\n"
			 "add %0, %0, #1\n"
			 ".endr\n"
			 "subs %w1, %w1, #1\n"
			 "b.ne 1b\n"
			 "isb\n"
			 : "+r"(x), "+r"(n)
			 :
			 : "cc");
	uint64_t t1 = k_cycle_get_64();

	arch_irq_unlock(key);
	return (uint32_t)((uint64_t)rounds * 64u * sys_clock_hw_cycles_per_sec() / MAX(t1 - t0, 1u) / 1000u);
}

/* Picoseconds a byte load takes, one after the other over 4 KiB. */
static uint32_t load_ps(const volatile uint8_t *p)
{
	const uint32_t n = 4096u;
	unsigned int key = arch_irq_lock();
	uint64_t t0 = k_cycle_get_64();

	for (uint32_t i = 0; i < n; i++) {
		(void)p[i];
	}
	barrier_dsync_fence_full();
	uint64_t t1 = k_cycle_get_64();

	arch_irq_unlock(key);
	return (uint32_t)((t1 - t0) * 1000000u / (sys_clock_hw_cycles_per_sec() / 1000000u) / n);
}

#define STORE_BYTES 4096u

static void copy_16(void *to, const void *from)
{
	for (uint32_t i = 0; i < STORE_BYTES; i += 16u) {
		uint64_t a, b;

		__asm__ volatile("ldp %0, %1, [%2]\n"
				 "stp %0, %1, [%3]\n"
				 : "=&r"(a), "=&r"(b)
				 : "r"((uintptr_t)from + i), "r"((uintptr_t)to + i)
				 : "memory");
	}
}

/* Picoseconds a 16-byte store takes until it is in memory, of 4 KiB one after
 * the other: what a draw's descriptors cost where their arena is mapped
 * uncached, and what they would cost in a cached one that is cleaned before
 * the GPU reads it (`clean`; the lines are not in the cache before). */
static uint32_t store_ps(void *to, const void *from, bool clean)
{
	const uint32_t rounds = 8u;
	uint64_t sum = 0;

	for (uint32_t r = 0; r < rounds; r++) {
		if (clean) {
			(void)sys_cache_data_flush_and_invd_range(to, STORE_BYTES);
		}
		unsigned int key = arch_irq_lock();
		uint64_t t0 = k_cycle_get_64();

		copy_16(to, from);
		if (clean) {
			(void)sys_cache_data_flush_range(to, STORE_BYTES);
		}
		barrier_dsync_fence_full();
		sum += k_cycle_get_64() - t0;
		arch_irq_unlock(key);
	}
	return (uint32_t)(sum * 1000000u / (sys_clock_hw_cycles_per_sec() / 1000000u) / rounds /
			  (STORE_BYTES / 16u));
}

void frame_profile_start(void *window)
{
	static uint8_t cached[STORE_BYTES] __aligned(64), other[STORE_BYTES] __aligned(64);
	const uint64_t sctlr = read_sctlr_el1();
	/* soc::h618: PLL_CPUX and the CPU's mux; the page is mapped since the
	 * display's bring-up */
	const uint32_t pll = sys_read32(YD_H618_CCU_PHYS);
	const uint32_t mux = sys_read32(YD_H618_CCU_PHYS + 0x500u);
	const uint32_t khz = cpu_khz();

	(void)load_ps(cached);
	printk("prof: CPU %u kHz measured, PLL_CPUX 0x%08x, CPU mux 0x%08x, SCTLR_EL1 0x%llx: "
	       "MMU %u D-cache %u I-cache %u\n",
	       khz, pll, mux, (unsigned long long)sctlr, (unsigned int)(sctlr & 1u),
	       (unsigned int)((sctlr >> 2) & 1u), (unsigned int)((sctlr >> 12) & 1u));
	printk("prof: a byte load: %u ps cached, %u ps from the GPU's memory\n", load_ps(cached),
	       load_ps(window));
	/* the window's own bytes, stored again */
	copy_16(cached, window);
	const uint32_t direct = store_ps(window, cached, false);

	printk("prof: a 16-byte store: %u ps to the GPU's memory, %u ps to cached memory and cleaned\n", direct,
	       store_ps(other, cached, true));
}

/* ---- the frames ---------------------------------------------------------- */

enum { UPLOAD, UNIFORM, DRAW, OTHER, KINDS };

static struct {
	uint64_t draw, swap, wait, show; /* cycles of the counter */
	uint32_t frames;
	uint64_t since;
	/* the running totals at the last print */
	uint64_t gl_us[KINDS], step_ns[STEPS], waited_us;
	struct yd_h618_osal_counts gpu;
	uint32_t gl_calls[KINDS];
} s;

static bool starts(const char *s1, const char *with)
{
	return strncmp(s1, with, strlen(with)) == 0;
}

static int kind(const char *name)
{
	if (!starts(name, "gl")) {
		return -1; /* EGL: the swap has its own time */
	}
	if (starts(name, "glDraw")) {
		return DRAW;
	}
	if (starts(name, "glUniform")) {
		return UNIFORM;
	}
	if (starts(name, "glBufferData") || starts(name, "glBufferSubData") || starts(name, "glTexImage") ||
	    starts(name, "glTexSubImage")) {
		return UPLOAD;
	}
	return OTHER;
}

static void gl_totals(uint64_t us[KINDS], uint32_t calls[KINDS])
{
	const char *name;
	uint32_t c;
	uint64_t t;

	for (int i = 0; yakogl_gl_timing_row(i, &name, &c, &t) == 0; i++) {
		int k = name != NULL ? kind(name) : -1;

		if (k >= 0) {
			us[k] += t;
			calls[k] += c;
		}
	}
}

static void print(void)
{
	const uint32_t n = s.frames;
	uint64_t us[KINDS] = {0}, ns[STEPS] = {0}, ph[3] = {0}, gl = 0;
	uint32_t calls[KINDS] = {0}, untimed = 0;
	struct yd_h618_osal_counts gpu = {0};

	gl_totals(us, calls);
	(void)osal_draw_stats(ns, &untimed);
	slint_sample_phase_ticks(ph);
	const uint64_t waited = osal_mali_waited_us();
	unsigned int key = irq_lock();

	(void)yd_h618_osal_counts(&gpu);
	irq_unlock(key);
#define US(cycles) ((uint32_t)(k_cyc_to_us_floor64(cycles) / n))
#define PER(now, then) ((uint32_t)(((now) - (then)) / n))
	printk("prof: frame %u: draw %u swap %u wait %u show %u\n", n, US(s.draw), US(s.swap), US(s.wait),
	       US(s.show));
	printk("prof: GPU: vertex+tiler %u fragment %u idle %u, waited for %u, in flight %u/100, ends "
	       "irq %u poll %u\n",
	       PER(gpu.total_us[1], s.gpu.total_us[1]), PER(gpu.total_us[0], s.gpu.total_us[0]),
	       PER(gpu.idle_us, s.gpu.idle_us), PER(waited, s.waited_us),
	       100u + (uint32_t)((gpu.overlapped - s.gpu.overlapped) * 100ull /
				 MAX(gpu.kicks - s.gpu.kicks, 1ull)),
	       gpu.ends_irq - s.gpu.ends_irq, gpu.ends_poll - s.gpu.ends_poll);
	for (int k = 0; k < KINDS; k++) {
		gl += us[k] - s.gl_us[k];
	}
	printk("prof: draw: vehicle %u timers %u render %u, in GL %u\n", US(ph[0]), US(ph[1]), US(ph[2]),
	       (uint32_t)(gl / n));
#define KIND(k) PER(us[k], s.gl_us[k]), PER(calls[k], s.gl_calls[k])
	printk("prof: gl: upload %u/%u uniform %u/%u draw %u/%u other %u/%u\n", KIND(UPLOAD), KIND(UNIFORM),
	       KIND(DRAW), KIND(OTHER));
#define STEP(i) (PER(ns[i], s.step_ns[i]) / 1000u)
	/* draw_steps.rs has what each counts on this back end */
	printk("prof: steps: program %u uniforms %u attribs %u textures %u state %u | check %u zs %u "
	       "code %u inputs %u uniforms %u emit %u\n",
	       STEP(0), STEP(1), STEP(2), STEP(3), STEP(4), STEP(5), STEP(6), STEP(8), STEP(10), STEP(9),
	       STEP(11));
	memcpy(s.gl_us, us, sizeof(us));
	memcpy(s.gl_calls, calls, sizeof(calls));
	memcpy(s.step_ns, ns, sizeof(ns));
	s.gpu = gpu;
	s.waited_us = waited;
}

void frame_profile_frame(uint32_t draw, uint32_t swap, uint32_t wait, uint32_t show, uint32_t end)
{
	const uint64_t now = k_cycle_get_64();

	s.draw += swap - draw;
	s.swap += wait - swap;
	s.wait += show - wait;
	s.show += end - show;
	s.frames++;
	if (s.since == 0u) {
		s.since = now;
	}
	if (k_cyc_to_us_floor64(now - s.since) < PERIOD_US) {
		return;
	}
	print();
	s.draw = s.swap = s.wait = s.show = 0u;
	s.frames = 0u;
	s.since = now;
}
