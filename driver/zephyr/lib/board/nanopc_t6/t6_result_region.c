/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * t6_result_region.c -- the image's result lines, also kept in DRAM that
 * survives the PSCI SYSTEM_RESET back into Armbian, so the runner can read
 * them over ssh instead of through the serial console bridge
 * (CONFIG_YAKOGL_NANOPC_T6_RESULT_REGION; docs/notes/mali-t6-runner.md,
 * "The result region"). Every byte still goes to uart2 as before.
 *
 * The region is physical CONFIG_YAKOGL_NANOPC_T6_RESULT_REGION_ADDR
 * (0x118000), CONFIG_YAKOGL_NANOPC_T6_RESULT_REGION_SIZE (0xe0000) bytes:
 * right above BL31's log ring (the Kconfig help says why not 0x110000), below
 * the image's window (nanopc_t6.dts, zephyr,sram at 0x10000000) and in
 * no node of the image's devicetree, so nothing else of the image maps or
 * writes it. Its layout (all words little endian, 32 bits):
 *
 *   0x000  header slot A (32 bytes)   written by the image
 *   0x020  header slot B (32 bytes)   written by the image
 *   0x040  arm block (16 bytes)       written by the runner before the jump
 *   0x100  data                       written by the image, up to the end
 *
 *   header slot: +0x00 magic "T6RH" (0x48523654), +0x04 seq, +0x08 len,
 *                +0x0c data_fnv, +0x10 lines, +0x14 lost, +0x18 nonce,
 *                +0x1c check
 *   arm block:   +0x00 magic "T6RA" (0x41523654), +0x04 nonce, +0x08 check,
 *                +0x0c 0
 *
 * check is FNV-1a 32 over the bytes before it in the same slot or block
 * (28 bytes of a header slot, 8 of the arm block); data_fnv is FNV-1a 32
 * over data[0, len). FNV-1a 32 is the hash of the dEQP image's short case
 * filter line ("deqp: case filter: ... fnv1a32 0x...", the deqp sample's
 * main.cpp): offset basis 0x811c9dc5, prime 0x01000193.
 *
 * The image does nothing with the region unless the arm block holds a
 * valid check: an image started without an arm (an image built before this,
 * another runner, a cold boot with whatever DRAM holds) leaves it as it is.
 * Armed, at PRE_KERNEL_1 97 (after the UART console, before the console
 * pace at 98, which then paces this hook's output too) it invalidates slot
 * B, writes slot A with seq 1, len 0 and the arm's nonce, and installs a
 * printk and stdout hook in front of the console. The hook passes every byte
 * on and collects lines (one buffer for thread context, one for ISRs: the
 * feeder's printk can come in the middle of a thread's line). A line that
 * starts with one of the prefixes in s_keep[] (the dEQP result lines
 * "deqp: <Status> <case>", the start, end and reset lines the runner's
 * t6-console-row.py judges, the yakogl-refusal: lines the cause map reads, and
 * the result lines of gl_test and glmark2 that t6-verdict.sh judges)
 * is appended to the data area with its '\n', then the header is written
 * into the other slot with seq + 1: the slot of seq n is A for odd n and B
 * for even n. The data only grows, and the slot not being written always
 * holds the last good header, so a reset in the middle of a write loses at
 * most the line being written. The reader takes, of the slots whose magic,
 * check and nonce are right and whose len fits the data area and matches
 * data_fnv, the one with the higher seq.
 *
 * A line that does not fit the data area any more, or is longer than the
 * line buffer, is not stored and counts in `lost` (the console still has
 * it). The region is mapped as device memory (no cache to clean before the
 * reset); the stores are bytes and aligned words only, as device memory
 * needs.
 *
 * What a runner finds in the image: the "t6: result region <size>@<addr>
 * armed" text of t6_result_region_report() carries the two values as
 * literals. driver/tools/kexec-zephyr/nanopc-t6.sh reads them from
 * zephyr.bin and runs a gl_test or glmark2 image without a serial console
 * only when they are the region it arms. An image built before the region
 * kept those samples' lines has "0x%x@0x%x" there and is not taken.
 */
#include <zephyr/kernel.h>
#include <zephyr/init.h>
#include <zephyr/devicetree.h>
#include <zephyr/sys/barrier.h>
#include <zephyr/sys/device_mmio.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/printk-hooks.h>
#include <zephyr/sys/libc-hooks.h>
#include <zephyr/sys/sys_io.h>
#include <zephyr/sys/util.h>
#include <string.h>

#define RR_ADDR CONFIG_YAKOGL_NANOPC_T6_RESULT_REGION_ADDR
#define RR_SIZE CONFIG_YAKOGL_NANOPC_T6_RESULT_REGION_SIZE

#define RR_SLOT_A    0x000u
#define RR_SLOT_B    0x020u
#define RR_SLOT_SIZE 0x020u
#define RR_ARM       0x040u
#define RR_DATA      0x100u

#define RR_HDR_MAGIC 0x48523654u /* "T6RH" */
#define RR_ARM_MAGIC 0x41523654u /* "T6RA" */

/* word offsets inside a header slot */
#define RH_MAGIC 0x00u
#define RH_SEQ   0x04u
#define RH_LEN   0x08u
#define RH_FNV   0x0cu
#define RH_LINES 0x10u
#define RH_LOST  0x14u
#define RH_NONCE 0x18u
#define RH_CHECK 0x1cu
/* word offsets inside the arm block */
#define RA_MAGIC 0x00u
#define RA_NONCE 0x04u
#define RA_CHECK 0x08u

#define FNV_BASIS 0x811c9dc5u
#define FNV_PRIME 0x01000193u

#define RR_LINE_MAX 512u

BUILD_ASSERT(RR_ADDR % 0x1000u == 0 && RR_SIZE % 0x1000u == 0,
	     "the result region is whole pages");
BUILD_ASSERT(RR_SIZE > RR_DATA + RR_LINE_MAX, "the result region holds its header and a line");
BUILD_ASSERT((uint64_t)RR_ADDR + RR_SIZE <= DT_REG_ADDR(DT_CHOSEN(zephyr_sram)) ||
		     RR_ADDR >= DT_REG_ADDR(DT_CHOSEN(zephyr_sram)) +
					DT_REG_SIZE(DT_CHOSEN(zephyr_sram)),
	     "the result region lies outside the image's window (nanopc_t6.dts)");
BUILD_ASSERT(!IS_ENABLED(CONFIG_UART_CONSOLE) || CONFIG_CONSOLE_INIT_PRIORITY < 97,
	     "the result hook wraps the console driver's output, so it is installed after it");

/* The lines kept: the prefixes a line must start with. */
static const char *const s_keep[] = {
	"deqp: ",                /* results, case filter, done, OK/FAILED, fatal, exception */
	"t6: ",                  /* the board glue: reset, feeding stopped, WDT0, PSCI */
	"t6_deqp: ",             /* the dEQP image's build line (a start line) */
	"T6:",                   /* the early banner's later lines (T6:B console up) */
	"*** Booting Zephyr OS", /* a start line */
	"board: ",               /* the board layer's fatal error line */
	"E: ",                   /* errors, Zephyr's fatal error lines (LOG_MODE_MINIMAL) */
	"yakogl-refusal:",       /* one per refused compile or link (the cause map) */
	"yakogl: ",              /* the draws refused, at board_finish */
	"osal(mali): ",          /* the GPU: restarts, the stop, the close record */
	"t6_gl_test: ",          /* the gl_test image's build line (a start line) */
	"gl_test: ",             /* start, each check and case, all:, OK|FAILED */
	"glmark2: ",             /* upstream, GL errors, score, resets, PASS|FAIL */
	"glmark2-frame: ",       /* the scene's time per frame */
	"glmark2-steps: ",       /* the draw steps' time per frame */
	"glmark2-picture: ",     /* the last frame's picture value */
	"glmark2-list: ",        /* the list at the end */
	"[",                     /* upstream's scene line: "[build] use-vbo=false: FPS: ..." */
	" FPS: ",                /* its rest, when a driver's line came after the scene's name */
	"                                  glmark2 Score: ", /* upstream's score line */
};

struct rr_line {
	char buf[RR_LINE_MAX];
	uint32_t n;
	bool over;
};

static mm_reg_t s_rr;
static bool s_armed;
static printk_hook_fn_t s_next;
static struct rr_line s_thread_line, s_isr_line;
static uint32_t s_seq, s_len, s_fnv, s_lines, s_lost, s_nonce;

static uint32_t fnv1a(uint32_t h, const uint8_t *p, size_t n)
{
	for (size_t i = 0; i < n; i++) {
		h = (h ^ p[i]) * FNV_PRIME;
	}
	return h;
}

static uint32_t fnv1a_words(const uint32_t *w, size_t n)
{
	uint32_t h = FNV_BASIS;

	for (size_t i = 0; i < n; i++) {
		uint8_t b[4] = {(uint8_t)w[i], (uint8_t)(w[i] >> 8), (uint8_t)(w[i] >> 16),
				(uint8_t)(w[i] >> 24)};

		h = fnv1a(h, b, sizeof(b));
	}
	return h;
}

/* The header of s_seq into its slot: every word but the check, then the
 * check, so a torn write fails the check. */
static void rr_write_header(void)
{
	mm_reg_t slot = s_rr + ((s_seq & 1u) ? RR_SLOT_A : RR_SLOT_B);
	uint32_t w[7] = {RR_HDR_MAGIC, s_seq, s_len, s_fnv, s_lines, s_lost, s_nonce};

	barrier_dmem_fence_full();
	for (size_t i = 0; i < ARRAY_SIZE(w); i++) {
		sys_write32(w[i], slot + 4u * i);
	}
	barrier_dmem_fence_full();
	sys_write32(fnv1a_words(w, ARRAY_SIZE(w)), slot + RH_CHECK);
	barrier_dsync_fence_full();
}

static bool rr_kept(const struct rr_line *l)
{
	for (size_t i = 0; i < ARRAY_SIZE(s_keep); i++) {
		size_t k = strlen(s_keep[i]);

		if (l->n >= k && memcmp(l->buf, s_keep[i], k) == 0) {
			return true;
		}
	}
	return false;
}

static void rr_take(struct rr_line *l)
{
	if (!rr_kept(l)) {
		return;
	}
	if (l->over || RR_DATA + s_len + l->n + 1u > RR_SIZE) {
		s_lost++;
	} else {
		for (uint32_t i = 0; i < l->n; i++) {
			sys_write8((uint8_t)l->buf[i], s_rr + RR_DATA + s_len + i);
		}
		sys_write8('\n', s_rr + RR_DATA + s_len + l->n);
		s_fnv = fnv1a(s_fnv, (const uint8_t *)l->buf, l->n);
		s_fnv = fnv1a(s_fnv, (const uint8_t *)"\n", 1);
		s_len += l->n + 1u;
		s_lines++;
	}
	s_seq++;
	rr_write_header();
}

static int rr_out(int c)
{
	unsigned int key = irq_lock();
	struct rr_line *l = k_is_in_isr() ? &s_isr_line : &s_thread_line;

	if (c == '\n') {
		rr_take(l);
		l->n = 0;
		l->over = false;
	} else if (c != '\r') {
		if (l->n < RR_LINE_MAX) {
			l->buf[l->n++] = (char)c;
		} else {
			l->over = true;
		}
	}
	irq_unlock(key);
	return s_next(c);
}

static int t6_result_region_init(void)
{
	mm_reg_t arm;
	uint32_t a[2];

	s_next = __printk_get_hook();
	if (s_next == NULL) {
		return 0;
	}
	device_map(&s_rr, RR_ADDR, RR_SIZE, K_MEM_CACHE_NONE);
	arm = s_rr + RR_ARM;
	a[0] = sys_read32(arm + RA_MAGIC);
	a[1] = sys_read32(arm + RA_NONCE);
	if (a[0] != RR_ARM_MAGIC || sys_read32(arm + RA_CHECK) != fnv1a_words(a, 2)) {
		/* not armed: the region stays as it is */
		return 0;
	}
	s_nonce = a[1];
	s_len = 0;
	s_fnv = FNV_BASIS;
	s_lines = 0;
	s_lost = 0;
	/* slot B of an earlier run first, so no moment has two slots of this
	 * nonce that disagree */
	sys_write32(0u, s_rr + RR_SLOT_B + RH_MAGIC);
	sys_write32(0u, s_rr + RR_SLOT_B + RH_CHECK);
	s_seq = 1;
	rr_write_header();
	s_armed = true;
	__printk_hook_install(rr_out);
#ifdef CONFIG_STDOUT_CONSOLE
	__stdout_hook_install(rr_out);
#endif
	return 0;
}
SYS_INIT(t6_result_region_init, PRE_KERNEL_1, 97);

/* The region as literals in the image's strings (the header, "What a runner
 * finds in the image"). */
#define RR_TEXT \
	"t6: result region " STRINGIFY(CONFIG_YAKOGL_NANOPC_T6_RESULT_REGION_SIZE) \
	"@" STRINGIFY(CONFIG_YAKOGL_NANOPC_T6_RESULT_REGION_ADDR)

/* One line once the console is up, kept in the region too when armed. */
static int t6_result_region_report(void)
{
	if (s_armed) {
		printk(RR_TEXT " armed (nonce 0x%08x): result lines kept across the reset "
		       "from 0x%x\n", s_nonce, (unsigned int)(RR_ADDR + RR_DATA));
	} else {
		printk(RR_TEXT " not armed: left as it is\n");
	}
	return 0;
}
SYS_INIT(t6_result_region_report, POST_KERNEL, 1);
