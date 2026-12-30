/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The Forlinx OK3572-C board glue (CONFIG_YAKOGL_OK3572_C): WDT0 armed at
 * boot and fed for a bounded time, and the end of a run through PSCI. The
 * NanoPC-T6's glue (lib/board/nanopc_t6/nanopc_t6.c) is the pattern; the
 * steps of the arming are those of driver/rust ip::dw_wdt::arm and
 * soc::rk3588::gate_open, over the RK3572's addresses and gates.
 *
 * Order:
 *   z_arm64_el2_plat_prep_c (or the EL1 one), reset.S's first hook, before
 *     any stack: the exception level and SCTLR_ELx the image was entered
 *     with go into s_entry (two stores, nothing else), for the report
 *     below. U-Boot's `go` on this board is a plain call from U-Boot
 *     proper (Rockchip U-Boot v5 at 18e35f2e75dd, cmd/boot.c:17-26, :45;
 *     the ARM override arch/arm/lib/cmd_boot.c is built for ARMv7-M only,
 *     arch/arm/lib/Makefile:31), which runs at EL2 (the board's Linux,
 *     started by the same U-Boot, reports "CPU: All CPU(s) started at
 *     EL2") with the MMU and both caches on and all of DRAM mapped 1:1 as
 *     Normal, executable memory (arch/arm/mach-rockchip/rk3572/rk3572.c:
 *     137-168). Zephyr's z_arm64_el2_init then cleans and invalidates the
 *     data cache and turns it and the MMU off
 *     (CONFIG_ARM64_BOOT_DISABLE_DCACHE, ok3572_c_defconfig; zephyr
 *     af17c0c8 arch/arm64/core/reset.c:157-171); the stores here are made
 *     before that, through the same cache, so they reach DRAM with it.
 *     check_early_hooks.cmake holds z_arm64_el2_init to what that needs.
 *   z_arm64_el1_plat_init, the end of Zephyr's z_arm64_el1_init (EL1, MMU
 *     and data cache off): the raw line OK3572:A1 on uart0, WDT0's two CRU
 *     gates opened, WDT0 armed, the raw line OK3572:A2 with the result.
 *     reset.S calls z_arm64_el1_init before it returns into z_prep_c, and
 *     z_prep_c calls z_cstart, which runs every init hook (zephyr af17c0c8
 *     arch/arm64/core/reset.S:248-257, reset.c:315): so WDT0 is armed
 *     before every init hook of every level. With the MMU off every access
 *     is to Device memory, where a memset's dc zva or an unaligned access
 *     faults: the arming is written inline, one 32-bit access at a time,
 *     and check_early_hooks.cmake fails the build if
 *     z_arm64_el1_plat_init calls or branches to any other function. Its
 *     record is __noinit: z_prep_c zeroes the BSS afterwards.
 *   PRE_KERNEL_1 99 (after the console): the marker and what the arming
 *     found and left; if it refused, why, and the SoC reset through PSCI at
 *     once: an image without its watchdog must not run.
 *   POST_KERNEL 0: WDT0 mapped and fed once (the first-feed line, printed
 *     here, before any application thread), and a 1 s timer feeds it until
 *     CONFIG_YAKOGL_OK3572_C_LIFETIME_S of uptime. After that WDT0 resets
 *     the SoC within one period, also when the image hangs or a fatal error
 *     halts it (the timer stops with it).
 *
 * Addresses and fields (GPL sources: the facts with their lines, nothing
 * copied):
 *   WDT0 0x2c0c0000: Rockchip kernel develop-6.12 (470f9dccbdc4)
 *     arch/arm64/boot/dts/rockchip/rk3572.dtsi:5077-5083.
 *   Its counter clock tclk_wdt0 is xin24m (clk-rk3572.c:857-858), 24 MHz
 *     (rk3572.dtsi:271-275; the board's clk_summary reads 24 MHz).
 *   The CRU at 0x26090000 (rk3572.dtsi:2119-2121); pclk_wdt0 and tclk_wdt0
 *     are bits 1 and 2 of RK3572_CLKGATE_CON(17) (clk-rk3572.c:855-858),
 *     CLKGATE_CON(x) at 0x800 + 4x (drivers/clk/rockchip/clk.h:591), with
 *     GFLAGS: a set bit gates, the upper 16 bits are the write mask
 *     (clk-rk3572.c:355).
 *   uart0 0x2c130000, 32-bit registers 4 bytes apart (rk3572.dtsi:5166-5177).
 *   The DW_apb_wdt registers and fields: Zephyr's drivers/watchdog/wdt_dw.h
 *     (Apache-2.0), as driver/rust/src/ip/dw_wdt.rs lists them.
 *   PSCI SYSTEM_RESET, function 0x84000009 (Arm DEN0022, PSCI); the
 *     board's firmware reports PSCI 1.1 (its dmesg; the pre-study,
 *     docs/notes/pre-study-ok3572-c.md, section 1.1).
 *
 * A WDT0 timeout resets the whole SoC: the boot ROM starts again and the
 * boot chain runs from the DDR init into Linux, one period after the last
 * feed (ok3572_hello with wdt_proof.conf, run on the board;
 * docs/notes/ok3572-c-uboot-route.md).
 *
 * The marker (s_marker, printed at boot) says the watchdog is armed at boot
 * and with which bound.
 */
#include <zephyr/kernel.h>
#include <zephyr/init.h>
#include <zephyr/devicetree.h>
#include <zephyr/sys/device_mmio.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/util.h>
#include <zephyr/kernel/mm.h>
#include <zephyr/linker/section_tags.h>

#include "board_internal.h"
#include "el1_align.h"
#include "ok3572_c.h"

#define WDT0_NODE  DT_NODELABEL(wdt0)
#define WDT0_PHYS  0x2c0c0000u
#define WDT0_MAP   0x1000u
#define UART0_NODE DT_NODELABEL(uart0)
#define UART0_PHYS 0x2c130000u
#define CRU_PHYS   0x26090000u
#define TCLK_HZ    24000000u

/* RK3572_CLKGATE_CON(17) and its two WDT0 bits. */
#define CRU_GATE_WDT0  (CRU_PHYS + 0x800u + 4u * 17u)
#define GATE_PCLK_WDT0 BIT(1)
#define GATE_TCLK_WDT0 BIT(2)

/* DW_apb_wdt (wdt_dw.h). */
#define WDT_CR           0x00u
#define WDT_TORR         0x04u
#define WDT_CCVR         0x08u
#define WDT_CRR          0x0cu
#define WDT_COMP_PARAM_1 0xf4u
#define WDT_COMP_VERSION 0xf8u
#define WDT_COMP_TYPE    0xfcu
#define WDT_CR_EN        BIT(0)
#define WDT_CR_RMOD      BIT(1)
#define WDT_CR_RPL_MASK  (0x7u << 2)
#define PARAM1_HC_TOP    BIT(5)
#define PARAM1_FIX_TOP   BIT(6)
#define PARAM1_CNT_WIDTH(p) ((((p) >> 24) & 0x1fu) + 16u)
#define COMP_TYPE_VALUE  0x44570120u
#define CRR_RESTART_KEY  0x76u

/* 16550 line status (index 5, 4 bytes apart): the transmit holding register
 * is empty. */
#define UART_LSR      0x14u
#define UART_LSR_THRE BIT(5)

/* What the arming refused on (the record's `refusal`). */
enum wdt_refusal {
	REFUSED_NONE = 0,
	REFUSED_NOT_DW_WDT = 1,
	REFUSED_TOP_NOT_PROGRAMMABLE = 2,
	REFUSED_BAD_ARGUMENT = 3,
	REFUSED_NOT_ENABLED = 4,
	REFUSED_RMOD = 5,
	REFUSED_TOP_READ_BACK = 6,
	REFUSED_COUNTER_READ_BACK = 7,
	REFUSED_GATE = 16,
};

#define FLAG_WAS_RUNNING BIT(0)
#define FLAG_PCLK_OPENED BIT(1)
#define FLAG_TCLK_OPENED BIT(2)

BUILD_ASSERT(DT_NODE_HAS_STATUS(WDT0_NODE, okay), "ok3572_c.dts enables wdt0");
BUILD_ASSERT(DT_REG_ADDR(WDT0_NODE) == WDT0_PHYS, "WDT0 is at 0x2c0c0000");
BUILD_ASSERT(DT_PROP(WDT0_NODE, clock_frequency) == TCLK_HZ, "WDT0 counts on xin24m");
BUILD_ASSERT(!IS_ENABLED(CONFIG_WDT_DW), "WDT0 belongs to this file, not to Zephyr's wdt_dw");
BUILD_ASSERT(DT_REG_ADDR(UART0_NODE) == UART0_PHYS && DT_PROP(UART0_NODE, reg_shift) == 2,
	     "the raw lines write uart0's 32-bit registers at 0x2c130000");
BUILD_ASSERT(DT_SAME_NODE(DT_CHOSEN(zephyr_console), UART0_NODE),
	     "the raw lines and the console are the same UART");
BUILD_ASSERT(CONFIG_MP_MAX_NUM_CPUS == 1,
	     "z_arm64_el1_plat_init runs on every CPU that boots; WDT0 is armed there once");
/* k_mem_map's (and so device_map's) free virtual range runs from the
 * image's end to KERNEL_VM_BASE + KERNEL_VM_SIZE; the image may fill
 * zephyr,sram, so the virtual space must reach past it (ok3572_c_defconfig). */
BUILD_ASSERT(CONFIG_KERNEL_VM_BASE == CONFIG_SRAM_BASE_ADDRESS &&
		     (uint64_t)CONFIG_SRAM_SIZE * 1024u < (uint64_t)CONFIG_KERNEL_VM_SIZE,
	     "CONFIG_KERNEL_VM_SIZE must cover zephyr,sram and leave room for device_map");

/* The build-time marker: one line, the same in the image and on the UART. */
static const char s_marker[] =
	"yakogl-wdt: ok3572_c WDT0 armed at boot; top " STRINGIFY(CONFIG_YAKOGL_OK3572_C_WDT_TOP)
	"; lifetime_s " STRINGIFY(CONFIG_YAKOGL_OK3572_C_LIFETIME_S)
	"; load " STRINGIFY(CONFIG_SRAM_BASE_ADDRESS);

/* What the arming found and left; written with the MMU off, before z_prep_c
 * zeroes the BSS: so not in the BSS. */
struct wdt_arm {
	uint32_t comp_type;
	uint32_t param1;
	uint32_t version;
	uint32_t cr_found;
	uint32_t torr_found;
	uint32_t gate_found;
	uint32_t cr_now;
	uint32_t torr_now;
	uint32_t ccvr_now;
	uint32_t flags;
	uint32_t refusal;
	uint32_t period_ms;
};
static __noinit struct wdt_arm s_arm;

/* The state the image was entered in ("Order"): written by the two
 * plat_prep_c hooks below, before z_prep_c zeroes the BSS: so not in the
 * BSS. */
struct ok3572_c_entry {
	uint64_t el;
	uint64_t sctlr;
};
__noinit struct ok3572_c_entry ok3572_c_entry_state;

#define SCTLR_M BIT64(0)
#define SCTLR_C BIT64(2)
#define SCTLR_I BIT64(12)

/*
 * reset.S's plat_prep_c hooks (zephyr af17c0c8 arch/arm64/core/reset.S:
 * 69, :83): no stack yet, x23-x25 are reset.S's; x9 and x10 are free.
 */
__asm__(".pushsection .text.ok3572_c_plat_prep_c, \"ax\"\n"
	".global z_arm64_el2_plat_prep_c\n"
	".type z_arm64_el2_plat_prep_c, %function\n"
	"z_arm64_el2_plat_prep_c:\n"
	"	mrs x9, sctlr_el2\n"
	"	mov x10, #2\n"
	"	b 1f\n"
	".size z_arm64_el2_plat_prep_c, . - z_arm64_el2_plat_prep_c\n"
	".global z_arm64_el1_plat_prep_c\n"
	".type z_arm64_el1_plat_prep_c, %function\n"
	"z_arm64_el1_plat_prep_c:\n"
	"	mrs x9, sctlr_el1\n"
	"	mov x10, #1\n"
	"1:\n"
	"	adrp x11, ok3572_c_entry_state\n"
	"	add x11, x11, :lo12:ok3572_c_entry_state\n"
	"	stp x10, x9, [x11]\n"
	"	ret\n"
	".size z_arm64_el1_plat_prep_c, . - z_arm64_el1_plat_prep_c\n"
	".popsection\n");

static mm_reg_t s_wdt;
static volatile bool s_released;
static volatile uint32_t s_feeds;

/* The MMU-off helpers: inline, so that z_arm64_el1_plat_init calls nothing
 * (check_early_hooks.cmake). Physical addresses, 32-bit volatile accesses. */
static ALWAYS_INLINE uint32_t rd(uint32_t pa)
{
	return *(volatile uint32_t *)(uintptr_t)pa;
}

static ALWAYS_INLINE void wr(uint32_t pa, uint32_t v)
{
	*(volatile uint32_t *)(uintptr_t)pa = v;
}

static ALWAYS_INLINE void set(volatile uint32_t *field, uint32_t v)
{
	*field = v;
}

static ALWAYS_INLINE void raw_putc(char c)
{
	while ((rd(UART0_PHYS + UART_LSR) & UART_LSR_THRE) == 0u) {
	}
	wr(UART0_PHYS, (uint32_t)(uint8_t)c);
}

/* The raw lines' text, one byte load at a time: no copy, and no access wider
 * than its alignment. */
#define RAW_STR(s)                                                                                 \
	do {                                                                                       \
		for (unsigned int _i = 0; _i < sizeof(s) - 1u; _i++) {                             \
			raw_putc((s)[_i]);                                                         \
		}                                                                                  \
	} while (0)

static ALWAYS_INLINE void raw_hex(uint32_t v)
{
	for (int sh = 28; sh >= 0; sh -= 4) {
		uint32_t n = (v >> sh) & 0xfu;

		raw_putc((char)(n < 10u ? '0' + n : 'a' + n - 10u));
	}
}

/* Open one CRU gate: false when it still reads gated after the write. */
static ALWAYS_INLINE bool gate_open(uint32_t bit, uint32_t flag, uint32_t *flags)
{
	if ((rd(CRU_GATE_WDT0) & bit) == 0u) {
		return true;
	}
	/* the write-enable twin of the bit, the bit itself 0 (open) */
	wr(CRU_GATE_WDT0, bit << 16);
	if ((rd(CRU_GATE_WDT0) & bit) != 0u) {
		return false;
	}
	*flags |= flag;
	return true;
}

static ALWAYS_INLINE uint32_t wdt_arm_phys(uint32_t top, struct wdt_arm *a)
{
	uint32_t flags = 0;
	uint32_t comp_type, param1, cr_found, torr_found, cr_now, torr_now, ccvr_now;

	set(&a->comp_type, 0);
	set(&a->param1, 0);
	set(&a->version, 0);
	set(&a->cr_found, 0);
	set(&a->torr_found, 0);
	set(&a->cr_now, 0);
	set(&a->torr_now, 0);
	set(&a->ccvr_now, 0);
	set(&a->flags, 0);
	set(&a->period_ms, 0);
	set(&a->gate_found, rd(CRU_GATE_WDT0));

	/* The APB clock first: the block's registers need it. */
	if (!gate_open(GATE_PCLK_WDT0, FLAG_PCLK_OPENED, &flags) ||
	    !gate_open(GATE_TCLK_WDT0, FLAG_TCLK_OPENED, &flags)) {
		set(&a->flags, flags);
		set(&a->cr_now, rd(CRU_GATE_WDT0));
		return REFUSED_GATE;
	}

	/* Nothing is written to WDT0 before its identity and build are checked. */
	comp_type = rd(WDT0_PHYS + WDT_COMP_TYPE);
	param1 = rd(WDT0_PHYS + WDT_COMP_PARAM_1);
	cr_found = rd(WDT0_PHYS + WDT_CR);
	torr_found = rd(WDT0_PHYS + WDT_TORR);
	set(&a->comp_type, comp_type);
	set(&a->param1, param1);
	set(&a->cr_found, cr_found);
	set(&a->torr_found, torr_found);
	if ((cr_found & WDT_CR_EN) != 0u) {
		flags |= FLAG_WAS_RUNNING;
	}
	set(&a->flags, flags);
	if (comp_type != COMP_TYPE_VALUE) {
		return REFUSED_NOT_DW_WDT;
	}
	if ((param1 & PARAM1_FIX_TOP) == 0u || (param1 & PARAM1_HC_TOP) != 0u) {
		return REFUSED_TOP_NOT_PROGRAMMABLE;
	}
	if (top > 15u || 16u + top > PARAM1_CNT_WIDTH(param1)) {
		return REFUSED_BAD_ARGUMENT;
	}
	set(&a->version, rd(WDT0_PHYS + WDT_COMP_VERSION));

	/* TOP and TOP_INIT alike; system reset on the first timeout, the reset
	 * pulse length as found; a write of TOP counts from the next restart. */
	wr(WDT0_PHYS + WDT_TORR, top | (top << 4));
	wr(WDT0_PHYS + WDT_CR, (cr_found & WDT_CR_RPL_MASK) | WDT_CR_EN);
	wr(WDT0_PHYS + WDT_CRR, CRR_RESTART_KEY);

	cr_now = rd(WDT0_PHYS + WDT_CR);
	set(&a->cr_now, cr_now);
	if ((cr_now & WDT_CR_EN) == 0u) {
		return REFUSED_NOT_ENABLED;
	}
	if ((cr_now & WDT_CR_RMOD) != 0u) {
		return REFUSED_RMOD;
	}
	torr_now = rd(WDT0_PHYS + WDT_TORR);
	set(&a->torr_now, torr_now);
	if ((torr_now & 0xfu) != top) {
		return REFUSED_TOP_READ_BACK;
	}
	ccvr_now = rd(WDT0_PHYS + WDT_CCVR);
	set(&a->ccvr_now, ccvr_now);
	if ((uint64_t)ccvr_now > (1ull << (16u + top))) {
		return REFUSED_COUNTER_READ_BACK;
	}
	set(&a->period_ms, (uint32_t)((1ull << (16u + top)) * 1000u / TCLK_HZ));
	return REFUSED_NONE;
}

/*
 * The arming ("Order" above). Weak in Zephyr's arch/arm64/core/reset.c;
 * called at the end of z_arm64_el1_init with the MMU off.
 */
void z_arm64_el1_plat_init(void);
void z_arm64_el1_plat_init(void)
{
	uint32_t why;

	board_el1_allow_unaligned();
	RAW_STR("OK3572:A1 EL1, MMU off: arming WDT0\r\n");
	why = wdt_arm_phys(CONFIG_YAKOGL_OK3572_C_WDT_TOP, &s_arm);
	set(&s_arm.refusal, why);
	RAW_STR("OK3572:A2 WDT0 refusal ");
	raw_hex(why);
	RAW_STR(" CR ");
	raw_hex(s_arm.cr_now);
	RAW_STR("\r\n");
}

uint32_t ok3572_c_watchdog_period_ms(void)
{
	return s_arm.refusal == REFUSED_NONE ? s_arm.period_ms : 0u;
}

uint32_t ok3572_c_watchdog_deadline_ms(void)
{
	return CONFIG_YAKOGL_OK3572_C_LIFETIME_S * MSEC_PER_SEC;
}

static int64_t psci_system_reset(void)
{
	register uint64_t x0 __asm__("x0") = 0x84000009u;

	/* Every store before the reset complete first (the console's copy in
	 * the ramoops zone, ok3572_c_pstore.c). SMCCC: x0 in and out; x1-x3 may
	 * come back changed. */
	__asm__ volatile("dsb sy\n\tsmc #0" : "+r"(x0) : : "x1", "x2", "x3", "memory");
	return (int64_t)x0;
}

static FUNC_NORETURN void halt(void)
{
	(void)arch_irq_lock();
	for (;;) {
		__asm__ volatile("wfi");
	}
}

static int ok3572_c_wdt_report(void)
{
	const struct wdt_arm *a = &s_arm;

	printk("OK3572:B console up (uart0 through the ns16550 driver)\n");
	printk("%s\n", s_marker);
	printk("ok3572_c: entered at EL%u with SCTLR_EL%u 0x%016llx (MMU %s, D-cache %s, I-cache %s)\n",
	       (unsigned int)ok3572_c_entry_state.el, (unsigned int)ok3572_c_entry_state.el,
	       (unsigned long long)ok3572_c_entry_state.sctlr,
	       (ok3572_c_entry_state.sctlr & SCTLR_M) ? "on" : "off",
	       (ok3572_c_entry_state.sctlr & SCTLR_C) ? "on" : "off",
	       (ok3572_c_entry_state.sctlr & SCTLR_I) ? "on" : "off");
	if (a->refusal != REFUSED_NONE) {
		printk("ok3572_c: WDT0 arming FAILED (refusal %u): CLKGATE_CON(17) 0x%08x as found, "
		       "COMP_TYPE 0x%08x PARAM_1 0x%08x, CR 0x%08x TORR 0x%08x as found, read back "
		       "0x%08x, flags 0x%x: PSCI SYSTEM_RESET now\n",
		       a->refusal, a->gate_found, a->comp_type, a->param1, a->cr_found,
		       a->torr_found, a->cr_now, a->flags);
		printk("ok3572_c: PSCI SYSTEM_RESET returned %lld: halted with no watchdog; only the "
		       "power switch ends this\n",
		       (long long)psci_system_reset());
		halt();
	}
	printk("ok3572_c: WDT0 armed: CLKGATE_CON(17) 0x%08x as found, CR 0x%08x -> 0x%08x (%s), "
	       "TORR 0x%08x -> 0x%08x, CCVR 0x%08x, PARAM_1 0x%08x, version 0x%08x, flags 0x%x: "
	       "period %u ms (TOP %u), fed until %u s of uptime\n",
	       a->gate_found, a->cr_found, a->cr_now,
	       (a->flags & FLAG_WAS_RUNNING) ? "was running" : "was stopped", a->torr_found,
	       a->torr_now, a->ccvr_now, a->param1, a->version, a->flags, a->period_ms,
	       CONFIG_YAKOGL_OK3572_C_WDT_TOP, CONFIG_YAKOGL_OK3572_C_LIFETIME_S);
	printk(BOARD_WDOG_ARMED_LINE);
	return 0;
}
SYS_INIT(ok3572_c_wdt_report, PRE_KERNEL_1, 99);

/* The feeder's timer expires in the timer interrupt, and printk writes a
 * line one character at a time with no lock shared with a thread's printk
 * (CONFIG_PRINTK_SYNC is off on this one-CPU board): a line printed there
 * lands inside whatever line the running thread is writing. Its first-feed
 * line, printed at the first expiry (1000 ms of uptime), split dEQP result
 * lines on two rows at 02d37ba7 (tools/cts/log/
 * 2026-12-14-ok3572-gles2-S1a-02d37ba7, T6S1R10 and T6S1R12), which lost
 * their cases. So the feed path prints nothing: the first feed is made and
 * reported by ok3572_c_wdt_feed_start below, in the init thread before any
 * application thread or main() runs, and the timer only counts its feeds.
 * Its one line, when the feeding stops, is printed by feeding_stopped():
 * the run is over then (a release, or the lifetime's end, after which
 * WDT0 resets the SoC), so the line it may split is the last one.
 * check_early_hooks.cmake fails the link if feed_tick calls or jumps to a
 * console writer. */
static __noinline void feeding_stopped(int64_t now)
{
	printk("ok3572_c: feeding stopped at %lld ms after %u feeds (%s): WDT0 resets the SoC "
	       "within %u ms\n",
	       (long long)now, s_feeds, s_released ? "released" : "lifetime over",
	       s_arm.period_ms);
}

static void feed_tick(struct k_timer *t)
{
	int64_t now = k_uptime_get();

	if (s_released || now >= (int64_t)ok3572_c_watchdog_deadline_ms()) {
		k_timer_stop(t);
		feeding_stopped(now);
		return;
	}
	sys_write32(CRR_RESTART_KEY, s_wdt + WDT_CRR);
	s_feeds++;
}
static K_TIMER_DEFINE(s_feeder, feed_tick, NULL);

static int ok3572_c_wdt_feed_start(void)
{
	int64_t now;

	device_map(&s_wdt, WDT0_PHYS, WDT0_MAP, K_MEM_CACHE_NONE);
	now = k_uptime_get();
	sys_write32(CRR_RESTART_KEY, s_wdt + WDT_CRR);
	s_feeds = 1u;
	printk("yakogl-wdt: ok3572_c first feed at %lld ms\n", (long long)now);
	k_timer_start(&s_feeder, K_SECONDS(1), K_SECONDS(1));
	return 0;
}
SYS_INIT(ok3572_c_wdt_feed_start, POST_KERNEL, 0);

void ok3572_c_watchdog_release(void)
{
	s_released = true;
}

FUNC_NORETURN void ok3572_c_reset(const char *why)
{
	int64_t rc;

	s_released = true;
	printk("ok3572_c: %s: PSCI SYSTEM_RESET at %lld ms (%u feeds)\n", why,
	       (long long)k_uptime_get(), s_feeds);
	rc = psci_system_reset();
	printk("ok3572_c: PSCI SYSTEM_RESET returned %lld: waiting for WDT0 (%u ms period)\n",
	       (long long)rc, ok3572_c_watchdog_period_ms());
	halt();
}
