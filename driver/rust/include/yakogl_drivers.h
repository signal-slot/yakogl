/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * yakogl_drivers.h -- the C view of libyakogl_drivers.a (driver/rust/), for
 * the Zephyr shims in driver/drivers/<class>/.
 *
 * Hand-written. Every struct here has a #[repr(C)] twin in
 * driver/rust/src/env.rs or driver/rust/src/ffi.rs; the _Static_asserts at
 * the end pin the layout the Rust side asserts too (core::mem::offset_of!),
 * so either side moving a field stops the build. LP64 only (aarch64).
 *
 * Conventions: `cfg` points into dev->config (devicetree values), `data` into
 * dev->data (all mutable state; the Rust code has no statics), `env` at the
 * shim's struct yd_env. Errors are negative errno. Calls on one instance must
 * be serialised by the shim. Only integers and pointers cross: the Rust code
 * is built softfloat and runs at PRE_KERNEL_1 and in ISRs.
 */
#ifndef YAKOGL_DRIVERS_H
#define YAKOGL_DRIVERS_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The OS services a driver borrows. `bus` / `line` are indices the shim
 * defines for its own device. A service the device does not have is a stub
 * returning -ENOTSUP. Log levels are Zephyr's (1 ERR .. 4 DBG); `buf` is not
 * NUL-terminated. */
struct yd_env {
	void *ctx;
	void (*busy_wait_us)(void *ctx, uint32_t us);
	void (*sleep_ms)(void *ctx, uint32_t ms);
	void (*log)(void *ctx, uint32_t level, const uint8_t *buf, size_t len);
	int (*i2c_write)(void *ctx, uint32_t bus, const uint8_t *buf, size_t len);
	int (*i2c_write_read)(void *ctx, uint32_t bus, const uint8_t *wbuf, size_t wlen,
			      uint8_t *rbuf, size_t rlen);
	int (*gpio_set)(void *ctx, uint32_t line, uint32_t value);
};

/* Called by the Rust panic handler: log, flush, k_panic(). Never returns.
 * Defined by the Zephyr glue (driver/drivers/common/yd_zephyr.c). */
void yd_panic(const uint8_t *file, size_t file_len, uint32_t line) __attribute__((noreturn));

/* ---- i.MX PWM (ip::imx_pwm; yakogl,imx-pwm) ---------------------------- */

struct yd_imx_pwm_config {
	uint32_t ccm_root;   /* CCM ROOT[] index of the PWM clock root (ccm-root) */
	uint32_t ccm_gate;   /* CCM CCGR[] index of its clock gate (ccm-gate) */
};

struct yd_imx_pwm_data {
	uintptr_t pwm_base;  /* device_map() of the PWM block */
	uintptr_t ccm_base;  /* device_map() of the CCM */
	uint32_t rate_hz;    /* get_cycles_per_sec */
	uint32_t period;     /* the last request, for a debugger */
	uint32_t pulse;
	uint32_t flags;
};

int yd_imx_pwm_init(const struct yd_imx_pwm_config *cfg, struct yd_imx_pwm_data *data,
		    const struct yd_env *env);
int yd_imx_pwm_set_cycles(const struct yd_imx_pwm_config *cfg, struct yd_imx_pwm_data *data,
			  const struct yd_env *env, uint32_t channel, uint32_t period,
			  uint32_t pulse, uint32_t flags);
int yd_imx_pwm_get_cycles_per_sec(const struct yd_imx_pwm_config *cfg,
				  const struct yd_imx_pwm_data *data, uint32_t channel,
				  uint64_t *cycles);
/* Enabled with a clock selected, read from the hardware (health reports). */
bool yd_imx_pwm_is_enabled(const struct yd_imx_pwm_data *data);

/* ---- the result record writer (board::record; lib/board/common/record.c) --
 * The rules of the record (driver/rust/src/board/record.rs, Writer): the
 * sequence number, and breadcrumbs dropped once a result was stored. The C
 * side keeps one writer per image, zero-initialised, calls one of these and
 * stores out[0..3] in its sink when the call returns 1 (0: dropped). The
 * kinds are yakogl_record.h's YK_RECORD_KIND_*. Any context: no state but
 * the writer, no FP. */
struct yd_record_writer {
	uint8_t seq;
	uint8_t have_result;   /* 1 once a result record was stored */
	uint8_t pad[2];
	uint32_t progress_count;
};

int yd_record_result(struct yd_record_writer *w, uint32_t kind, uint32_t w1, uint32_t w2,
		     uint32_t w3, uint32_t out[4]);
int yd_record_result_tag(struct yd_record_writer *w, uint32_t kind, uint32_t tag, uint32_t w1,
			 uint32_t w2, uint32_t w3, uint32_t out[4]);
int yd_record_progress(struct yd_record_writer *w, uint32_t where, uint32_t uptime_ms,
		       uint32_t out[4]);
int yd_record_breadcrumb(struct yd_record_writer *w, uint32_t kind, uint32_t tag, uint32_t w1,
			 uint32_t w2, uint32_t w3, uint32_t out[4]);

/* ---- the record screen (board::record_screen; common/record_screen.c) ----
 * The console's last lines, drawn over the picture when a run ends: the
 * board's printk hook puts every character into the ring (all zero is the
 * empty ring), and the board draws it into the buffer on the screen. The
 * ring keeps the line being written and the 47 before it, 158 characters
 * of each, and the last complete line that began with "yk-record: ". */
#define YD_RECORD_SCREEN_LINES  48
#define YD_RECORD_SCREEN_COLS   158
#define YD_RECORD_SCREEN_GLYPHS 95 /* printable ASCII, 0x20.. */
#define YD_RECORD_SCREEN_FONT_H 16 /* a glyph: a byte per row, bit 7 leftmost */

struct yd_record_screen {
	uint8_t text[YD_RECORD_SCREEN_LINES][YD_RECORD_SCREEN_COLS];
	uint8_t len[YD_RECORD_SCREEN_LINES];
	uint8_t record[YD_RECORD_SCREEN_COLS];
	uint8_t record_len;
	uint8_t next;
	uint8_t count;
	uint8_t pad;
};

/* One console character (the low byte of c): '\n' ends the line, '\r' is
 * dropped. One call at a time on a ring; no draw during it. */
void yd_record_screen_put(struct yd_record_screen *r, uint32_t c);
/* Draw the screen over the width x height XRGB8888 picture at px (rows
 * stride_bytes apart, top row first): every pixel the background, then the
 * head_len characters at head on the first row, under it the newest lines
 * that fit (a long line continues on the next row), on the last rows the
 * last record line or "yk-record: none". Returns the console lines drawn;
 * 0 with nothing written when the picture holds no three rows of one
 * character; -EINVAL with nothing written for a null or unaligned pointer
 * or a stride that is no whole pixels. No put on r during the call. */
int yd_record_screen_draw(const struct yd_record_screen *r, uint32_t *px, uint32_t width,
			  uint32_t height, uint32_t stride_bytes,
			  const uint8_t (*font)[YD_RECORD_SCREEN_GLYPHS][YD_RECORD_SCREEN_FONT_H],
			  const char *head, size_t head_len);

/* kind GLMARK2's w1..w3 (record.rs glmark2_words, Glmark2Outcome): the
 * entries are indices in glmark2's benchmark list, YK_RECORD_GLMARK2_ENTRY_NONE
 * when there is none; why is a YK_RECORD_GLMARK2_WHY_*, which
 * yd_record_glmark2_why gives for one line glmark2 logged. */
struct yd_glmark2_outcome {
	uint32_t score;
	uint32_t flags;        /* YK_RECORD_GLMARK2_OFFSCREEN, YK_RECORD_GLMARK2_GL */
	uint32_t status;       /* YK_RECORD_STATUS_PASS / _FAIL */
	uint32_t ran, failed, unsupported;
	uint32_t failed_entry; /* the first failed entry */
	uint32_t why;          /* for failed_entry */
	uint32_t unsupported_entries[2];
	uint32_t w, h;
	/* stored only with YK_RECORD_GLMARK2_GL in flags: the GL core's
	 * yakogl_gl_errors_raised() and yakogl_incomplete_texture_draws() */
	uint32_t gl_errors;
	uint32_t incomplete_draws;
};

void yd_record_glmark2_words(const struct yd_glmark2_outcome *o, uint32_t out[3]);
uint32_t yd_record_glmark2_why(const char *line, size_t n);

/* kind GM_PAGE's w1..w3 (record.rs gm_page_words, GmScene): one page of a
 * glmark2 run's per-scene values, for a runner that keeps one record (the
 * i.MX8MP). tag = the selector's low byte (YK_RECORD_GM_SEL_F/_P0/_P1 <<
 * YK_RECORD_GM_SEL_T_SHIFT | the page or the scene); an F page takes up to
 * YK_RECORD_GM_PAGE_SCENES scenes, a P page one. Returns 0, or -EINVAL when
 * the tag names no page or the scenes do not fit it (out not written). */
struct yd_gm_scene {
	uint32_t fps;      /* upstream's FPS integer, or YK_RECORD_GM_FPS_FAILED / _UNSUPPORTED */
	uint32_t frames;
	uint32_t probe[5]; /* c, tl, tr, bl, br: RGBA, R in the top byte */
	uint32_t crc16, crc16q;
	uint32_t mean[3];  /* the grid's mean R, G, B */
	uint32_t black;    /* 1: every sampled pixel was black */
	uint32_t w, h;     /* the window; 0 x 0 when the readback failed */
};

int yd_record_gm_page_words(uint32_t tag, const struct yd_gm_scene *s, uint32_t n, uint32_t out[3]);

/* The block that ends a glmark2 run (board::glmark2_list): the score lines,
 * then the list, two entries a line ("glmark2-list: <entry> <name> <result>"),
 * then each distinct failure reason once with the entries that share it. It
 * fits the record screen over the benchmark's 800x600 window: lines of at
 * most YD_GM_LIST_COLS characters, at most YD_GM_BLOCK_ROWS of them, the
 * list part alone (end NULL: a run that ends inside an entry) at most
 * YD_GM_LIST_ROWS. yd_gm_list_block writes line k into out (cap bytes, no
 * newline, no NUL) and returns its length; 0 past the last line; -EINVAL for
 * a null list or out, an info or error null with a length, or more than
 * YD_GM_LIST_MAX entries. */
#define YD_GM_LIST_RAN         0 /* fps: upstream's FPS integer */
#define YD_GM_LIST_FAILED      1 /* why, and glmark2's error lines */
#define YD_GM_LIST_UNSUPPORTED 2
#define YD_GM_LIST_NO_END      3 /* the run ended inside the entry */
#define YD_GM_LIST_COLS        100
#define YD_GM_LIST_ROWS        24
#define YD_GM_BLOCK_ROWS       28
#define YD_GM_LIST_MAX         128

struct yd_gm_list_scene {
	const char *info;  /* upstream's Scene::info_string(): "[name] opt=val:...", "[name] <default>" */
	size_t info_len;
	const char *error; /* glmark2's first "Error: " line in the set-up and the line after it */
	size_t error_len;
	uint32_t entry;    /* the index in glmark2's benchmark list */
	uint32_t result;   /* YD_GM_LIST_* */
	uint32_t fps;
	uint32_t why;      /* YK_RECORD_GLMARK2_WHY_* */
};

struct yd_gm_end {
	uint32_t score, ran, failed, unsupported;
	uint32_t listed;     /* the benchmark list's entries */
	uint32_t w, h;
	uint32_t offscreen;  /* 1: --off-screen */
	uint32_t shown;      /* 1: the window was shown */
	uint32_t gpu_resets;
	uint32_t gl_errors, gl_recorded, incomplete_draws; /* the GL core's counters */
	uint32_t pass;       /* 1: no scene failed and the score is not 0 */
};

int yd_gm_list_block(const struct yd_gm_end *end, const struct yd_gm_list_scene *list, size_t n,
		     size_t k, char *out, size_t cap);

/* kind DISPLAY's w1..w3 (record.rs display_words, Display): the i.MX8MP
 * display chain while it scans a window. */
struct yd_record_display {
	uint32_t adopted;        /* 1: the LCDIF was already scanning */
	uint32_t pixel_clock_hz;
	uint32_t lane_rate_hz;   /* the DSI lane rate, 0 unknown */
	uint32_t irq_now;        /* the bridge's 0xE5 now, YK_RECORD_DISPLAY_IRQ_NOT_READ */
	uint32_t irq_at_start;   /* 0xE5 one ms after the video started, 0xff unchecked */
	uint32_t health;         /* IMX8MP_DISPLAY_HEALTH_* */
	uint32_t bpp_code;       /* CTRLDESCL0_5 bits 27:24 */
	uint32_t pitch;          /* bytes */
};

void yd_record_display_words(const struct yd_record_display *d, uint32_t out[3]);

/* The i.MX8MP samples' hold before the SoC reset (src/board/imx8mp.rs,
 * through src/ffi/board.rs), for driver/zephyr/lib/board/imx8mp/gc_sample.c.
 * Returns the seconds; *code (may be NULL) the code the hold carries, -1 none. */
struct yd_imx8mp_hold {
	uint32_t recorded;   /* 1: the verdict is in the result record */
	uint32_t failed;
	int32_t code;        /* the sample's own code, 0..63, or -1 */
	uint32_t gpu_resets;
	uint32_t pass_s, fail_s, step_s;
	uint32_t reset_base, reset_max;
};

uint32_t yd_imx8mp_hold_seconds(const struct yd_imx8mp_hold *h, int32_t *code);

/* The Raspberry Pi 4's framebuffer decisions (src/board/rpi4.rs, through
 * src/ffi/board.rs), for driver/zephyr/lib/board/rpi4/board_rpi4.c. */
struct yd_rpi4_fb {
	uint64_t phys;
	uint32_t width;  /* the screen's */
	uint32_t height; /* the screen's */
	uint32_t pitch;  /* bytes per row */
	uint32_t rows;   /* rows in memory: the virtual height */
};
/* The window format (GLES_NATIVE_FORMAT_*) for the pixel-order tag's response
 * code word and value, *order the order (0 BGR, 1 RGB); 0 when unanswered. */
uint32_t yd_rpi4_window_format(uint32_t code, uint32_t value, uint32_t *order);
/* 1: a w x h window can be a view into the framebuffer (SCANOUT_VIEW). */
int yd_rpi4_window_is_view(const struct yd_rpi4_fb *fb, uint32_t w, uint32_t h);
/* 1 and *row: the window at win_phys is a part of the view, shown from that
 * row (a pan when the screen is elsewhere); 0: it copies. */
int yd_rpi4_pan_row(const struct yd_rpi4_fb *fb, uint64_t win_phys, uint32_t w, uint32_t h,
		    uint32_t stride, uint32_t *row);

/* The same decisions with the board as a parameter (src/board/rpi_fb.rs):
 * board 4 or 5. The Pi 5 (BCM2712) shares struct yd_rpi4_fb. */
#define YD_RPI_SCANOUT_FMT_RGBX 0 /* R, G, B, X in memory */
#define YD_RPI_SCANOUT_FMT_BGRX 1 /* B, G, R, X in memory */
/* The ARM physical address of the mailbox's framebuffer address (the Pi 4
 * clears 0xc0000000, the Pi 5 keeps it); 0: no framebuffer. */
uint64_t yd_rpi_fb_phys(uint32_t board, uint32_t bus);
/* 1: a FRAMEBUFFER_ALLOCATE answer holds rows rows of width 32 bpp pixels. */
int yd_rpi_allocate_ok(uint32_t width, uint32_t rows, uint32_t pitch, uint32_t size);
/* 1 and *fb: the answer is a usable framebuffer (all checks above). */
int yd_rpi_fb_from_answer(uint32_t board, uint32_t bus, uint32_t width, uint32_t height,
			  uint32_t rows, uint32_t pitch, uint32_t size, struct yd_rpi4_fb *fb);
/* 1, *fb and the window format (GLES_NATIVE_FORMAT_*): the firmware's running
 * scanout plane can be adopted; fmt is YD_RPI_SCANOUT_FMT_*. */
int yd_rpi_adopt_scanout(uint64_t phys, uint32_t pitch, uint32_t width, uint32_t height,
			 uint32_t fmt, struct yd_rpi4_fb *fb, uint32_t *format);

/* ---- i.MX WDOG self-arm (ip::imx_wdog; gc_board gc_wdog_arm.c) ----------
 * One call at PRE_KERNEL_1: the WDOG clock root and gate on, then WDOG1 armed
 * for timeout_ms (whole 0.5 s steps, 0.5 s .. 128 s) from whatever state it
 * was in, serviced and read back. 0, -EIO when the WDOG refused (refusal says
 * why), -EINVAL for a bad argument. */

#define YD_IMX_WDOG_WAS_RUNNING  (1u << 0) /* WCR.WDE was set: an earlier stage started it */
#define YD_IMX_WDOG_CLEARED_PDE  (1u << 1) /* WMCR.PDE was set and is now clear */
#define YD_IMX_WDOG_ROOT_ENABLED (1u << 2) /* the CCM WDOG root was off and is now on */
#define YD_IMX_WDOG_GATE_OPENED  (1u << 3) /* the CCM WDOG1 gate was closed and is now open */

#define YD_IMX_WDOG_REFUSED_TIMEOUT       1 /* not a whole 0.5 s step in 0.5 .. 128 s */
#define YD_IMX_WDOG_REFUSED_PDE_STUCK     2 /* WMCR.PDE read back set after clearing */
#define YD_IMX_WDOG_REFUSED_NOT_ENABLED   3 /* WCR.WDE read back clear */
#define YD_IMX_WDOG_REFUSED_WT_READ_BACK  4 /* WCR.WT read back other than written */
#define YD_IMX_WDOG_REFUSED_WDT_READ_BACK 5 /* WCR.WDT asked for, read back clear */

struct yd_imx_wdog_arm {
	uint16_t wcr_found;   /* WCR as found, before any write */
	uint16_t wmcr_found;  /* WMCR as found */
	uint16_t wcr_now;     /* WCR read back (on a refusal: the read it is about) */
	uint16_t _pad;
	uint32_t flags;       /* YD_IMX_WDOG_* */
	uint32_t refusal;     /* 0 or YD_IMX_WDOG_REFUSED_* */
	uint32_t timeout_ms;  /* from the read-back WT; 0 on a refusal */
};

int yd_imx_wdog_arm(uintptr_t wdog_base, uintptr_t ccm_base, uint32_t timeout_ms,
		    uint32_t ext_reset, struct yd_imx_wdog_arm *out);

/* ---- NXP WDOG32 (ip::wdog32; the Verdin iMX95's verdin_imx95_wdog.c) -----
 * yd_wdog32_start: one call at PRE_KERNEL_1, interrupts off: the WDOG32 at
 * base (the glue's mapping of WDOG3, 0x42490000) unlocked and written with
 * Linux's CS for fsl,imx93-wdt (32-bit commands, LPO / 256 = 125 Hz,
 * UPDATE, WAIT, STOP; INT when ext_reset != 0) and EN, and TOVAL for
 * timeout_ms (whole 8 ms ticks, 8 ms .. 524.28 s). polls bounds the ULK wait
 * in reads of CS. It does not wait for CS.RCS: the configuration takes
 * effect when the block sets it, on the 125 Hz clock. out gets what was
 * found, flags and ulk_polls. 0, -EIO when the WDOG32 refused (refusal says
 * why: the timeout or the unlock), -EINVAL for a NULL out or base.
 * yd_wdog32_reconfigured: one read of CS: 1 when RCS is set, else 0. Any
 * context.
 * yd_wdog32_confirm: for the timeout_ms and ext_reset given to the start,
 * with arm as the start left it: wait for RCS (polls reads of CS at most, 1
 * is one look), refresh, read CS and TOVAL back; arm completed. 0, -EIO when
 * the WDOG32 refused (RCS not seen, a read-back), -EINVAL for a NULL arm or
 * base, an arm that holds a refusal, or a timeout the start refuses. Any
 * context.
 * yd_wdog32_refresh: one write of the refresh word to CNT. Any context. */

#define YD_WDOG32_WAS_RUNNING (1u << 0) /* CS.EN was set: an earlier stage started it */

#define YD_WDOG32_REFUSED_TIMEOUT         1 /* not a whole 8 ms tick in 8 ms .. 524.28 s */
#define YD_WDOG32_REFUSED_UNLOCK          2 /* CS.ULK did not show within the polls */
#define YD_WDOG32_REFUSED_RECONFIG        3 /* CS.RCS did not show within the polls */
#define YD_WDOG32_REFUSED_CS_READ_BACK    4 /* CS read back other than written */
#define YD_WDOG32_REFUSED_TOVAL_READ_BACK 5 /* TOVAL read back other than written */

struct yd_wdog32_arm {
	uint32_t cs_found;    /* CS as found, before any write */
	uint32_t toval_found; /* TOVAL as found */
	uint32_t cs_now;      /* CS read back by the confirm (on a refusal: the read it is about) */
	uint32_t toval_now;   /* TOVAL read back (0 when not read) */
	uint32_t flags;       /* YD_WDOG32_* */
	uint32_t refusal;     /* 0 or YD_WDOG32_REFUSED_* */
	uint32_t timeout_ms;  /* from the read-back TOVAL; 0 before the confirm and on a refusal */
	uint32_t ulk_polls;   /* reads of CS that saw ULK still clear (the start) */
	uint32_t rcs_polls;   /* reads of CS that saw RCS still clear (the confirm) */
};

int yd_wdog32_start(uintptr_t base, uint32_t timeout_ms, uint32_t ext_reset, uint32_t polls,
		    struct yd_wdog32_arm *out);
int yd_wdog32_reconfigured(uintptr_t base);
int yd_wdog32_confirm(uintptr_t base, uint32_t timeout_ms, uint32_t ext_reset, uint32_t polls,
		      struct yd_wdog32_arm *arm);
void yd_wdog32_refresh(uintptr_t base);

/* ---- The Verdin iMX95's record in the BBNSM GPR4..7 (soc::imx95::bbm,
 * ffi::imx95_bbm; the glue is verdin_imx95_record.c) --------------------------
 * yd_imx95_bbm_record_store: the record's four words w[0..3] into GPR4..7
 * over the System Manager's BBM protocol (0x81, BBM_GPR_SET 0x3), through
 * scmi (verdin_imx95_scmi.h's form: the command out, the whole reply in, its
 * length or a negative errno): GPR4 cleared first, then w1..w3 into
 * GPR5..7, then w0 into GPR4. yd_imx95_bbm_record_load: GPR4..7 into w
 * (BBM_GPR_GET 0x4). 0; -EIO when a message was not answered with SUCCESS
 * (out says which); -EINVAL for a NULL argument (nothing sent). */
#define YD_IMX95_BBM_RECORD_GPR 4 /* soc::imx95::bbm::RECORD_GPR: w0's GPR */

struct yd_imx95_bbm {
	uint32_t gpr;       /* the GPR whose message failed */
	uint32_t msg;       /* 3 BBM_GPR_SET, 4 BBM_GPR_GET */
	int32_t rc;         /* the transport's errno, else 0 */
	int32_t status;     /* the SM's SCMI status of a refusal, else 0 */
	uint32_t malformed; /* 1: the reply did not answer the command */
};
_Static_assert(sizeof(struct yd_imx95_bbm) == 20, "ffi::imx95_bbm YdImx95Bbm");
_Static_assert(offsetof(struct yd_imx95_bbm, rc) == 8, "ffi::imx95_bbm YdImx95Bbm");

int yd_imx95_bbm_record_store(int (*scmi)(const uint8_t *tx, size_t tx_len, uint8_t *rx,
					  size_t rx_cap),
			      const uint32_t w[4], struct yd_imx95_bbm *out);
int yd_imx95_bbm_record_load(int (*scmi)(const uint8_t *tx, size_t tx_len, uint8_t *rx,
					 size_t rx_cap),
			     uint32_t w[4], struct yd_imx95_bbm *out);

/* ---- RK3588 board glue (ip::dw_wdt, soc::rk3588, aarch64; nanopc_t6.c) ----
 * yd_dw_wdt_arm: WDT0's two CRU gates opened (CLKGATE_CON(15) bits 0, 1),
 * then the DW_apb_wdt armed for the period of `top` (2^(16 + top) cycles of
 * 24 MHz, top 0..15) to reset the system on its first timeout, restarted and
 * read back. 0, -EIO when it refused (refusal
 * says why), -EINVAL for a bad argument. yd_dw_wdt_feed restarts it.
 * yd_gic_cpuif_reset: this CPU's GICv3 CPU interface as Zephyr's GICv3 init
 * assumes it: ICC_BPR1_EL1 0, ICC_CTLR_EL1.EOImode 0, every implemented
 * ICC_AP1Rn_EL1 0 (no active priority left by the kernel before us); nothing
 * when ICC_SRE_EL1.SRE is clear. What it found and did in *out
 * (aarch64::gic_cpuif_reset).
 * yd_gic_active_reset: every interrupt left Active at the GICv3 distributor
 * (gicd) and at this CPU's redistributor deactivated: the redistributor is
 * found in the region gicr, gicr_size (stride gicr_stride, 0 for the
 * architecture's step) by MPIDR_EL1's affinity; the ISACTIVER words are read,
 * every ICACTIVER word written all ones, the ISACTIVER words read again.
 * What it found and did in *out (aarch64::gic_active_reset).
 * yd_psci_system_reset: returns only when the firmware did not reset, with
 * the PSCI return code.
 * yd_t6_feed_verdict: whether the feeder's tick at uptime now_ms feeds WDT0
 * (YD_T6_FEED_YES) or which cause stops it; alive_at_ms is the uptime of the
 * sample's last t6_watchdog_feed(), negative before its first. */

#define YD_DW_WDT_WAS_RUNNING (1u << 0) /* WDT_CR.WDT_EN was set: an earlier stage started it */
#define YD_DW_WDT_PCLK_OPENED (1u << 1) /* the PCLK_WDT0 gate was closed and is now open */
#define YD_DW_WDT_TCLK_OPENED (1u << 2) /* the TCLK_WDT0 gate was closed and is now open */

#define YD_DW_WDT_REFUSED_NOT_DW_WDT    1  /* WDT_COMP_TYPE is not 0x44570120 */
#define YD_DW_WDT_REFUSED_TOP_FIXED     2  /* no fixed tops, or TOP hard-coded */
#define YD_DW_WDT_REFUSED_ARGUMENT      3  /* top > 15, wider than the counter, or 0 Hz */
#define YD_DW_WDT_REFUSED_NOT_ENABLED   4  /* WDT_CR.WDT_EN read back clear */
#define YD_DW_WDT_REFUSED_RMOD          5  /* WDT_CR.RMOD read back set (interrupt first) */
#define YD_DW_WDT_REFUSED_TOP_READ_BACK 6  /* WDT_TORR.TOP read back other than written */
#define YD_DW_WDT_REFUSED_COUNTER       7  /* WDT_CCVR above the period after the restart */
#define YD_DW_WDT_REFUSED_GATE          16 /* a CRU gate read back closed after opening */

struct yd_dw_wdt_arm {
	uint32_t comp_type;  /* WDT_COMP_TYPE */
	uint32_t param1;     /* WDT_COMP_PARAM_1 */
	uint32_t version;    /* WDT_COMP_VERSION */
	uint32_t cr_found;   /* WDT_CR as found, before any write */
	uint32_t torr_found; /* WDT_TORR as found */
	uint32_t cr_now;     /* WDT_CR read back (on a refusal: the read it is about) */
	uint32_t torr_now;   /* WDT_TORR read back */
	uint32_t ccvr_now;   /* WDT_CCVR right after the restart */
	uint32_t flags;      /* YD_DW_WDT_* */
	uint32_t refusal;    /* 0 or YD_DW_WDT_REFUSED_* */
	uint32_t period_ms;  /* the period now counting, rounded down; 0 on a refusal */
};

int yd_dw_wdt_arm(uintptr_t wdt_base, uintptr_t cru_base, uint32_t top, struct yd_dw_wdt_arm *out);
void yd_dw_wdt_feed(uintptr_t wdt_base);

#define YD_GIC_CPUIF_RESET     (1u << 0) /* SRE was set: the registers were read and reset */
#define YD_GIC_EOIMODE_CLEARED (1u << 1) /* EOImode was 1 (split mode) and is now 0 */

struct yd_gic_cpuif_reset {
	uint64_t sre;          /* ICC_SRE_EL1 as found */
	uint64_t ctlr_found;   /* ICC_CTLR_EL1 as found; 0 with SRE clear */
	uint64_t ap1r0_found;  /* ICC_AP1R0_EL1 as found: a bit set is an active priority */
	uint64_t bpr1_found;   /* ICC_BPR1_EL1 as found */
	uint32_t ap1r_cleared; /* how many ICC_AP1Rn_EL1 were written 0 (PRIbits) */
	uint32_t flags;        /* YD_GIC_* */
};
_Static_assert(sizeof(struct yd_gic_cpuif_reset) == 40, "rk3588.rs pins it");
_Static_assert(offsetof(struct yd_gic_cpuif_reset, ap1r_cleared) == 32, "rk3588.rs pins it");

void yd_gic_cpuif_reset(struct yd_gic_cpuif_reset *out);

#define YD_GIC_RDIST_FOUND   (1u << 0) /* this CPU's redistributor was found */
#define YD_GIC_RDIST_WAKE_TIMEOUT (1u << 1) /* matched, did not wake: ChildrenAsleep still set */
#define YD_GIC_ACTIVE_LISTED 8         /* the INTIDs listed in intids[] at most */

struct yd_gic_active_reset {
	uint64_t gicr_typer;    /* this CPU's GICR_TYPER; the last one read when none matched */
	uint32_t gicd_typer;    /* GICD_TYPER */
	uint32_t aff;           /* MPIDR_EL1's affinity as GICR_TYPER[63:32] holds it */
	uint32_t frames;        /* the GICR_TYPER read in the walk */
	uint32_t rd_offset;     /* RD_base - gicr of the one found; 0 when none */
	uint32_t isactiver0;    /* GICR_ISACTIVER0 as found (SGIs and PPIs); 0 when none */
	uint32_t spi_words;     /* GICD_ISACTIVERn words 1..ITLinesNumber */
	uint32_t eppi_words;    /* extended PPI words (GICR_TYPER.PPInum 1 or 2) */
	uint32_t espi_words;    /* GICD_ISACTIVERnE words (GICD_TYPER.ESPI) */
	uint32_t words_cleared; /* ICACTIVER words written all ones */
	uint32_t active;        /* INTIDs Active as found */
	uint32_t intids[YD_GIC_ACTIVE_LISTED]; /* the first of them, the lowest first */
	uint32_t still_active;  /* INTIDs Active when read again after the clear */
	uint32_t flags;         /* YD_GIC_RDIST_FOUND, YD_GIC_RDIST_WAKE_TIMEOUT */
};
_Static_assert(sizeof(struct yd_gic_active_reset) == 88, "rk3588.rs pins it");
_Static_assert(offsetof(struct yd_gic_active_reset, intids) == 48, "rk3588.rs pins it");
_Static_assert(offsetof(struct yd_gic_active_reset, flags) == 84, "rk3588.rs pins it");

void yd_gic_active_reset(uintptr_t gicd, uintptr_t gicr, uintptr_t gicr_size, uintptr_t gicr_stride,
			 struct yd_gic_active_reset *out);
int yd_psci_system_reset(void);

#define YD_T6_FEED_YES           0 /* feed */
#define YD_T6_FEED_RELEASED      1 /* t6_reset_to_linux() ended the run */
#define YD_T6_FEED_LIFETIME_OVER 2 /* uptime >= the deadline */
#define YD_T6_FEED_NO_PROGRESS   3 /* the last t6_watchdog_feed() is older than the alive window */

uint32_t yd_t6_feed_verdict(int64_t now_ms, int64_t alive_at_ms, bool released, uint32_t deadline_ms,
			    uint32_t alive_ms);

/* What the board's start sets up itself on every route
 * (board::nanopc_t6_pins over soc::rk3588_pinctrl; the tables cite Linux
 * v6.18's device trees). ioc maps the IOC (0xfd5f0000, 0x10000 bytes),
 * gpio4 GPIO bank 4 (0xfec50000, 0x100 bytes).
 * yd_t6_usb_vbus_on: the USB Type-A ports' 5 V switch (vbus5v0_usb,
 * GPIO4_B0): the pin a GPIO with no pull, output level high, then direction
 * output; level is GPIO4_B0 read back from EXT_PORT.
 * yd_t6_hdmi0_pins: the HDMI0 pins CEC (GPIO4_C1), hot-plug (GPIO1_A5), SCL
 * (GPIO4_B7), SDA (GPIO4_C0) function 5 with no pull, SCL drive level 5 and
 * SDA 1 with schmitt on; level is 0.
 * Both: every word written once read before and once after the writes, in
 * the order of its first write; 0, -EIO when a field reads back other than
 * written (bit i of differ for word i) or the 5 V pin is not high, -EINVAL
 * for a null out. Writing them again over Linux's state changes nothing. */
#define YD_T6_PINS_WORDS 10 /* the words a struct yd_t6_pins holds */

struct yd_t6_pins {
	uint32_t count;  /* the words written */
	uint32_t differ; /* bit i: a field of word i read back other than written */
	uint32_t level;  /* yd_t6_usb_vbus_on: GPIO4_B0's level after the writes */
	uint32_t phys[YD_T6_PINS_WORDS];  /* each word's physical address */
	uint32_t found[YD_T6_PINS_WORDS]; /* the word before the writes */
	uint32_t now[YD_T6_PINS_WORDS];   /* the word after them */
};
_Static_assert(sizeof(struct yd_t6_pins) == 132, "rk3588.rs pins it");
_Static_assert(offsetof(struct yd_t6_pins, now) == 92, "rk3588.rs pins it");

int yd_t6_usb_vbus_on(uintptr_t ioc, uintptr_t gpio4, struct yd_t6_pins *out);
int yd_t6_hdmi0_pins(uintptr_t ioc, struct yd_t6_pins *out);

/* ---- Allwinner H618 board glue (soc::h618, gpu::mali::jm; orangepi_zero2w) --
 * Bases are the image's device_map() of each block; the physical addresses
 * are below. The watchdog entries take its base; any context.
 * yd_h618_wdt_arm: the interval (seconds 1-16; more is 16), a restart, the
 * system-reset function, the enable; returns the MODE word written last.
 * yd_h618_wdt_feed: one write of the restart word. yd_h618_wdt_stop: MODE 0.
 * yd_h618_wdt_alive: that write and 1 while uptime_ms is below lifetime_s
 * seconds; then 0, no write. lifetime_s 0: 1, no write.
 * yd_h618_gpu_up: the GPU's power domain on, PLL_GPU at 432 MHz and locked,
 * the reset deasserted, gpu0 at 216 MHz, the bus gate open; no GPU register
 * touched. 0 (out->on 1), -EIO (the PLL did not lock; refusal), -EINVAL.
 * yd_h618_gpu_up_432: the same with gpu0 at 432 MHz, for a supply that
 * yd_h618_gpu_rail found high enough. yd_h618_gpu_rail: the GPU's supply, the
 * PMIC's DCDC1, read over r_i2c; the PMIC is not written; about 2 ms, at most
 * 21 ms on a bus that does nothing; thread context. 0, -EIO (refusal), -EINVAL.
 * With the mali feature: yd_h618_gpu_ident reads the job manager's identity
 * with no write (after yd_h618_gpu_up returned 0); yd_h618_gpu_probe is the
 * job manager's bring-up (identity, refused before any write unless a G31;
 * soft reset, hard reset after its timeout; the G31's quirk writes; L2,
 * shader cores, tiler; job and MMU interrupts masked and cleared): 0, -EIO
 * (out->stop), -EINVAL. yd_h618_gpu_tri, after it returned 0: an address
 * space (stage 3), a write-value job (4), pf_tri's triangle (5), up to
 * last_stage; every step is given to step() before it runs and told in
 * line()s. 0, the number of the step that failed (31-54,
 * board::orangepi_zero2w_tri), -EINVAL. yd_h618_gpu_off: jobs stopped, AS0
 * disabled, the GPU reset, then gated, held in reset and powered off; only
 * after yd_h618_gpu_up returned 0. Bounded, any context. 0, -EINVAL.
 * yd_h618_tri_differing: the target's pixels that are not Linux's picture, read
 * again with no job running. yd_h618_tri_enlarge: the target, each pixel a
 * square, in the middle of a framebuffer of a YD_H618_DISP_* mode, XRGB8888, on
 * a colour (0xRRGGBB), written (write 0: not) and read back: the pixels that
 * read wrong. Both: ~0 for a bad argument. */
#define YD_H618_GPU_PHYS  0x01800000u /* 0x40000 bytes */
#define YD_H618_CCU_PHYS  0x03001000u
#define YD_H618_R_PIO_PHYS 0x07022000u
#define YD_H618_R_TWI_PHYS 0x07081400u /* 0x400 bytes, its page 0x07081000 */
#define YD_H618_WDT_PHYS  0x030090a0u /* 0x20 bytes */
#define YD_H618_PRCM_PHYS 0x07010000u /* the PRCM; the GPU domain word at +0x254 */

#define YD_H618_GPU_UP_PLL_NO_LOCK 1

#define YD_H618_MODEL_NONE 0
#define YD_H618_MODEL_G31  1

#define YD_H618_PROBE_STOP_NONE        0
#define YD_H618_PROBE_STOP_UNSUPPORTED 1 /* GPU_ID is no G31: nothing written */
#define YD_H618_PROBE_STOP_RESET       2 /* refusal: YD_H618_MALI_* (detail: GPU_INT_RAWSTAT) */
#define YD_H618_PROBE_STOP_POWER       3 /* refusal: YD_H618_MALI_* (detail: *_PWRTRANS or *_READY) */

/* refusal of a probe stop (gpu::mali::MaliRefusal) */
#define YD_H618_MALI_L2_TRANS_TIMEOUT     2
#define YD_H618_MALI_L2_READY_TIMEOUT     3
#define YD_H618_MALI_HARD_RESET_TIMEOUT   11
#define YD_H618_MALI_SHADER_TRANS_TIMEOUT 12
#define YD_H618_MALI_SHADER_READY_TIMEOUT 13
#define YD_H618_MALI_TILER_TRANS_TIMEOUT  14
#define YD_H618_MALI_TILER_READY_TIMEOUT  15

struct yd_h618_bases {
	uintptr_t ccu;
	uintptr_t prcm;
};

struct yd_h618_gpu_up {
	uint32_t on;
	uint32_t refusal;
	uint32_t ppu_before, pll_before, gpu0_before, bgr_before; /* as found */
	uint32_t lock_us;
	uint32_t pll, gpu0, bgr; /* as left */
	uint32_t hz;             /* the GPU clock made, 0 when not on */
};

struct yd_h618_gpu_rail {
	uint32_t mv;                       /* DCDC1's setting, 0 for none */
	uint32_t control, output, version; /* registers 0x13, 0x10 (bit 0: on), 0x03 */
	uint32_t full_rate;                /* 1: on, and high enough for 432 MHz */
	uint32_t refusal;                  /* 0 read; 1 the bus's clock, 2 the bus, 3 the PMIC */
	uint32_t detail; /* the clock's register; the step << 8 | the status (0xff: no end),
			  * ip::sunxi_twi; the version */
};

struct yd_h618_gpu_ident {
	uint32_t gpu_id, l2_features, core_features, tiler_features, mem_features, mmu_features;
	uint32_t as_present, js_present;
	uint32_t thread_max_threads, thread_max_workgroup_size, thread_max_barrier_size;
	uint32_t thread_features, thread_tls_alloc, coherency_features, afbc_features;
	uint32_t texture_features[4];
	uint32_t js_features[3];
	uint32_t shader_present[2], tiler_present[2], l2_present[2], stack_present[2]; /* lo, hi */
	uint32_t model; /* YD_H618_MODEL_* */
};

struct yd_h618_gpu_probe {
	uint32_t stop;          /* YD_H618_PROBE_STOP_* */
	uint32_t refusal;       /* YD_H618_MALI_* */
	uint32_t detail[2];     /* lo, hi */
	uint32_t soft_reset_us; /* 0xffffffff: did not complete */
	uint32_t hard_reset_us; /* 0xffffffff: did not run or did not complete */
	uint32_t shader_config; /* as written; 0xffffffff: not written */
	uint32_t tiler_config_read, tiler_config;
	uint32_t ready[3];      /* L2_READY, SHADER_READY, TILER_READY (lo) */
	struct yd_h618_gpu_ident ident; /* read after the reset */
};

#define YD_H618_TRI_ARENA_BYTES 0x0101b000u

/* The render target in the arena: linear, bytes R, G, B, A, no AFBC; its first
 * line is GL's bottom one. */
#define YD_H618_TRI_TARGET_OFFSET 0x00017000u
#define YD_H618_TRI_TARGET_BYTES  0x00004000u
#define YD_H618_TRI_TARGET_WIDTH  64
#define YD_H618_TRI_TARGET_HEIGHT 64
#define YD_H618_TRI_TARGET_PITCH  256

#define YD_H618_TRI_FORMAT_LPAE    0 /* Mali LPAE, as Linux's panfrost on this SoC */
#define YD_H618_TRI_FORMAT_AARCH64 1 /* AArch64 4K, as Arm's kbase */

struct yd_h618_tri {
	uint8_t *arena;      /* YD_H618_TRI_ARENA_BYTES, 4 KiB aligned, uncached */
	uint64_t arena_pa;
	uint32_t format;     /* YD_H618_TRI_FORMAT_* */
	uint32_t last_stage; /* 3, 4 or 5 */
	void (*step)(uint32_t step);
	void (*line)(const char *line); /* without its end of line */
	void (*delay_us)(uint32_t us);
	uint32_t *trace;     /* 4 uncached words, or NULL: the GPU accesses begun, the last one's
			      * offset (bit 31: a write), its value, the accesses completed */
};

struct yd_h618_quiet {
	uint32_t js_before; /* JOB_INT_JS_STATE before the stops */
	uint32_t js_after;  /* and after them: not 0, a slot did not stop */
	uint32_t as_status; /* AS_STATUS when AS0 could not be disabled, else ~0 */
	uint32_t reset_raw; /* GPU_INT_RAWSTAT when neither reset completed, else ~0 */
};

_Static_assert(sizeof(struct yd_h618_tri) == 56, "struct yd_h618_tri");
_Static_assert(sizeof(struct yd_h618_quiet) == 16, "struct yd_h618_quiet");
_Static_assert(sizeof(struct yd_h618_gpu_up) == 44, "struct yd_h618_gpu_up");
_Static_assert(sizeof(struct yd_h618_gpu_rail) == 28, "struct yd_h618_gpu_rail");
_Static_assert(sizeof(struct yd_h618_gpu_ident) == 124, "struct yd_h618_gpu_ident");
_Static_assert(sizeof(struct yd_h618_gpu_probe) == 172, "struct yd_h618_gpu_probe");

uint32_t yd_h618_wdt_arm(uintptr_t base, uint32_t seconds);
void yd_h618_wdt_feed(uintptr_t base);
int yd_h618_wdt_alive(uintptr_t base, uint64_t uptime_ms, uint32_t lifetime_s);
void yd_h618_wdt_stop(uintptr_t base);
int yd_h618_gpu_up(const struct yd_h618_bases *b, void (*delay_us)(uint32_t), struct yd_h618_gpu_up *out);
int yd_h618_gpu_up_432(const struct yd_h618_bases *b, void (*delay_us)(uint32_t), struct yd_h618_gpu_up *out);
int yd_h618_gpu_rail(uintptr_t prcm, uintptr_t r_pio, uintptr_t r_twi, void (*delay_us)(uint32_t),
		     struct yd_h618_gpu_rail *out);
int yd_h618_gpu_ident(uintptr_t gpu, struct yd_h618_gpu_ident *out);
int yd_h618_gpu_probe(uintptr_t gpu, void (*delay_us)(uint32_t), struct yd_h618_gpu_probe *out);
int yd_h618_gpu_tri(uintptr_t gpu, const struct yd_h618_tri *t);
uint32_t yd_h618_tri_differing(const struct yd_h618_tri *t);
uint32_t yd_h618_tri_enlarge(const uint8_t *target, uint32_t mode, uint32_t *fb, uint32_t background, uint32_t write);
int yd_h618_gpu_off(const struct yd_h618_bases *b, uintptr_t gpu, void (*delay_us)(uint32_t), uint32_t *trace,
		    struct yd_h618_quiet *out);

/* The Zephyr OSAL of the job-manager Mali (src/osal/zephyr_mali_jm.c), its
 * logic: ffi::h618_osal over board::orangepi_zero2w_osal. One call at a time,
 * with interrupts locked, so that yd_h618_osal_irq runs between two of them.
 * yd_h618_osal_up, after yd_h618_gpu_up returned 0: the job manager's
 * bring-up, page tables for the heap and the carve-out, AS0. 0, -EIO
 * (out->stop), -EINVAL. Then the ops of struct osal_ops: alloc (exec: a
 * buffer of programs), free (held until the kicks that may read it have run),
 * map_phys (a range inside the carve-out), submit (the fence; the kick runs or
 * waits behind one that does; -EAGAIN: one runs and one waits, so wait for
 * yd_h618_osal_oldest and ask again; -EIO: the GPU is dead), poll (one look:
 * 0 complete, 1 not yet, -EIO the kick was lost, yd_h618_osal_fault; it
 * restarts a GPU that failed), completed, oldest (0: no kick outstanding),
 * irq_on and irq (the job interrupt: on at the GPU; its handler, 0: turn the
 * line off for good), frame_open, and what the queries answer:
 * yd_h618_osal_gpu (GPU_ID, TILER_FEATURES, CORE_FEATURES), _heap. yd_h618_osal_shutdown leaves the power on. */
struct osal_gpu_mem; /* include/gles_osal.h */

/* The pages of tables a heap and a carve-out take, for a static's size. */
#define YD_H618_OSAL_TABLE_PAGES(heap, carve) (3u + ((heap) + 0x1fffffu) / 0x200000u + \
					       ((carve) + 0x1fffffu) / 0x200000u)
#define YD_H618_OSAL_HEAP_MAX  0x08000000u
#define YD_H618_OSAL_CARVE_MAX 0x10000000u

#define YD_H618_OSAL_STOP_NONE   0
#define YD_H618_OSAL_STOP_MEMORY 1 /* a size or an address in struct yd_h618_osal_mem */
#define YD_H618_OSAL_STOP_PROBE  2 /* probe says where */
#define YD_H618_OSAL_STOP_TABLES 3 /* a mapping was refused */
#define YD_H618_OSAL_STOP_MMU    4 /* AS_STATUS stayed active (detail) */

struct yd_h618_osal_mem { /* every area whole pages, uncached for the CPU */
	void *tables;
	uint64_t tables_pa;
	uint64_t table_pages;
	uint64_t heap_pa;
	uint64_t heap_bytes;
	void *carve;
	uint64_t carve_pa;
	uint64_t carve_bytes;
	uint64_t window_bytes; /* the carve-out's last, never allocated */
};

struct yd_h618_osal_up {
	uint32_t stop;
	uint32_t detail;
	struct yd_h618_gpu_probe probe;
};

struct yd_h618_osal_threads { /* struct osal_mali_threads */
	uint32_t max_threads;
	uint32_t tls_alloc;
	uint64_t shader_present;
};

struct yd_h618_osal_counts { /* pairs: the fragment slot, the vertex/tiler slot */
	uint64_t kicks, lost;
	uint64_t total_us[2];
	uint32_t last_us[2];
	uint32_t chains[2];
	uint32_t live_pages, live_pages_high, held_pages, refused_frees;
	uint32_t restarts, dead;
	uint64_t idle_us;               /* the GPU without a kick, after the first */
	uint32_t overlapped;            /* kicks submitted while another ran */
	uint32_t ends_irq, ends_poll;   /* chains whose end the interrupt saw, a call saw */
	uint32_t spurious, irq_on, reserved;
};

struct yd_h618_osal_fault {
	uint64_t kick; /* 0: none failed */
	uint64_t head, tail, mmu_address;
	uint32_t slot, js_status; /* 1 vertex/tiler, 0 fragment; JS_STATUS */
	uint32_t mmu_raw, mmu_status; /* MMU_INT_RAWSTAT, AS_FAULTSTATUS */
	uint32_t timed_out, busy, waited_us, reserved;
	uint32_t header[8]; /* the job header at head */
};

_Static_assert(sizeof(struct yd_h618_osal_mem) == 72, "struct yd_h618_osal_mem");
_Static_assert(sizeof(struct yd_h618_osal_up) == 180, "struct yd_h618_osal_up");
_Static_assert(sizeof(struct yd_h618_osal_threads) == 16, "struct yd_h618_osal_threads");
_Static_assert(sizeof(struct yd_h618_osal_counts) == 104, "struct yd_h618_osal_counts");
_Static_assert(sizeof(struct yd_h618_osal_fault) == 96, "struct yd_h618_osal_fault");

int yd_h618_osal_up(uintptr_t gpu, const struct yd_h618_osal_mem *mem, void (*delay_us)(uint32_t),
		    uint64_t (*now_us)(void), uint32_t *trace, struct yd_h618_osal_up *out);
int yd_h618_osal_alloc(size_t size, uint32_t exec, struct osal_gpu_mem *out);
int yd_h618_osal_free(struct osal_gpu_mem *mem);
int yd_h618_osal_map_phys(uint64_t phys, size_t size, struct osal_gpu_mem *out);
int64_t yd_h618_osal_submit(uint64_t vertex_tiler, uint64_t fragment);
int yd_h618_osal_poll(int64_t fence);
int64_t yd_h618_osal_completed(void);
int64_t yd_h618_osal_oldest(void);
void yd_h618_osal_irq_on(void);
uint32_t yd_h618_osal_irq(void);
void yd_h618_osal_frame_open(uint32_t open);
int yd_h618_osal_gpu(uint32_t words[3], struct yd_h618_osal_threads *threads);
int yd_h618_osal_heap(uint64_t *gpu, uint64_t *bytes);
int yd_h618_osal_counts(struct yd_h618_osal_counts *out);
int yd_h618_osal_fault(struct yd_h618_osal_fault *out);
int yd_h618_osal_shutdown(void);

/* The HDMI output (ffi::h618_display over soc::h618_display_chain; the probes
 * opi_disp_*). The image first maps every range of YD_H618_DISP_PAGES at its
 * physical address, device memory. Every register access is preceded by a look
 * at the block's gates in the CCU; a closed block's is not made.
 * yd_h618_disp_census: which blocks are open, and every register of the golden
 * dumps' list (docs/notes/orange-pi-zero-2w-hdmi.md) whose block is; read
 * only. 0 cold, 1 a block is open. yd_h618_disp_up: the picture from cold; 0,
 * or the negative errno of the stage in out->failed_stage (-ECANCELED:
 * stop_after). What a failed run started is left as it is.
 * yd_h618_disp_watch: `samples` readings of the scan, 100 us apart, and the
 * PHY's status: 0 the lines move and the PHY is locked, 1 not so.
 * yd_h618_disp_flip_wait, then yd_h618_disp_flip until it is not -EAGAIN: the
 * window of `d` (YD_H618_DISP_WINDOW) on the screen, written in the first 100 us
 * of a vertical blanking; `whole` 1: the layer with its place and shape (the
 * first one, or a changed one), 0: its address alone. Lock the interrupts
 * around each call, the time taken inside: `now_us` is a clock that never goes
 * back. 0 shown, -EIO the display is closed. The memory shown before is the
 * display's until the flip after this one. yd_h618_disp_off: everything off, from any state, at most about 35 ms, any
 * context: 0, 1 the PHY's lock did not drop. All: -EINVAL.
 * yd_h618_disp_bars: the probe's picture (board::orangepi_zero2w_bars) for a
 * mode written to `fb` (write 0: not) and read back: the pixels that read
 * wrong, ~0 for a bad argument. */
#define YD_H618_DISP_PAGES                                                                        \
	{0x03000000u, 0x2000u}, /* SYSCFG, CCU */                                                 \
	{0x01008000u, 0x1000u}, /* DE33: clocks, mixer 0's global block */                        \
	{0x01101000u, 0x1000u}, /* video channel 0 */                                             \
	{0x011c1000u, 0x1000u}, /* interface channel 6 */                                         \
	{0x011c4000u, 0x1000u}, /* its scaler */                                                  \
	{0x011e1000u, 0x1000u}, /* interface channel 7 */                                         \
	{0x01281000u, 0x1000u}, /* mixer 0's blender */                                           \
	{0x06510000u, 0x1000u}, /* TCON TOP */                                                    \
	{0x06515000u, 0x1000u}, /* TCON TV0 */                                                    \
	{0x06000000u, 0x5000u}, /* the HDMI controller */                                         \
	{0x06010000u, 0x1000u}, /* the HDMI PHY's wrapper */

#define YD_H618_DISP_720P  0 /* 1280x720 at 60 Hz */
#define YD_H618_DISP_1080P 1 /* 1920x1080 at 60 Hz */

#define YD_H618_DISP_LINK    0 /* timing and link, the display engine closed */
#define YD_H618_DISP_PATTERN 1 /* the TCON's own pattern, the display engine closed */
#define YD_H618_DISP_LAYER   2 /* a framebuffer, XRGB8888, no padding */
#define YD_H618_DISP_WINDOW  3 /* width x height pixels in the middle, on background */
#define YD_H618_DISP_BACKGROUND 4 /* background alone, until yd_h618_disp_flip */

/* format of a window (the DE33's codes) */
#define YD_H618_DISP_XRGB8888 4 /* bytes B, G, R, X */
#define YD_H618_DISP_XBGR8888 5 /* bytes R, G, B, X */

#define YD_H618_DISP_FB_BYTES_720P  0x00384000u
#define YD_H618_DISP_FB_BYTES_1080P 0x007e9000u

#define YD_H618_DISP_STAGE_LAST 14 /* soc::h618_display_chain::stage */

struct yd_h618_disp {
	uint32_t mode;       /* YD_H618_DISP_720P, _1080P */
	uint32_t show;       /* YD_H618_DISP_LINK, _PATTERN, _LAYER, _WINDOW */
	uint32_t pattern;    /* 1 colours, 2 greys, 3 black and white, 7 a grid */
	uint32_t fb_pa;      /* of a layer or a window; 4 KiB aligned */
	uint32_t stop_after; /* the last stage run; 0: all */
	uint32_t background; /* of a window: 0xRRGGBB */
	uint32_t width, height, pitch, format; /* of a window: pixels, bytes per line, YD_H618_DISP_X* */
	void (*stage)(uint32_t stage);  /* about to run */
	void (*line)(const char *line); /* without its end of line */
	void (*delay_us)(uint32_t us);
	uint32_t *trace; /* 4 uncached words, or NULL: the accesses begun, the last one's
			  * address (bit 31: a write, bit 30: a byte), its value, those completed */
};

struct yd_h618_disp_report {
	uint32_t failed_stage; /* 0: none */
	uint32_t was_hot;
	uint32_t design_id;
	uint32_t config2_id;
	uint32_t phy_acks; /* PHY registers acknowledged; 18 is all */
	uint32_t phy_lock;
	uint32_t hpd;
	uint32_t rx_sense; /* a bit per lane */
	uint32_t max_line;
	uint32_t frames;    /* begun during the samples */
	uint32_t samples;
	uint32_t underflow; /* samples with the TCON's underflow bit set */
	uint32_t debug;     /* TV_DEBUG_REG as read last */
};

struct yd_h618_disp_blanking {
	uint64_t looked_us; /* the last look */
	uint32_t line;      /* the TCON's line at the write */
	uint32_t late;      /* blankings let go by: the look came over 100 us after the last */
};

_Static_assert(sizeof(struct yd_h618_disp_blanking) == 16, "struct yd_h618_disp_blanking");
_Static_assert(sizeof(struct yd_h618_disp) == 72, "struct yd_h618_disp");
_Static_assert(sizeof(struct yd_h618_disp_report) == 52, "struct yd_h618_disp_report");

int yd_h618_disp_census(const struct yd_h618_disp *d);
int yd_h618_disp_up(const struct yd_h618_disp *d, struct yd_h618_disp_report *out);
int yd_h618_disp_watch(const struct yd_h618_disp *d, uint32_t samples, struct yd_h618_disp_report *out);
int yd_h618_disp_flip_wait(const struct yd_h618_disp *d, uint64_t now_us, struct yd_h618_disp_blanking *b);
int yd_h618_disp_flip(const struct yd_h618_disp *d, uint64_t now_us, uint32_t whole,
		      struct yd_h618_disp_blanking *b);
int yd_h618_disp_off(const struct yd_h618_disp *d);
uint32_t yd_h618_disp_bars(uint32_t mode, uint32_t *fb, uint32_t write);

/* ---- STM32MP2 OP-TEE watchdog (soc::stm32mp2::smc_wdt; feature stm32mp2) --
 * The arm,smc-wdt service by SMC, func_id the board's arm,smc-id (0xbc000000
 * on the DK, lib/board/stm32mp2/stm32mp2_wdog.h). Each call returns 0, -EIO
 * when the firmware refused (the command and its code in *out), -EINVAL for a
 * zero timeout with no call made; out may be NULL. aarch64 only.
 * yd_mp2_wdt_arm: SET_TIMEOUT timeout_s, ENABLE 1, PET, stopping at the first
 * refusal. yd_mp2_wdt_ping: PET; 0 does not say the watchdog runs, OP-TEE
 * answers PET with success when it is disabled too: yd_mp2_wdt_time_left
 * (GET_TIMELEFT, the seconds in out->value) tells. yd_mp2_wdt_disable:
 * ENABLE 0, never sent by an image's run. yd_mp2_psci_system_reset: PSCI
 * SYSTEM_RESET; returns only when the firmware did not reset, with the PSCI
 * return code. */
#define YD_MP2_WDT_NO_CMD 0xffffffffu /* cmd when no call was made */

struct yd_mp2_wdt {
	uint64_t value; /* x1 of the answer (GET_TIMELEFT's seconds), 0 on a refusal */
	uint32_t cmd;   /* the last command sent (on -EIO the refusing one), or YD_MP2_WDT_NO_CMD */
	int32_t code;   /* its code: 0 or the firmware's refusal (-1 .. -3) */
};

int yd_mp2_wdt_arm(uint32_t func_id, uint32_t timeout_s, struct yd_mp2_wdt *out);
int yd_mp2_wdt_ping(uint32_t func_id, struct yd_mp2_wdt *out);
int yd_mp2_wdt_time_left(uint32_t func_id, struct yd_mp2_wdt *out);
int yd_mp2_wdt_disable(uint32_t func_id, struct yd_mp2_wdt *out);
int yd_mp2_psci_system_reset(void);

/* The early banner (board::nanopc_t6_early): raw "T6:<tag>" lines on uart2
 * before Zephyr's console. yd_t6_early_entry is not called from C: nanopc_t6.c
 * makes reset.S's z_arm64_el2/el1_plat_prep_c branch to it with the flags in
 * x0 (no stack yet; it takes x24, the stack __start loaded). It prints T6:A,
 * points VBAR_EL2 at a reporter that prints T6:X for any later exception
 * taken to EL2 and halts, and with YD_T6_EARLY_VHE_EXIT writes HCR_EL2 :=
 * RW only before Zephyr's z_arm64_el2_init reads it (aarch64.rs says why).
 * yd_t6_early_arm: from z_arm64_el1_plat_init (MMU off, before z_prep_c):
 * T6:A1, T6:A2, yd_dw_wdt_arm with the physical bases of WDT0 and the CRU,
 * T6:A3 with its result, which it returns. `out` must not be in .bss
 * (z_prep_c zeroes it afterwards). */
#define YD_T6_EARLY_VHE_EXIT 1 /* x0 of yd_t6_early_entry: HCR_EL2 := RW only */

int yd_t6_early_arm(uintptr_t wdt_phys, uintptr_t cru_phys, uint32_t top, struct yd_dw_wdt_arm *out);

/* The GPU power-on, Z1's second half (board::nanopc_t6_gpu over
 * soc::rk3588, ip::rockchip_spi, ip::rk806, gpu::mali; feature mali):
 * read PD_GPU, the CRU's GPU clock and the RK806 (vdd_gpu_s0, read only),
 * stop when the supply is off or below the OPP table's voltage for the
 * clock, power the clock's PLL on when Linux left it powered down, power
 * PD_GPU on (a domain found on is left as it is), take over a GPU found
 * powered (interrupt masks 0 and cleared, MCU halted, soft reset, hard reset
 * when that times out; an MCU that does not halt is recorded and reset
 * anyway), read the GPU's identity, soft reset, L2 on.
 * on_handover is called once with what was read before the first write to
 * the PMU or the GPU (the hand-over state, the supply and the PLL's
 * power-on), so it can be printed before a step that could fault. 0 when
 * every step ran, -EIO when one stopped (stop says which), -EINVAL for a
 * null argument or a gpu_len below YD_T6_GPU_MAP_MIN (nothing touched).
 * The bases: CRU 0xfd7c0000, PMU 0xfd8d8000,
 * SPI2 0xfeb20000, qos_gpu_m0 0xfdf35000 (0x800), each mapped at least
 * 0x1000, and GPU 0xfb000000 mapped for gpu_len bytes, at least
 * YD_T6_GPU_MAP_MIN (the take-over reaches the MMU interrupt block at
 * 0x2000..0x200b; a smaller map would make it write whatever the next
 * virtual page maps). yd_t6_fw_up, yd_t6_submit and yd_t6_osal_up take
 * gpu_len and refuse a short one the same way. A 64-bit value is two words,
 * lo first. */
#define YD_T6_GPU_MAP_MIN 0x3000 /* board::nanopc_t6_gpu::GPU_MAP_MIN; rk3588.rs pins it */
/* take_over_steps (gpu::mali::takeover::STEP_*) */
#define YD_T6_TAKE_OVER_MASKED      1 /* the masks read back 0 and the raw status was cleared */
#define YD_T6_TAKE_OVER_HALT_WAITED 2 /* the MCU halt was waited for (done or timed out) */
#define YD_T6_TAKE_OVER_RESET       3 /* a reset completed */
#define YD_T6_GPU_STOP_NONE        0 /* GPU_ID read, reset done, L2 ready */
#define YD_T6_GPU_STOP_SPI_GATE    1 /* an SPI2 CRU gate stays closed (refusal: its bit) */
#define YD_T6_GPU_STOP_RK806_READ  2 /* an RK806 read failed (detail hi: the register) */
#define YD_T6_GPU_STOP_SUPPLY_OFF  3 /* DCDC1 (vdd_gpu_s0) reads off while PD_GPU reads powered
				      * (refusal YD_T6_GPU_SUPPLY_OFF_DOMAIN_POWERED, detail: POWER_EN0);
				      * nothing was written to the RK806 */
#define YD_T6_GPU_STOP_CLOCK       4 /* the GPU clock has no rate, or the supply is below its OPP
				      * (refusal 0, detail: the rate); or its PLL did not lock
				      * (refusal YD_T6_GPU_CLOCK_PLL_NO_LOCK, detail: PLL_CON6) */
#define YD_T6_GPU_STOP_PD          5 /* PD_GPU did not come on */
#define YD_T6_GPU_STOP_UNSUPPORTED_GPU 6 /* GPU_ID names no arch-10 product of panthor's table
                                         * (G710, G510, G310, G610); detail: GPU_ID */
#define YD_T6_GPU_STOP_RESET       7 /* the soft reset did not complete */
#define YD_T6_GPU_STOP_L2          8 /* the L2 did not come up */
#define YD_T6_GPU_STOP_CLOCK_SET_REFUSED 9 /* the GPU clock is on no OPP rate and the CPLL is not
				      * 1500 MHz in normal mode (detail: the CPLL's rate, 0 for
				      * none); nothing was written to the CRU */
#define YD_T6_GPU_STOP_CLOCK_READ_BACK 10 /* the clock was written and did not take: refusal 158 or
				      * 159 = that CLKSEL_CON read back without the fields written
				      * (detail: the word read); refusal 0 = the CRU rates the source
				      * at something but 300 MHz (detail: that rate) */
#define YD_T6_GPU_STOP_SUPPLY_BELOW_OPP 11 /* DCDC1 off and BUCK1_ON_VSEL below the OPP's voltage
				      * for the clock's rate (detail hi: BUCK1_ON_VSEL, lo: the rate
				      * in Hz); refusal 0: found before the enable,
				      * YD_T6_GPU_SUPPLY_BELOW_AFTER_ENABLE: read again after it.
				      * No voltage is ever written */
#define YD_T6_GPU_STOP_SUPPLY_RAMP_TIMEOUT 12 /* the DCDC1-enable frame was sent and POWER_EN0 did not
				      * read DCDC1 on in time (detail: the last POWER_EN0) */
#define YD_T6_GPU_STOP_RK806_WRITE 13 /* the DCDC1-enable frame could not be sent (refusal: the
				      * SpiRefusal, as YD_T6_GPU_STOP_RK806_READ); whether it reached
				      * the PMIC is unknown */
#define YD_T6_GPU_STOP_TAKE_OVER 14 /* the take-over of a GPU found powered refused (refusal:
				      * YD_MALI_*, below); no QoS word, no later reset and no L2
				      * power-on was written */

/* refusal of YD_T6_GPU_STOP_TAKE_OVER (gpu::mali::MaliRefusal) */
#define YD_MALI_RESET_BIT_STUCK  5 /* RESET_COMPLETED reads set after its clear (detail: RAWSTAT) */
#define YD_MALI_IRQ_MASK_STUCK   9 /* a *_INT_MASK read back not 0 (detail hi: its offset, lo:
				    * the word); nothing written after the masks */
#define YD_MALI_HARD_RESET_TIMEOUT 11 /* the soft reset and then the hard reset did not complete
				       * in 100 ms each (detail: GPU_INT_RAWSTAT) */

#define YD_T6_GPU_CLOCK_PLL_NO_LOCK 1
#define YD_T6_GPU_SUPPLY_OFF_DOMAIN_POWERED 1
#define YD_T6_GPU_SUPPLY_BELOW_AFTER_ENABLE 1

struct yd_t6_gpu_up {
	uint32_t pd_before[6];  /* PWR_GATE, STATUS, BUS_IDLE_REQ, _ACK, _ST, REPAIR_STATUS */
	uint32_t clock[8];      /* CLKSEL_CON(158), (159), CLKGATE_CON(66), MODE_CON0, the selected
				 * PLL's PLL_CON0..2 and PLL_CON6, as found */
	uint32_t gpu_src_hz[2]; /* CLK_GPU_SRC's rate from the CRU, 0 when unknown */
	uint32_t spi_gate14;    /* CLKGATE_CON(14) as found */
	uint32_t spi_opened;    /* the SPI2 gate bits opened */
	uint32_t rk806[4];      /* POWER_EN0, POWER_SLP_EN0, BUCK1_CONFIG, BUCK1_ON_VSEL */
	uint32_t spi_found[8];  /* SPI2 as found: CTRLR0, CTRLR1, SSIENR, SER, BAUDR, SR, RXFLR, VERSION */
	uint32_t vdd_gpu_uv;    /* BUCK1_ON_VSEL in microvolts */
	uint32_t pll_on[3];     /* the GPU clock's PLL: read powered before any write (PLL_CON1
				 * bit 13 clear), microseconds its lock took, PLL_CON6 after */
	uint32_t pd_opened;     /* the CLKGATE_CON(66) GPU gate bits opened */
	uint32_t pd_was_on;     /* PD_GPU read on and out of idle before any write */
	uint32_t pd_waited_us[3]; /* power, idle acknowledge, idle */
	uint32_t pd_after[6];
	uint32_t qos[4][5];     /* qos_gpu_m0..m3: PRIORITY, MODE, BANDWIDTH, SATURATION, EXTCONTROL */
	uint32_t ident[16];     /* GPU_ID, L2_, TILER_, MEM_, MMU_FEATURES, AS_PRESENT, CSF_ID,
				 * SHADER_, TILER_, L2_PRESENT (lo, hi each), COHERENCY_FEATURES,
				 * GPU_STATUS, MCU_STATUS */
	uint32_t reset[3];      /* GPU_INT_RAWSTAT before the clear, after it; polls of 1 us */
	uint32_t ident_after_reset[16];
	uint32_t l2_mask[2];
	uint32_t l2_ready_before[2]; /* L2_READY before the L2_PWRON write */
	uint32_t l2_ready[2];
	uint32_t l2_waited_us[2]; /* L2_PWRTRANS clear, L2_READY set */
	uint32_t stop;          /* YD_T6_GPU_STOP_* */
	uint32_t refusal;       /* the stopping step's refusal number, 0 otherwise */
	uint32_t detail[2];     /* the value the refusal is about */
	/* appended: the clock set and the supply enable (the fields above are unmoved) */
	uint32_t clock_kept;    /* the CRU already gave an OPP rate: nothing written to it */
	uint32_t clock_cpll_hz[2]; /* the CPLL's rate as read for the decision, 0 for none */
	uint32_t clock_wrote[2]; /* the words written to CLKSEL_CON(158), (159), hiword mask
				 * included; 0 for one not written */
	uint32_t clock_sel[2];  /* CLKSEL_CON(158), (159) after it (as found when not written) */
	uint32_t clock_set_hz[2]; /* CLK_GPU_SRC's rate after it: read back when written */
	uint32_t supply_enabled; /* the DCDC1-enable frame was sent (DCDC1 read off at hand-over);
				 * on_handover always sees 0 */
	uint32_t supply_after[2]; /* POWER_EN0 (the last of the poll), BUCK1_ON_VSEL after the
				 * enable; 0 when none was sent */
	uint32_t supply_waited_us; /* how long DCDC1 took to read on */
	/* appended: the GPU QoS policy (the words above are unmoved) */
	uint32_t qos_policy;    /* YD_T6_QOS_* applied after the power-on, 0 when the run stopped
				 * before it */
	uint32_t qos_words[3];  /* qos_gpu_m0 QOS_MODE, QOS_BANDWIDTH, QOS_SATURATION read back */
	/* appended: the take-over of a GPU found powered (gpu::mali::takeover; the words above
	 * are unmoved) */
	uint32_t take_over_ran; /* 1: PD_GPU read powered at hand-over and the step ran */
	uint32_t take_over_steps; /* 1 masked and cleared, 2 the MCU halt waited for, 3 a reset
				   * completed; the words of a step not reached are 0 */
	uint32_t take_over_masks[3]; /* GPU_INT_MASK, JOB_INT_MASK, MMU_INT_MASK as found */
	uint32_t take_over_raw[3]; /* the three *_INT_RAWSTAT as found */
	uint32_t take_over_raw_cleared[3]; /* and after the clear */
	uint32_t take_over_mcu[4]; /* MCU_STATUS as found; polls of 1 us until it read DISABLED
				    * (100001: it did not); 1 when it did not in 100 ms (the reset
				    * ran anyway); MCU_STATUS at the end of the wait */
	uint32_t take_over_hard; /* 1: the soft reset timed out and the hard reset ran */
	uint32_t take_over_reset[3]; /* that reset: GPU_INT_RAWSTAT before the clear, after it;
				      * polls of 1 us */
	uint32_t take_over_after[4]; /* the three masks and MCU_STATUS after the reset */
};
_Static_assert(sizeof(struct yd_t6_gpu_up) == 608, "driver/rust/src/ffi/rk3588.rs pins it");
_Static_assert(offsetof(struct yd_t6_gpu_up, take_over_ran) == 516, "rk3588.rs pins it");
_Static_assert(offsetof(struct yd_t6_gpu_up, take_over_after) == 592, "rk3588.rs pins it");

#define YD_T6_QOS_RESET      1 /* MODE 3, BANDWIDTH 0x12d, SATURATION 0x40: the reset values */
#define YD_T6_QOS_LINUX_ZERO 2 /* all three 0, what Linux reads with the GPU active (default) */

/* Choose the policy yd_t6_gpu_up applies to the four GPU QoS blocks after the power-on.
 * Call before yd_t6_gpu_up; -EINVAL (nothing changed) for any other id. The record's
 * qos_policy names the one that ran. */
int yd_t6_gpu_qos_policy(uint32_t id);

int yd_t6_gpu_up(uintptr_t cru, uintptr_t pmu, uintptr_t spi2, uintptr_t qos, uintptr_t gpu,
		 size_t gpu_len, void (*delay_us)(uint32_t us),
		 void (*on_handover)(const struct yd_t6_gpu_up *h), struct yd_t6_gpu_up *out);

/* Z2, after yd_t6_gpu_up returned 0 (board::nanopc_t6_mmu over
 * gpu::mali::mmu and gpu::mali::pgtable; feature mali): read AS0 and the
 * interrupt state, one cache flush round trip (GPU_CMD 0x3304, wait for
 * GPU_INT_RAWSTAT bit 17), build AS0's tables in pool (pool_pages 4 KiB
 * pages at physical tables_pa) with MCU VA 0x04000000 + 64 KiB mapped to
 * backing_pa, walk VA 0x04001234 on the CPU, clean the tables with clean(),
 * enable AS0 as panthor_mmu_as_enable does (lock, flush, unlock, TRANSTAB,
 * MEMATTR, TRANSCFG, UPDATE), read AS0 back, then the flush after a map
 * (lock 64 KiB, GPU_CMD 0x0304, unlock). gpu maps 0xfb000000 for at least
 * 0x3000; mmu_features is ident[4] of yd_t6_gpu_up; pool is 4 KiB
 * aligned. 0 when every step ran, -EIO when one stopped, -EINVAL for a null
 * or misaligned argument. A 64-bit value is two words, lo first. */
#define YD_T6_MMU_STOP_NONE      0 /* every step ran, AS0 reads back as written */
#define YD_T6_MMU_STOP_FEATURES  1 /* MMU_FEATURES' VA or PA bits outside 32..48 (detail) */
#define YD_T6_MMU_STOP_FLUSH     2 /* the flush round trip did not complete */
#define YD_T6_MMU_STOP_TABLES    3 /* the tables could not be built (refusal: YD_MALI_PT_*) */
#define YD_T6_MMU_STOP_WALK      4 /* the CPU walk of the probe VA misses the backing */
#define YD_T6_MMU_STOP_CLEAN     5 /* clean() failed (detail: its rc) */
#define YD_T6_MMU_STOP_ENABLE    6 /* the AS0 enable sequence stopped */
#define YD_T6_MMU_STOP_READ_BACK 7 /* AS0 reads back otherwise (refusal 1 TRANSTAB, 2 MEMATTR, 3 TRANSCFG) */
#define YD_T6_MMU_STOP_FAULT     8 /* refusal 1 AS_ACTIVE, 2 AS_FAULTSTATUS, 3 MMU_INT_RAWSTAT set */
#define YD_T6_MMU_STOP_FLUSH_PT  9 /* the flush after the map stopped */

/* refusal of YD_T6_MMU_STOP_FLUSH, _ENABLE, _FLUSH_PT (gpu::mali::MaliRefusal) */
#define YD_MALI_FLUSH_TIMEOUT    6 /* CLEAN_CACHES_COMPLETED did not rise in 100 ms */
#define YD_MALI_FLUSH_BIT_STUCK  7 /* CLEAN_CACHES_COMPLETED reads set after its clear */
#define YD_MALI_AS_ACTIVE_STUCK  8 /* AS_STATUS.AS_ACTIVE stayed set for 100 ms */
/* refusal of YD_T6_MMU_STOP_TABLES (gpu::mali::pgtable::PtRefusal) */
#define YD_MALI_PT_BAD_POOL      1
#define YD_MALI_PT_UNALIGNED     2
#define YD_MALI_PT_OUT_OF_RANGE  3
#define YD_MALI_PT_POOL_FULL     4
#define YD_MALI_PT_ALREADY_MAPPED 5
#define YD_MALI_PT_FOREIGN_TABLE 6

struct yd_t6_mmu_up {
	uint32_t found[12];     /* AS0: TRANSTAB, MEMATTR, TRANSCFG, LOCKADDR (lo, hi each),
				 * STATUS, FAULTSTATUS, FAULTADDRESS (lo, hi) */
	uint32_t found_irq[4];  /* MMU_INT_RAWSTAT, MMU_INT_MASK, GPU_INT_RAWSTAT, GPU_INT_MASK */
	uint32_t flush[4];      /* GPU_CMD written, GPU_INT_RAWSTAT before / after the clear, polls */
	uint32_t tables_pa[2];
	uint32_t backing_pa[2];
	uint32_t tables_used;   /* table pages in use */
	uint32_t walk_va[2];
	uint32_t walk_desc[4][2]; /* the descriptor read at levels 0..3 */
	uint32_t walk_levels;
	uint32_t walk_pa[2];    /* 0 when the walk found no page */
	int32_t clean_rc;
	uint32_t enable_op[10]; /* LOCKADDR (lo, hi), LOCK polls (before, after), flush[4],
				 * UNLOCK polls (before, after) */
	uint32_t enable_regs[3][2]; /* TRANSTAB, MEMATTR, TRANSCFG written */
	uint32_t update_polls[2];
	uint32_t after[12];     /* AS0 after the UPDATE, as found[] */
	uint32_t after_irq[4];
	uint32_t flush_pt[10];  /* the flush after the map, as enable_op[] */
	uint32_t stop;          /* YD_T6_MMU_STOP_* */
	uint32_t refusal;
	uint32_t detail[2];
};

int yd_t6_mmu_up(uintptr_t gpu, uint32_t mmu_features, void *pool, uint32_t pool_pages,
		 uint64_t tables_pa, uint64_t backing_pa, int (*clean)(uintptr_t addr, size_t len),
		 void (*delay_us)(uint32_t us), struct yd_t6_mmu_up *out);

/* Z3, in one run (board::nanopc_t6_fw over gpu::mali::fw, nanopc_t6_sections
 * and csf; feature mali): parse blob (mali_csffw.bin) and place each loaded
 * section on its backing, then yd_t6_gpu_up's power-on, Z2's AS0 over every
 * section, the load (data, zeroes, clean() of each section), the MCU's
 * start, the GLB interface, the global configuration and its acknowledge,
 * one PING. backings[0..n_backings] is one per loaded section in the file's
 * order (at most 16; the board's file has 7: 0x00400000, 0x00410000,
 * 0x00000000, 0x00800000, 0x02000000, 0x01000000, 0x04000000), cpu the
 * address the CPU reaches the memory at pa by, the shared section's
 * uncached. pool is pool_pages 4 KiB pages at physical tables_pa (9 of
 * them for the board's file), 4 KiB aligned. gpu maps 0xfb000000 for
 * gpu_len = 0x280000 bytes (the doorbells). timer_hz is CNTFRQ_EL0 (24000000).
 * clean() cleans the data cache over a range, 0 on success. on_handover as
 * yd_t6_gpu_up's; *z1 receives Z1's whole record as yd_t6_gpu_up writes its
 * out (all zero when the run stopped before Z1), so a stop at
 * YD_T6_FW_STEP_GPU can be explained. 0 when every step ran (out->step
 * YD_T6_FW_STEP_NONE), -EIO when one stopped (out->step says which),
 * -EINVAL for a null or misaligned argument or a gpu_len below
 * YD_T6_GPU_MAP_MIN. A 64-bit value is two words, lo first. */
#define YD_T6_FW_STEP_NONE    0 /* every step ran: GLB version = the image's, PING acknowledged */
#define YD_T6_FW_STEP_PARSE   1 /* the image was refused (refusal: its error, detail: its value) */
#define YD_T6_FW_STEP_PLACE   2 /* the backings do not fit the sections (refusal: why, detail: the section) */
#define YD_T6_FW_STEP_GPU     3 /* Z1 stopped (stop: YD_T6_GPU_STOP_*; refusal, detail as yd_t6_gpu_up) */
#define YD_T6_FW_STEP_MMU     4 /* Z2 stopped (stop: YD_T6_MMU_STOP_*; refusal, detail as yd_t6_mmu_up) */
#define YD_T6_FW_STEP_BOOT    5 /* csf::boot refused (refusal: CsfRefusal, detail: its value; acked: the bits seen) */
#define YD_T6_FW_STEP_CLEAN   6 /* the boot ran, a clean() returned non-zero (detail: the first rc) */
#define YD_T6_FW_STEP_VERSION 7 /* the boot ran, GLB version (detail) is not image_version */

struct yd_t6_fw_backing {
	uint64_t pa;
	uintptr_t cpu;
	uint64_t size;
};

struct yd_t6_fw_up {
	uint32_t step;          /* YD_T6_FW_STEP_* */
	uint32_t stop;          /* of the Z1 or Z2 run for STEP_GPU, STEP_MMU; else 0 */
	uint32_t refusal;
	uint32_t detail[2];
	uint32_t image_version; /* the header's version hash (0x01050000 on the board's file) */
	uint32_t sections;      /* loaded */
	uint32_t protected_skipped;
	uint32_t gpu_id;        /* after the reset */
	uint32_t shader_present[2];
	uint32_t mmu_features;
	uint32_t tables_used;   /* table pages in use (9 on the board's file) */
	uint32_t flushed;       /* flushes after the map, one per section */
	uint32_t shared_pa[2];  /* the shared section's backing */
	int32_t clean_rc;       /* the first failed clean of the load, 0 for none */
	uint32_t mcu_status_before;
	uint32_t boot_waited_us;
	uint32_t job_raw;       /* JOB_INT_RAWSTAT when bit 31 rose */
	uint32_t mcu_status;
	uint32_t version;       /* the GLB control block; the pages are MCU addresses */
	uint32_t features;
	uint32_t instr_features;
	uint32_t group_num;
	uint32_t group_stride;
	uint32_t glb_input;
	uint32_t glb_output;
	uint32_t csg0[4];       /* input, output, stream_num, stream_stride */
	uint32_t cs0[3];        /* input, output, features */
	uint32_t core_en_mask[2];
	uint32_t poweroff_timer;
	uint32_t progress_timer;
	uint32_t idle_timer;
	uint32_t ack_irq_mask;
	uint32_t init_req;      /* GLB req after the configuration's toggles */
	uint32_t acked;         /* of INIT_TOGGLES | PING, the bits where req and ack agree */
	uint32_t init_ack_us;
	uint32_t ping_acked;    /* 1 when the PING was acknowledged */
	uint32_t ping_ack_us;
	uint32_t glb_req;
	uint32_t glb_ack;
	/* appended: Z1's supply enable (all 0 when the run stopped before Z1) */
	uint32_t supply_enabled; /* the DCDC1-enable frame was sent (DCDC1 read off at hand-over) */
	uint32_t supply_after[2]; /* POWER_EN0, BUCK1_ON_VSEL after the enable; 0 when none was sent */
	uint32_t supply_waited_us; /* how long DCDC1 took to read on */
};

int yd_t6_fw_up(uintptr_t cru, uintptr_t pmu, uintptr_t spi2, uintptr_t qos, uintptr_t gpu,
		size_t gpu_len, const void *blob, size_t blob_len,
		const struct yd_t6_fw_backing *backings, uint32_t n_backings, void *pool,
		uint32_t pool_pages, uint64_t tables_pa,
		uint32_t timer_hz, int (*clean)(uintptr_t addr, size_t len),
		void (*delay_us)(uint32_t us),
		void (*on_handover)(const struct yd_t6_gpu_up *h), struct yd_t6_gpu_up *z1,
		struct yd_t6_fw_up *out);

/* Z4, in one run (board::nanopc_t6_submit over gpu::mali::sched, heap and
 * the generated frame board::nanopc_t6_frame; feature mali): Z3 as
 * yd_t6_fw_up runs it, with the same arguments; then the queue's AS0 memory
 * (mem->queue: the 8 KiB user pages, then CSG 0's suspend buffers, each
 * rounded up to 4 KiB; at YD_T6_SUBMIT_QUEUE_MCU_VA) added to Z3's tables
 * and flushed; the group VM built in mem->vm_pool from the six regions
 * (mem->regions, in the YD_T6_SUBMIT_REGION_* order, each at least its
 * *_SIZE at its *_VA, cpu uncached; the queue's region no-exec and
 * uncached, the heap's no-exec, the rest user buffers) and enabled in
 * address space 1; the tiler heap made (the pool at the heap pool region,
 * one 2 MiB chunk at the chunk region); CSG 0 / CS 0 started; the frame's
 * blocks and its YD_T6_SUBMIT_CS_WORDS words (MOVE48 d72 of the heap
 * context, HEAP_SET d72, then the generated stream) written at their VAs
 * with the target filled first; one job submitted that calls the stream;
 * its sync object waited for (5 s); the group stopped and terminated; the
 * target read back and counted. 0 when every step ran (out->step
 * YD_T6_SUBMIT_STEP_NONE), -EIO when one stopped (out->step says which;
 * out->fw is Z3's record, *z1 Z1's as yd_t6_fw_up writes it), -EINVAL for
 * a null or misaligned argument. */
#define YD_T6_SUBMIT_STEP_NONE       0
#define YD_T6_SUBMIT_STEP_FRAME      1 /* the frame or its memory refused (refusal: YD_T6_FRAME_*, detail: the value) */
#define YD_T6_SUBMIT_STEP_FW         2 /* Z3 stopped (refusal: fw.step; fw holds Z3's record) */
#define YD_T6_SUBMIT_STEP_IFACE      3 /* reading the interface again refused (refusal: CsfRefusal) */
#define YD_T6_SUBMIT_STEP_IDENT      4 /* refusal 1: AS_PRESENT has no address space 1 (detail: the word);
                                         * 2: MMU_FEATURES' widths outside 32..48 (detail: the word) */
#define YD_T6_SUBMIT_STEP_QUEUE_MEM  5 /* mem->queue too small (refusal 1, detail: bytes needed) or misaligned (2) */
#define YD_T6_SUBMIT_STEP_AS0_MAP    6 /* adding the queue memory to AS0 refused (refusal: YD_MALI_PT_*, detail: the MCU VA) */
#define YD_T6_SUBMIT_STEP_CLEAN      7 /* a clean() of table pages failed (refusal 1 AS0, 2 the group VM; detail: rc) */
#define YD_T6_SUBMIT_STEP_AS0_FLUSH  8 /* AS0's FLUSH_PT stopped (refusal: YD_MALI_FLUSH_*) */
#define YD_T6_SUBMIT_STEP_VM_MAP     9 /* the group VM's tables refused (refusal: YD_MALI_PT_*, detail: the VA), or a region's size (refusal 0 or YD_T6_OSAL_VM_MAP_RESERVED, detail: the size) */
#define YD_T6_SUBMIT_STEP_VM_ENABLE 10 /* address space 1's enable stopped (refusal: YD_MALI_*) */
#define YD_T6_SUBMIT_STEP_HEAP      11 /* the tiler heap refused (refusal: HeapError 1-17 in heap.rs's order, 8 = the pool, 9 = the chunk not inside its region) */
#define YD_T6_SUBMIT_STEP_START     12 /* sched::start refused (refusal: SchedRefusal) */
#define YD_T6_SUBMIT_STEP_SUBMIT    13 /* sched::submit refused */
#define YD_T6_SUBMIT_STEP_WAIT      14 /* sched::wait refused (19 = the 5 s timeout; status_cmd_ptr, info read) */
#define YD_T6_SUBMIT_STEP_STOP      15 /* the job completed, CS 0's stop was refused */
#define YD_T6_SUBMIT_STEP_TERMINATE 16 /* the job completed, CSG 0's terminate was refused: reset */
#define YD_T6_SUBMIT_STEP_DRAIN     17 /* the job completed, sched::drained refused with other than its timeout (27, recorded in drain_refusal only) */

/* refusal of YD_T6_SUBMIT_STEP_FRAME (board::nanopc_t6_submit::FrameRefusal) */
#define YD_T6_FRAME_RANGE     1 /* a region misaligned, empty, out of the 48-bit VA or overlapping (detail: its VA) */
#define YD_T6_FRAME_MEMORY    2 /* a backing smaller than its region or misaligned (detail: the bytes needed) */
#define YD_T6_FRAME_EMPTY     3
#define YD_T6_FRAME_UNALIGNED 4
#define YD_T6_FRAME_OUTSIDE   5 /* a range not inside one region (detail: its VA) */
#define YD_T6_FRAME_OVERLAP   6
#define YD_T6_FRAME_TARGET    7
#define YD_T6_FRAME_MAPPING   8 /* the queue not in the queue's region, or another range in it */

/* The queue's AS0 memory: mapped at this MCU address, at least this many
 * bytes (the user pages) plus CSG 0's suspend buffers. */
#define YD_T6_SUBMIT_QUEUE_MCU_VA  0x05000000u
#define YD_T6_SUBMIT_QUEUE_MCU_MIN 0x2000u

/* The group VM's regions (board::nanopc_t6_submit::REGIONS): index, VA,
 * least size. */
#define YD_T6_SUBMIT_REGIONS 6
#define YD_T6_SUBMIT_REGION_QUEUE      0 /* the ring (4 KiB) and the sync object's page */
#define YD_T6_SUBMIT_REGION_ARENAS     1 /* ctx, desc, code, spds, data (nanopc_t6_frame's *_VA), the stream at YD_T6_SUBMIT_CS_VA */
#define YD_T6_SUBMIT_REGION_GEOMETRY   2 /* the 64 KiB geometry buffer */
#define YD_T6_SUBMIT_REGION_TARGET     3 /* the 64 x 64 RGBA8 target, rows 256 bytes apart */
#define YD_T6_SUBMIT_REGION_HEAP_POOL  4 /* the heap pool; its first slot is HEAP_SET's operand */
#define YD_T6_SUBMIT_REGION_HEAP_CHUNK 5 /* the heap's one 2 MiB chunk */
#define YD_T6_SUBMIT_QUEUE_VA        0x100800000ull
#define YD_T6_SUBMIT_QUEUE_SIZE      0x2000u
#define YD_T6_SUBMIT_ARENAS_VA       0x102000000ull
#define YD_T6_SUBMIT_ARENAS_SIZE     0x60000u
#define YD_T6_SUBMIT_GEOMETRY_VA     0x102100000ull
#define YD_T6_SUBMIT_GEOMETRY_SIZE   0x10000u
#define YD_T6_SUBMIT_TARGET_VA       0x103000000ull
#define YD_T6_SUBMIT_TARGET_SIZE     0x4000u
#define YD_T6_SUBMIT_HEAP_POOL_VA    0x800000015000ull
#define YD_T6_SUBMIT_HEAP_POOL_SIZE  0x2000u
#define YD_T6_SUBMIT_HEAP_CHUNK_VA   0x800000a00000ull
#define YD_T6_SUBMIT_HEAP_CHUNK_SIZE 0x200000u
/* The stream the job calls, its length in 64-bit words, the target's
 * pixels, and the digest of the frame's blocks and stream (out->digest). */
#define YD_T6_SUBMIT_CS_VA     0x102050000ull
#define YD_T6_SUBMIT_CS_WORDS  53
#define YD_T6_SUBMIT_WIDTH     64
#define YD_T6_SUBMIT_HEIGHT    64
#define YD_T6_SUBMIT_DIGEST    0xa4db81a9d39bfdccull

struct yd_t6_submit_mem {
	struct yd_t6_fw_backing queue;
	struct yd_t6_fw_backing regions[YD_T6_SUBMIT_REGIONS];
	void *vm_pool;          /* vm_pool_pages 4 KiB pages at physical vm_tables_pa, 4 KiB aligned */
	uint32_t vm_pool_pages;
	uint64_t vm_tables_pa;
};

struct yd_t6_submit_up {
	uint32_t step;          /* YD_T6_SUBMIT_STEP_* */
	uint32_t refusal;
	uint64_t detail;
	struct yd_t6_fw_up fw;  /* Z3's record, whole */
	uint32_t as_present;    /* after Z3 */
	uint32_t l2_features;
	uint32_t as0_tables_used; /* AS0's table pages after the queue memory's map */
	uint32_t vm_tables_used;  /* the group VM's */
	uint32_t suspend_size;  /* CSG 0's */
	uint32_t protm_suspend_size;
	uint64_t heap_ctx;      /* HEAP_SET's operand */
	uint64_t heap_chunk;    /* the first chunk */
	uint32_t heap_chunk_size;
	uint32_t heap_stride;   /* the pool's slot stride */
	uint32_t csg_req;       /* after the start */
	uint32_t csg_ack;
	uint32_t cs_req;
	uint32_t cs_ack;
	uint32_t csg_ack_us;
	uint32_t cs_ack_us;
	uint32_t latest_flush;  /* the job's */
	uint32_t sync_updates;  /* CSG_SYNC_UPDATE events the wait acknowledged */
	uint64_t insert;        /* after the wait */
	uint64_t extract_at_done; /* the output page's extract right after the wait */
	uint64_t seqno;         /* the sync object's */
	uint32_t sync_status;
	uint32_t wait_us;
	uint64_t status_cmd_ptr; /* on a refused wait: CS 0's */
	uint64_t info;          /* fault_info or fatal_info */
	uint32_t stop_us;       /* the group's end */
	uint32_t stop_refusal;
	uint32_t terminate_us;
	uint32_t terminate_refusal;
	uint32_t cleared[3];    /* events cleared after it: CSG 0's, CS 0's cs_irq bit, CS 0's */
	uint32_t red;           /* the target read back: opaque red, opaque blue, the fill, the rest */
	uint32_t blue;
	uint32_t fill;
	uint32_t other;
	uint32_t pixels;        /* read (0 when the run stopped before the blocks) */
	uint64_t digest;        /* YD_T6_SUBMIT_DIGEST */
	uint64_t extract_drained; /* sched::drained after a done job (0 when not run): the extract it ended with */
	uint64_t extract_at_end;  /* extract after the group's stop and terminate */
	uint32_t drain_us;
	uint32_t drain_refusal;   /* 0, or the SchedRefusal (27: the drain's timeout, not a step) */
	uint32_t drain_sync_updates; /* CSG_SYNC_UPDATE events the drain acknowledged */
	uint32_t drain_cs_ack;    /* CS 0's ack right after the drain */
	uint32_t drain_cs_irq_acks; /* the drain's looks that acknowledged CS 0's cs_irq bit */
	uint32_t drain_idle_acks; /* CSG_IDLE events the drain acknowledged */
};

int yd_t6_submit(uintptr_t cru, uintptr_t pmu, uintptr_t spi2, uintptr_t qos, uintptr_t gpu,
		 size_t gpu_len, const void *blob, size_t blob_len,
		 const struct yd_t6_fw_backing *backings, uint32_t n_backings, void *pool,
		 uint32_t pool_pages, uint64_t tables_pa,
		 uint32_t timer_hz, const struct yd_t6_submit_mem *mem,
		 int (*clean)(uintptr_t addr, size_t len), void (*delay_us)(uint32_t us),
		 void (*on_handover)(const struct yd_t6_gpu_up *h), struct yd_t6_gpu_up *z1,
		 struct yd_t6_submit_up *out);

/* The Zephyr Mali OSAL's logic (board::nanopc_t6_osal; the C side is
 * src/osal/zephyr_mali.c): one group with one stream, started once by
 * yd_t6_osal_up, then the OSAL ops of src/core/osal/mali.rs. The group VM's four
 * regions, each backed by one struct yd_t6_fw_backing of mem (uncached for
 * the CPU): the ring and the sync object's page, the heap's pool (its first
 * slot is HEAP_SET's operand), its chunks (whole 2 MiB chunks,
 * heap_initial_chunks made at the start, the others on a tiler OOM), and
 * the carve-out every gpu_alloc comes from (whole pages, at
 * most YD_T6_OSAL_CARVE_MAX bytes), mapped whole at YD_T6_OSAL_CARVE_VA.
 * Its last carve_reserved bytes are no gpu_alloc's: the board's window
 * buffer, which the GPU reaches through yd_t6_osal_map_phys. A
 * carve_reserved that is not whole 4 KiB pages, or leaves no page to hand
 * out, stops yd_t6_osal_up at YD_T6_SUBMIT_STEP_VM_MAP with the refusal
 * YD_T6_OSAL_VM_MAP_RESERVED (detail: the value). */
#define YD_T6_OSAL_QUEUE_VA       0x100800000ull
#define YD_T6_OSAL_QUEUE_SIZE     0x2000u
#define YD_T6_OSAL_HEAP_POOL_VA   0x800000015000ull
#define YD_T6_OSAL_HEAP_POOL_SIZE 0x2000u
#define YD_T6_OSAL_HEAP_CHUNK_VA  0x800000200000ull
#define YD_T6_OSAL_HEAP_CHUNK     0x200000u
#define YD_T6_OSAL_CARVE_VA       0x4000000000ull
#define YD_T6_OSAL_CARVE_MAX      0x10000000u
#define YD_T6_OSAL_VM_MAP_RESERVED 16

struct yd_t6_osal_mem {
	struct yd_t6_fw_backing fw;    /* the firmware's sections are placed here */
	void *pool;                    /* AS0's tables: pool_pages 4 KiB pages at tables_pa */
	uint32_t pool_pages;
	uint64_t tables_pa;
	struct yd_t6_fw_backing queue; /* AS0: user pages, suspend buffers (YD_T6_SUBMIT_QUEUE_MCU_VA) */
	struct yd_t6_fw_backing ring;  /* YD_T6_OSAL_QUEUE_VA, at least YD_T6_OSAL_QUEUE_SIZE */
	struct yd_t6_fw_backing heap_pool;   /* YD_T6_OSAL_HEAP_POOL_VA, YD_T6_OSAL_HEAP_POOL_SIZE */
	struct yd_t6_fw_backing heap_chunks; /* YD_T6_OSAL_HEAP_CHUNK_VA, n * YD_T6_OSAL_HEAP_CHUNK */
	struct yd_t6_fw_backing carve; /* YD_T6_OSAL_CARVE_VA */
	void *vm_pool;                 /* the group VM's tables: vm_pool_pages at vm_tables_pa */
	uint32_t vm_pool_pages;
	uint64_t vm_tables_pa;
	uint32_t heap_initial_chunks;  /* 1 to the chunks heap_chunks holds (at most 64) */
	uint32_t carve_reserved;       /* bytes at carve's end no yd_t6_osal_alloc gets */
};

struct yd_t6_osal_counts {
	uint64_t submitted;      /* kicks, and the highest completed */
	uint64_t completed;
	uint32_t live_pages;     /* carve-out pages in use, and at most */
	uint32_t live_pages_high;
	uint32_t held;           /* frees held for a kick, and refused (pages kept) */
	uint32_t refused_frees;
	uint32_t dead_refusal;   /* the sched refusal that stopped the OSAL, 0: none */
	uint32_t dead_value;
	uint32_t restarts;       /* the group's restarts, and the refusal that caused the last */
	uint32_t last_refusal;
	uint32_t last_value;
	uint32_t oom_chunks;     /* tiler OOMs answered with a chunk, and with none */
	uint32_t oom_no_chunk;
	uint32_t heap_chunks;    /* the tiler heap's chunks now */
	uint32_t unended;        /* 1: the group is not known ended; it may still run */
	uint32_t down;           /* 1: yd_t6_osal_shutdown ended the group */
	uint32_t memory_kept;    /* 1: frees stay held, allocs refused (unended, or a refused cache clean) */
	uint32_t stops_refused;  /* CS 0 stops not acknowledged at a group's end */
};

struct osal_gpu_mem;   /* include/gles_osal.h */
struct osal_mali_gpu;  /* src/osal/osal_internal.h */
struct osal_mali_heap;
struct osal_mali_threads;

/* yd_t6_osal_up: the firmware's sections placed in mem->fw, Z1 to Z3 (the
 * arguments as yd_t6_fw_up's), the group over mem's regions; 0 when up,
 * -EIO when a step stopped (out->step: YD_T6_SUBMIT_STEP_*, out holds Z4's
 * record up to the start, z1 Z1's whole record as yd_t6_fw_up's), -EINVAL for a bad argument or a firmware that
 * does not parse or fit mem->fw. delay_us is kept for the later waits. The
 * other calls are the OSAL ops (one thread, after yd_t6_osal_up): their
 * results are those src/core/osal/mali.rs and include/gles_osal.h give. */
int yd_t6_osal_up(uintptr_t cru, uintptr_t pmu, uintptr_t spi2, uintptr_t qos, uintptr_t gpu,
		  size_t gpu_len, const void *blob, size_t blob_len, uint32_t timer_hz,
		  const struct yd_t6_osal_mem *mem, int (*clean)(uintptr_t addr, size_t len),
		  void (*delay_us)(uint32_t us), void (*on_handover)(const struct yd_t6_gpu_up *h),
		  struct yd_t6_gpu_up *z1, struct yd_t6_submit_up *out);
/* yd_imx95_osal_up: the same OSAL brought up on the i.MX 95 (Verdin iMX95,
 * Mali-G310; board::imx95_gpu, ffi::imx95; features imx95 rk3588 mali): the
 * GPU powered over SCMI to the System Manager (soc::imx95::gpu_power: the
 * protocol versions, the GPU's performance levels, power domain 14 on, the
 * fastest level at or below rate_hz, 0 for 800 MHz, clock gate 174 on and
 * its rate read; no SoC register is written from the A55), then GPU_ID, the
 * soft reset, the L2, the CSF firmware and the group exactly as
 * yd_t6_osal_up's. scmi sends one command (tx: header and payload as built)
 * and writes the whole reply to rx (header, status, return values, at most
 * rx_cap = YD_IMX95_SCMI_MAX_MSG bytes); it returns the reply's length or a
 * negative errno. gpu is the GPU's block (0x4d900000) mapped for gpu_len
 * bytes, at least YD_IMX95_GPU_MAP_MIN (its doorbells up to the group's).
 * on_handover sees z1 once the SM has powered the GPU, before its first
 * register is read. z1 holds the GPU's part (identity, reset, L2) and the
 * stop: YD_IMX95_GPU_STOP_SCMI for the power-on, YD_T6_GPU_STOP_* for the
 * GPU's own steps; its RK3588 words are 0. power holds what the SM answered.
 * Returns and out as yd_t6_osal_up's; after it the OSAL ops below. */
#define YD_IMX95_GPU_STOP_SCMI 15 /* the SCMI power-on stopped: refusal and detail as power's */
#define YD_IMX95_GPU_MAP_MIN 0xa0000 /* board::imx95_gpu::GPU_MAP_MIN; ffi::imx95 pins it */
#define YD_IMX95_SCMI_MAX_MSG 128 /* firmware::scmi::MAX_MSG: the most bytes of a reply */

struct yd_imx95_gpu_power {
	uint32_t on;              /* 1: every SCMI message of the power-on answered as asked */
	uint32_t requested_hz[2]; /* the rate asked for */
	uint32_t level_index;     /* the performance level set and read back, and its kHz */
	uint32_t level_khz;
	uint32_t rate_hz[2];      /* CLOCK_RATE_GET of the gate after the enable */
	/* where it stopped (board::imx95_gpu::scmi_error_code): 0 none, 1 the
	 * transport (detail lo: its errno), 2 the SM refused (status), 3 a reply
	 * header that is not the request's, 4 a short reply, 5 a protocol major
	 * not written for, 6 a GET that does not read back the SET, 7 the
	 * levels' reply, 8 no level at or below the rate, 9 the gate's rate 0 or
	 * above the level's */
	uint32_t refusal;
	uint32_t message;         /* protocol << 8 | message id of the stop (0x1104 POWER_STATE_SET) */
	int32_t status;           /* the SCMI status of refusal 2 (-3 DENIED) */
	uint32_t detail[2];
};
_Static_assert(sizeof(struct yd_imx95_gpu_power) == 48, "ffi::imx95 YdImx95GpuPower");
_Static_assert(offsetof(struct yd_imx95_gpu_power, refusal) == 28, "ffi::imx95 YdImx95GpuPower");
_Static_assert(offsetof(struct yd_imx95_gpu_power, detail) == 40, "ffi::imx95 YdImx95GpuPower");

int yd_imx95_osal_up(int (*scmi)(const uint8_t *tx, size_t tx_len, uint8_t *rx, size_t rx_cap),
		     uint64_t rate_hz, uintptr_t gpu, size_t gpu_len, const void *blob,
		     size_t blob_len, uint32_t timer_hz, const struct yd_t6_osal_mem *mem,
		     int (*clean)(uintptr_t addr, size_t len), void (*delay_us)(uint32_t us),
		     void (*on_handover)(const struct yd_t6_gpu_up *h), struct yd_t6_gpu_up *z1,
		     struct yd_imx95_gpu_power *power, struct yd_t6_submit_up *out);

/* The Verdin iMX95 probes (tools/probes/verdin_imx95; ffi::imx95, features
 * imx95 rk3588 mali, board::imx95_gpu):
 *   yd_imx95_gpu_power_on   soc::imx95::gpu_power's power-on alone (the
 *                           versions, the levels, PD 14 on, the level for
 *                           rate_hz, 0 for 800 MHz, gate 174 on and its rate
 *                           read); no GPU register is touched. 0 (power->on
 *                           1), -EIO (power says where it stopped), -EINVAL
 *   yd_imx95_gpu_power_off  gate 174 off, PD 14 off and read back off; the
 *                           level is left. 0 (power all zero), -EIO (power
 *                           says where), -EINVAL. No GPU read after it
 *   yd_imx95_fw_up          the pre-study's B3: yd_t6_fw_up's run (Z1, Z2,
 *                           the load, the MCU's boot, the global
 *                           configuration, one PING) with the power-on over
 *                           SCMI in place of the RK3588's, then CSG 0's
 *                           control block read back into csg0; no group is
 *                           started. Arguments as yd_t6_fw_up's with scmi and
 *                           rate_hz as yd_imx95_osal_up's; z1 and power as
 *                           yd_imx95_osal_up writes them. 0, -EIO (out->step
 *                           says where), -EINVAL */
struct yd_imx95_fw_csg0 {
	uint32_t read;               /* 1: the words below were read after the boot */
	uint32_t features;           /* CSG 0's control block (panthor_fw_csg_control_iface) */
	uint32_t suspend_size;
	uint32_t protm_suspend_size;
	uint32_t stream_num;
	uint32_t refusal;            /* not read: the discovery's CsfRefusal, 0 when no boot ran */
	uint32_t detail;
};
_Static_assert(sizeof(struct yd_imx95_fw_csg0) == 28, "ffi::imx95 YdImx95FwCsg0");
_Static_assert(offsetof(struct yd_imx95_fw_csg0, suspend_size) == 8, "ffi::imx95 YdImx95FwCsg0");
_Static_assert(offsetof(struct yd_imx95_fw_csg0, refusal) == 20, "ffi::imx95 YdImx95FwCsg0");

int yd_imx95_gpu_power_on(int (*scmi)(const uint8_t *tx, size_t tx_len, uint8_t *rx, size_t rx_cap),
			  uint64_t rate_hz, struct yd_imx95_gpu_power *power);
int yd_imx95_gpu_power_off(int (*scmi)(const uint8_t *tx, size_t tx_len, uint8_t *rx, size_t rx_cap),
			   struct yd_imx95_gpu_power *power);
int yd_imx95_fw_up(int (*scmi)(const uint8_t *tx, size_t tx_len, uint8_t *rx, size_t rx_cap),
		   uint64_t rate_hz, uintptr_t gpu, size_t gpu_len, const void *blob, size_t blob_len,
		   const struct yd_t6_fw_backing *backings, uint32_t n_backings, void *pool,
		   uint32_t pool_pages, uint64_t tables_pa, uint32_t timer_hz,
		   int (*clean)(uintptr_t addr, size_t len), void (*delay_us)(uint32_t us),
		   void (*on_handover)(const struct yd_t6_gpu_up *h), struct yd_t6_gpu_up *z1,
		   struct yd_imx95_gpu_power *power, struct yd_t6_fw_up *out,
		   struct yd_imx95_fw_csg0 *csg0);

/* yd_rk3572_osal_up: the same OSAL brought up on the RK3572 (Forlinx
 * OK3572-C, Mali-G310; board::ok3572_c_gpu, ffi::rk3572; features rk3572
 * rk3588 mali): the GPU powered and clocked (soc::rk3572: PMU domain 1, the
 * CRU gates of CLKGATE_CON(84), SCMI clock 462 over SMC at 300 MHz and its
 * rate read), then GPU_ID, the soft reset and the L2, then the CSF firmware
 * and the group as yd_t6_osal_up does. The ops after it are the yd_t6_osal_*
 * entries above.
 *
 * b says where the image mapped the SoC's blocks (Device memory), smc is
 * its SMC conduit (x0 = fid, x1..x7 = 0; returns x0), on_step is called
 * before each step of the power-on (YD_RK3572_GPU_STEP_*) with the record so
 * far, so the console says which step a hang is in. gpu maps the GPU's block
 * for gpu_len bytes, at least YD_RK3572_GPU_MAP_MIN. blob, timer_hz, mem,
 * clean, delay_us, out are yd_t6_osal_up's; on_handover sees z1 once the GPU
 * is powered, before its first register is read. z1 gets the GPU's part and
 * the stop: YD_RK3572_GPU_STOP_POWER for the power-on, YD_T6_GPU_STOP_* for
 * the GPU's own steps; the RK3588's words stay 0. power gets what the
 * power-on read and did. 0, -EIO, -EINVAL as yd_t6_osal_up.
 *
 * The addresses, the interrupts and the clock id are Rockchip's (kernel
 * develop-6.12, arch/arm64/boot/dts/rockchip/rk3572.dtsi; soc::rk3572 and
 * board::ok3572_c_gpu cite the lines); ffi::rk3572 pins every number here
 * against the Rust side. The OSAL polls: the interrupts are named, not
 * taken. */
#define YD_RK3572_CRU_PHYS 0x26090000
#define YD_RK3572_PMU_PHYS 0x26550000
#define YD_RK3572_SYS_GRF_PHYS 0x26010000
#define YD_RK3572_QOS_GPU_PHYS 0x27805000
#define YD_RK3572_SHAPING_GPU_PHYS 0x27805088
#define YD_RK3572_SCMI_SHMEM_PHYS 0x4010f000
#define YD_RK3572_SCMI_SHMEM_SIZE 0x100
#define YD_RK3572_SCMI_SMC_ID 0x82000010
#define YD_RK3572_SCMI_CLK_GPU 462
#define YD_RK3572_GPU_DEFAULT_RATE_HZ 300000000
#define YD_RK3572_GPU_PHYS 0x2d000000
#define YD_RK3572_GPU_SIZE 0x200000
#define YD_RK3572_GPU_MAP_MIN 0xa0000 /* board::ok3572_c_gpu::GPU_MAP_MIN */
#define YD_RK3572_GPU_IRQ_GPU 334 /* GIC SPI numbers */
#define YD_RK3572_GPU_IRQ_MMU 332
#define YD_RK3572_GPU_IRQ_JOB 333
#define YD_RK3572_GPU_STOP_POWER 16 /* the SoC's power-on stopped: refusal and detail as power's */
#define YD_RK3572_GPU_REFUSAL_RATE 34 /* power's refusal: the rate read back is refused */
#define YD_RK3572_GPU_STEP_DOMAIN 1 /* PD_GPU's switch: PMU and SYS_GRF words */
#define YD_RK3572_GPU_STEP_GATES 2 /* the CRU gates */
#define YD_RK3572_GPU_STEP_CLOCK 3 /* the SCMI clock: three SMCs */

struct yd_rk3572_bases {
	uintptr_t cru;
	uintptr_t pmu;
	uintptr_t grf;     /* SYS_GRF */
	uintptr_t qos;     /* the QoS block itself (YD_RK3572_QOS_GPU_PHYS) */
	uintptr_t shaping; /* the shaping word itself (YD_RK3572_SHAPING_GPU_PHYS) */
	uintptr_t shmem;   /* the SCMI channel (YD_RK3572_SCMI_SHMEM_PHYS) */
};

/* What the power-on read and did; a 64-bit value is two words, lo first.
 * refusal: 0; 2..10 PD_GPU (2 power, 3 idle acknowledge, 4 idle state, 5
 * memory chain, 6 memory off, 7 memory on, 10 firmware shift; detail: the
 * word polled, read last); 20 a CRU gate stayed gated (detail hi: its bit,
 * lo: CLKGATE_CON(84)); 30 the SMC channel refused (detail hi: the SCMI
 * clock message, lo: -1 the channel read busy, -2 the request is too long,
 * -3 the SMC returned a non-zero x0, -4 the channel was not freed, -5 the
 * channel's error bit, -6 the reply's length); 31 the firmware answered a
 * non-zero SCMI status (status); 32 a malformed reply; 33 a request too
 * long; 34 the rate read back is refused (detail: the rate, Hz). */
struct yd_rk3572_gpu_power {
	uint32_t on;             /* 1: every step ran */
	uint32_t pd_before[9];   /* PWR, MEM_STATUS, CHAIN_STATUS, REQ, ACK, IDLE (each +4),
				  * REPAIR_STATUS, CLK_UNGATE+4, SYS_GRF 0x140, as found */
	uint32_t cru_before[3];  /* CLKSEL_CON(202), CLKSEL_CON(203), CLKGATE_CON(84), as found */
	uint32_t pd_done;        /* 1: PD_GPU read on */
	uint32_t pd_was_there;   /* it already was: nothing written */
	uint32_t pd_mem_reset;   /* the memory reset ran */
	uint32_t pd_waited_us[4]; /* power, idle acknowledge, idle state, firmware shift */
	uint32_t gates_done;     /* 1: every gate read open */
	uint32_t opened;         /* the CLKGATE_CON(84) bits opened */
	uint32_t clock_done;     /* 1: the SCMI clock answered an accepted rate */
	uint32_t asked_hz[2];
	uint32_t rate_hz[2];     /* CLOCK_RATE_GET after the enable */
	uint32_t measured;       /* 1: soc::rk3572::MEASURED_RATE_HZ holds measured_hz and any
				  * other rate is refused; 0: not measured yet, rate_hz is
				  * the value to put there */
	uint32_t measured_hz[2];
	uint32_t cru_after[3];   /* the three CRU words after the clock was on */
	uint32_t smc_x0[2];      /* x0 of the last SMC */
	uint32_t refusal;
	uint32_t message;        /* the SCMI clock message of a clock refusal, else 0 */
	int32_t status;          /* the SCMI status of refusal 31, else 0 */
	uint32_t detail[2];
};
_Static_assert(sizeof(struct yd_rk3572_bases) == 48, "ffi::rk3572 YdRk3572Bases");
_Static_assert(sizeof(struct yd_rk3572_gpu_power) == 160, "ffi::rk3572 YdRk3572GpuPower");
_Static_assert(offsetof(struct yd_rk3572_gpu_power, pd_done) == 52, "ffi::rk3572 YdRk3572GpuPower");
_Static_assert(offsetof(struct yd_rk3572_gpu_power, clock_done) == 88, "ffi::rk3572 YdRk3572GpuPower");
_Static_assert(offsetof(struct yd_rk3572_gpu_power, cru_after) == 120, "ffi::rk3572 YdRk3572GpuPower");
_Static_assert(offsetof(struct yd_rk3572_gpu_power, refusal) == 140, "ffi::rk3572 YdRk3572GpuPower");
_Static_assert(offsetof(struct yd_rk3572_gpu_power, detail) == 152, "ffi::rk3572 YdRk3572GpuPower");

int yd_rk3572_osal_up(const struct yd_rk3572_bases *b, uint64_t (*smc)(uint32_t fid),
		      void (*on_step)(uint32_t step, const struct yd_rk3572_gpu_power *so_far),
		      uintptr_t gpu, size_t gpu_len, const void *blob, size_t blob_len,
		      uint32_t timer_hz, const struct yd_t6_osal_mem *mem,
		      int (*clean)(uintptr_t addr, size_t len), void (*delay_us)(uint32_t us),
		      void (*on_handover)(const struct yd_t6_gpu_up *h), struct yd_t6_gpu_up *z1,
		      struct yd_rk3572_gpu_power *power, struct yd_t6_submit_up *out);

/* The same steps one at a time, for the board's GPU probe
 * (tools/probes/ok3572_c/ok3572_gpu; features rk3572 rk3588 mali):
 *   yd_rk3572_gpu_clock_rate  CLOCK_RATE_GET of SCMI clock 462, nothing set
 *                             or switched: the rate the BL31 holds, into
 *                             hz (lo, hi). 0; -EIO (out's refusal, message,
 *                             status, detail, smc_x0 say why); -EINVAL.
 *   yd_rk3572_gpu_power_on    the power-on alone (yd_rk3572_osal_up's first
 *                             part); no GPU register is touched. 0 (out->on
 *                             1); -EIO (out says where it stopped; what was
 *                             switched on stays on); -EINVAL.
 *   yd_rk3572_gpu_ident       the identity registers of the GPU mapped at
 *                             gpu, reads only, after a power-on that
 *                             returned 0 (a read with PD_GPU off is an
 *                             external abort), and what gpu::mali makes of
 *                             them. 0, -EINVAL.
 *   yd_rk3572_fw_up           the power-on, GPU_ID, the soft reset, the L2,
 *                             AS0 over the firmware's sections, the load,
 *                             the MCU's boot, the global configuration and
 *                             one PING (yd_t6_fw_up's steps after this SoC's
 *                             power-on); nothing started after. The
 *                             arguments are yd_t6_fw_up's with b, smc and
 *                             on_step for the RK3588's bases; z1 and power as
 *                             yd_rk3572_osal_up writes them. 0, -EIO
 *                             (out->step), -EINVAL. */
#define YD_RK3572_GPU_MODEL_NONE 0 /* gpu::mali::identify does not take this GPU_ID */
#define YD_RK3572_GPU_MODEL_G710 1
#define YD_RK3572_GPU_MODEL_G510 2
#define YD_RK3572_GPU_MODEL_G310 3
#define YD_RK3572_GPU_MODEL_G610 4

struct yd_rk3572_gpu_ident {
	uint32_t gpu_id;
	uint32_t l2_features;
	uint32_t core_features;
	uint32_t tiler_features;
	uint32_t mem_features;
	uint32_t mmu_features;
	uint32_t as_present;
	uint32_t csf_id;
	uint32_t shader_present[2];
	uint32_t tiler_present[2];
	uint32_t l2_present[2];
	uint32_t coherency_features;
	uint32_t gpu_status;
	uint32_t mcu_status;
	uint32_t model;      /* YD_RK3572_GPU_MODEL_* */
	uint32_t variant;    /* CORE_FEATURES & 0xff: the back end's model row (src/mali/model.rs) */
	uint32_t fw_arch[2]; /* arm/mali/arch<major>.<minor>, panthor's firmware directory */
	uint32_t mmu_served; /* 1: gpu::mali::pgtable serves MMU_FEATURES */
};
_Static_assert(sizeof(struct yd_rk3572_gpu_ident) == 88, "ffi::rk3572 YdRk3572GpuIdent");
_Static_assert(offsetof(struct yd_rk3572_gpu_ident, core_features) == 8, "ffi::rk3572 YdRk3572GpuIdent");
_Static_assert(offsetof(struct yd_rk3572_gpu_ident, model) == 68, "ffi::rk3572 YdRk3572GpuIdent");
_Static_assert(offsetof(struct yd_rk3572_gpu_ident, mmu_served) == 84, "ffi::rk3572 YdRk3572GpuIdent");

int yd_rk3572_gpu_clock_rate(const struct yd_rk3572_bases *b, uint64_t (*smc)(uint32_t fid),
			     uint32_t hz[2], struct yd_rk3572_gpu_power *out);
int yd_rk3572_gpu_power_on(const struct yd_rk3572_bases *b, uint64_t (*smc)(uint32_t fid),
			   void (*delay_us)(uint32_t us),
			   void (*on_step)(uint32_t step, const struct yd_rk3572_gpu_power *so_far),
			   struct yd_rk3572_gpu_power *out);
int yd_rk3572_gpu_ident(uintptr_t gpu, struct yd_rk3572_gpu_ident *out);
int yd_rk3572_fw_up(const struct yd_rk3572_bases *b, uint64_t (*smc)(uint32_t fid),
		    void (*on_step)(uint32_t step, const struct yd_rk3572_gpu_power *so_far),
		    uintptr_t gpu, size_t gpu_len, const void *blob, size_t blob_len,
		    const struct yd_t6_fw_backing *backings, uint32_t n_backings, void *pool,
		    uint32_t pool_pages, uint64_t tables_pa, uint32_t timer_hz,
		    int (*clean)(uintptr_t addr, size_t len), void (*delay_us)(uint32_t us),
		    void (*on_handover)(const struct yd_t6_gpu_up *h), struct yd_t6_gpu_up *z1,
		    struct yd_rk3572_gpu_power *power, struct yd_t6_fw_up *out);

/* yd_imx95_scmi_survey: the read-only SCMI survey of the probe imx95_scmi
 * (soc::imx95::survey; feature imx95): the base protocol's discovery, every
 * listed protocol's version and attributes, then the GPU's and the
 * display's power domains (14, 13, 3), performance domains (9, 12, 11) and
 * clocks, one fact a line ("key = value", no newline) to line(). Sends
 * only messages that read. counts gets facts, refused (a non-zero SCMI
 * status), broken (the transport or the reply's form). 0, -EIO (the base
 * version was not answered: the channel is dead; one line said so),
 * -EINVAL. */
#define YD_IMX95_SURVEY_LINE_MAX 160 /* soc::imx95::survey::LINE_MAX */
int yd_imx95_scmi_survey(int (*scmi)(const uint8_t *tx, size_t tx_len, uint8_t *rx, size_t rx_cap),
			 void (*line)(const char *s, size_t len), uint32_t counts[3]);
int yd_t6_osal_alloc(size_t size, struct osal_gpu_mem *out);
int yd_t6_osal_free(struct osal_gpu_mem *mem);
void yd_t6_osal_frame_open(bool open);
int yd_t6_osal_map_phys(uint64_t phys, size_t size, struct osal_gpu_mem *out);
int64_t yd_t6_osal_submit(uint64_t stream_gpu, uint32_t stream_bytes);
int yd_t6_osal_wait(int64_t fence, int64_t timeout_us);
int64_t yd_t6_osal_completed(void);
int yd_t6_osal_shutdown(void);
int yd_t6_osal_gpu(struct osal_mali_gpu *out);
int yd_t6_osal_heap(struct osal_mali_heap *out);
int yd_t6_osal_threads(struct osal_mali_threads *out);
int yd_t6_osal_counts(struct yd_t6_osal_counts *out);

/* yd_imx95_display_*: the Verdin iMX95's picture on X4, the Toradex 10.1"
 * DSI display (ffi::imx95_display over board::verdin_imx95_display, the
 * twelve steps of driver/docs/imx95-display.md section 4(b); feature
 * imx95). `scmi` is yd_imx95_osal_up's channel (one per image, shared with
 * the GPU's power-on). `bases` holds where the image mapped each block, at
 * least YD_IMX95_*_SIZE bytes from YD_IMX95_*_PHYS (Device memory). `env`
 * serves the bridge: I2C bus YD_IMX95_DISPLAY_BRIDGE_BUS is the SN65DSI83
 * (0x2C on LPI2C3), GPIO line YD_IMX95_DISPLAY_LINE_EN its EN (the module's
 * PCAL6416A at 0x20 on LPI2C2, line 3), the waits busy. `fb` is the
 * physical address of a YD_IMX95_DISPLAY_WIDTH x _HEIGHT XRGB8888 buffer,
 * rows `stride` bytes apart (a multiple of 4, at least WIDTH x 4); the DPU
 * has no IOMMU and does not snoop the CPU's caches.
 *   up    0, -EBUSY (already up), -EINVAL (a missing block, buffer or
 *         callback: nothing sent or written), -EIO (a step stopped: `stop`
 *         names the side, the error is one log line through env; final),
 *         -ENODEV (after a stopped up or a down)
 *   flip  another buffer of the up's stride from the next frame, waited
 *         for (ExtDst0's shadow load, at most three frames): 0 (also for
 *         the buffer already shown), -EINVAL (not fetchable: nothing
 *         written), -ETIMEDOUT (no shadow load; logged), -ENODEV (not up)
 *   down  backlight, bridge, DSI host and PHY, CAMERA, then stream 0 and
 *         DISPLAY: 0, -EIO (logged), -ENODEV (not up)
 * One thread only. */
#define YD_IMX95_DPU_PHYS            0x4b400000 /* soc::imx95::dpu::DPU_BASE */
#define YD_IMX95_DPU_SIZE            0x400000
#define YD_IMX95_DISPLAY_CSR_PHYS    0x4b010000 /* soc::imx95::display::CSR_BASE */
#define YD_IMX95_DISPLAY_CSR_SIZE    0x10000
#define YD_IMX95_INTERLEAVER_PHYS    0x4b0d0000 /* soc::imx95::display::INTERLEAVER_BASE */
#define YD_IMX95_INTERLEAVER_SIZE    0x20000
#define YD_IMX95_DSI_PHYS            0x4acf0000 /* soc::imx95::combo_phy::DSI_BASE */
#define YD_IMX95_DSI_SIZE            0x10000
#define YD_IMX95_DSI_STREAM_CSR_PHYS 0x4ad00000 /* combo_phy::STREAM_CSR_BASE */
#define YD_IMX95_DSI_STREAM_CSR_SIZE 0x10000
#define YD_IMX95_DSI_MASTER_CSR_PHYS 0x4ad10000 /* combo_phy::MASTER_CSR_BASE */
#define YD_IMX95_DSI_MASTER_CSR_SIZE 0x10000
#define YD_IMX95_COMBO_PHY_CSR_PHYS  0x4ad20000 /* combo_phy::PHY_CSR_BASE */
#define YD_IMX95_COMBO_PHY_CSR_SIZE  0x1000
#define YD_IMX95_CSI1_PHYS           0x4ad40000 /* combo_phy::CSI1_BASE (its PHY test interface) */
#define YD_IMX95_CSI1_SIZE           0x10000
#define YD_IMX95_TPM6_PHYS           0x42510000 /* board::verdin_imx95_dsi::TPM6_BASE */
#define YD_IMX95_TPM6_SIZE           0x1000
#define YD_IMX95_DISPLAY_WIDTH       1280 /* board::verdin_imx95_dsi::PANEL */
#define YD_IMX95_DISPLAY_HEIGHT      800
#define YD_IMX95_DISPLAY_BRIDGE_BUS  0 /* ip::sn65dsi8x::BUS */
#define YD_IMX95_DISPLAY_LINE_EN     0 /* ip::sn65dsi8x::LINE_EN */
/* struct yd_imx95_display's state and stop */
#define YD_IMX95_DISPLAY_NEW         0
#define YD_IMX95_DISPLAY_UP          1
#define YD_IMX95_DISPLAY_FAILED      2
#define YD_IMX95_DISPLAY_DOWN        3
#define YD_IMX95_DISPLAY_STOP_DPU    1 /* soc::imx95::display: power, pixel clock, DPU, flip */
#define YD_IMX95_DISPLAY_STOP_DSI    2 /* board::verdin_imx95_dsi: CAMERA, host, PHY, bridge, PWM */

struct yd_imx95_display_bases {
	uintptr_t dpu, csr, interleaver;              /* DPU, display CSR, interleaver */
	uintptr_t dsi, stream, master, phy_csr, csi1; /* DW host, camera mix CSRs, CSI-1 */
	uintptr_t tpm;                                /* TPM6, the backlight */
};

/* All zero before the first up; the caller keeps it. */
struct yd_imx95_display {
	uint64_t fb;            /* the buffer the DPU scans */
	uint32_t stride;        /* every buffer's */
	uint32_t state;         /* YD_IMX95_DISPLAY_NEW .. _DOWN */
	uint32_t width, height; /* the mode shown */
	uint32_t pix_hz[2];     /* DISP1PIX as the System Manager made it, lo first */
	uint32_t level;         /* the DISP performance level */
	uint32_t sync_us;       /* FrameGen0's wait for sync */
	uint32_t lane_kbps;     /* the DSI lane rate the PHY PLL makes */
	uint32_t link_irq_stat; /* the bridge's IRQ_STAT after video on: 0 is a clean link */
	uint32_t host_version;  /* the DW host's VERSION */
	uint32_t backlight;     /* level of 255 */
	uint32_t flips;         /* flips that changed the address */
	uint32_t flip_us;       /* the last flip's wait */
	uint32_t stop;          /* 0, YD_IMX95_DISPLAY_STOP_DPU or _DSI */
	uint32_t reserved;
};
_Static_assert(sizeof(struct yd_imx95_display_bases) == 72, "ffi::imx95_display YdImx95DisplayBases");
_Static_assert(offsetof(struct yd_imx95_display_bases, tpm) == 64, "ffi::imx95_display YdImx95DisplayBases");
_Static_assert(sizeof(struct yd_imx95_display) == 72, "ffi::imx95_display YdImx95Display");
_Static_assert(offsetof(struct yd_imx95_display, stride) == 8, "ffi::imx95_display YdImx95Display");
_Static_assert(offsetof(struct yd_imx95_display, pix_hz) == 24, "ffi::imx95_display YdImx95Display");
_Static_assert(offsetof(struct yd_imx95_display, stop) == 64, "ffi::imx95_display YdImx95Display");

int yd_imx95_display_up(int (*scmi)(const uint8_t *tx, size_t tx_len, uint8_t *rx, size_t rx_cap),
			const struct yd_imx95_display_bases *bases, const struct yd_env *env,
			uint64_t fb, uint32_t stride, struct yd_imx95_display *d);
int yd_imx95_display_flip(const struct yd_imx95_display_bases *bases, const struct yd_env *env,
			  uint64_t fb, struct yd_imx95_display *d);
int yd_imx95_display_down(int (*scmi)(const uint8_t *tx, size_t tx_len, uint8_t *rx,
					size_t rx_cap),
			  const struct yd_imx95_display_bases *bases, const struct yd_env *env,
			  struct yd_imx95_display *d);

/* yd_imx95_lvds_*: the Verdin iMX95's picture on X12, the Toradex 10.1"
 * LVDS display on the Mallow's native LVDS connector (ffi::imx95_lvds over
 * board::verdin_imx95_lvds, the steps of driver/docs/imx95-display.md
 * section 4(b'); feature imx95). `scmi`, `fb`, `stride` and the states are
 * yd_imx95_display_*'s (YD_IMX95_DISPLAY_NEW .. _DOWN, the same
 * YD_IMX95_DISPLAY_WIDTH x _HEIGHT panel size). `bases` holds the DPU, the
 * display CSR and the interleaver as yd_imx95_display_bases does, the LVDS
 * CSR, TPM5 (the backlight PWM) and GPIO5 (its enable, GPIO5_IO04), each at
 * least YD_IMX95_*_SIZE bytes from YD_IMX95_*_PHYS (Device memory). `env`
 * serves only the waits and the log: no I2C, no env GPIO.
 *   up    0, -EBUSY, -EINVAL (nothing sent or written), -EIO (`stop` names
 *         the side; one log line; final), -ENODEV
 *   flip  as yd_imx95_display_flip
 *   down  backlight (enable low, PWM, TPM5's clock), the LDB, then stream
 *         0, the LDB PLL and DISPLAY: 0, -EIO (logged), -ENODEV
 * One thread only. */
#define YD_IMX95_LDB_PHYS            0x4b0c0000 /* soc::imx95::ldb::LDB_BASE */
#define YD_IMX95_LDB_SIZE            0x10000
#define YD_IMX95_TPM5_PHYS           0x42500000 /* board::verdin_imx95_lvds::TPM5_BASE */
#define YD_IMX95_TPM5_SIZE           0x1000
#define YD_IMX95_GPIO5_PHYS          0x43850000 /* board::verdin_imx95_lvds::GPIO5_BASE */
#define YD_IMX95_GPIO5_SIZE          0x1000
/* struct yd_imx95_lvds's stop */
#define YD_IMX95_LVDS_STOP_DPU       1 /* soc::imx95::display: power, LDB PLL, DPU, flip */
#define YD_IMX95_LVDS_STOP_BACKLIGHT 2 /* TPM5's clock or the PWM; the picture runs, dark */

struct yd_imx95_lvds_bases {
	uintptr_t dpu, csr, interleaver; /* DPU, display CSR, interleaver */
	uintptr_t ldb;                   /* LVDS CSR */
	uintptr_t tpm, gpio;             /* TPM5 and GPIO5: the backlight */
};

/* All zero before the first up; the caller keeps it. */
struct yd_imx95_lvds {
	uint64_t fb;            /* the buffer the DPU scans */
	uint32_t stride;        /* every buffer's */
	uint32_t state;         /* YD_IMX95_DISPLAY_NEW .. _DOWN */
	uint32_t width, height; /* the mode shown */
	uint32_t pix_hz[2];     /* LDBPLL / 7 as the System Manager made it, lo first */
	uint32_t level;         /* the DISP performance level */
	uint32_t sync_us;       /* FrameGen0's wait for sync */
	uint32_t ldb[4];        /* the LVDS CSR's four words read back after the start */
	uint32_t tpm_hz;        /* TPM5's clock */
	uint32_t backlight;     /* level of 255 */
	uint32_t flips;         /* flips that changed the address */
	uint32_t flip_us;       /* the last flip's wait */
	uint32_t stop;          /* 0, YD_IMX95_LVDS_STOP_DPU or _BACKLIGHT */
	uint32_t reserved;
};
_Static_assert(sizeof(struct yd_imx95_lvds_bases) == 48, "ffi::imx95_lvds YdImx95LvdsBases");
_Static_assert(offsetof(struct yd_imx95_lvds_bases, gpio) == 40, "ffi::imx95_lvds YdImx95LvdsBases");
_Static_assert(sizeof(struct yd_imx95_lvds) == 80, "ffi::imx95_lvds YdImx95Lvds");
_Static_assert(offsetof(struct yd_imx95_lvds, ldb) == 40, "ffi::imx95_lvds YdImx95Lvds");
_Static_assert(offsetof(struct yd_imx95_lvds, stop) == 72, "ffi::imx95_lvds YdImx95Lvds");

int yd_imx95_lvds_up(int (*scmi)(const uint8_t *tx, size_t tx_len, uint8_t *rx, size_t rx_cap),
		     const struct yd_imx95_lvds_bases *bases, const struct yd_env *env, uint64_t fb,
		     uint32_t stride, struct yd_imx95_lvds *d);
int yd_imx95_lvds_flip(const struct yd_imx95_lvds_bases *bases, const struct yd_env *env, uint64_t fb,
		       struct yd_imx95_lvds *d);
int yd_imx95_lvds_down(int (*scmi)(const uint8_t *tx, size_t tx_len, uint8_t *rx, size_t rx_cap),
		       const struct yd_imx95_lvds_bases *bases, const struct yd_env *env,
		       struct yd_imx95_lvds *d);

/* D2, the display a crash kexec left running, adopted (board::nanopc_t6_display
 * over ip::vop2 and ip::rk_iommu; feature rk3588): read what Linux left
 * (PD_VOP usable, its CRU gates open, VERSION_INFO, VP0 running in
 * 1024x768@60 or 1920x1080@60 with DSP_CTRL 0xf and DSP_BG 0, HDMI0 fed by
 * VP0, the Esmart power on), then turn every window but Esmart0 off and wait
 * a frame, turn both vop_mmu sets' paging off, make Esmart0 VP0's only layer,
 * show the buffer at physical fb_pa (1024x768 XRGB8888, stride 4096, below
 * 4 GiB) at the screen's origin and wait a frame. 0 when Esmart0 shows it,
 * -EIO when a step stopped (stop names it; the steps up to _ESMART_POWER
 * write nothing), -EINVAL for a null argument. The bases are mappings: the
 * VOP (0xfdd90000, 0x2000 bytes),
 * the two vop_mmu sets (0xfdd97e00, 0xfdd97f00), the PMU (0xfd8d8000), the
 * CRU (0xfd7c0000; CLKGATE_CON(52) and (60) are read), sys_grf
 * (0xfd58c000), the HDPTX PHY0 GRF (0xfd5e0000) and the HDMI QP TX0
 * (0xfde80000), a page each. */
#define YD_T6_DISPLAY_STOP_NONE         0 /* Esmart0 shows the buffer */
#define YD_T6_DISPLAY_STOP_VOP_DOMAIN   1 /* PD_VOP not powered or idle (detail: PMU REPAIR) */
#define YD_T6_DISPLAY_STOP_VOP_CLOCK    2 /* a PD_VOP clock or HCLK_VOP gated (index: bit, detail: CLKGATE_CON(52)) */
#define YD_T6_DISPLAY_STOP_VERSION      3 /* VERSION_INFO is not 0x40176786 (detail) */
#define YD_T6_DISPLAY_STOP_STANDBY      4 /* VP0 in STANDBY (detail: DSP_CTRL) */
#define YD_T6_DISPLAY_STOP_VP_STATE     5 /* VP0 DSP_CTRL not 0xf (index 0) or DSP_BG not 0 (index 1) (detail) */
#define YD_T6_DISPLAY_STOP_MODE         6 /* VP0 timing none of the modes: word index differs (detail: read) */
#define YD_T6_DISPLAY_STOP_ROUTE        7 /* HDMI0 not enabled on VP0 (detail: DSP_IF_EN) */
#define YD_T6_DISPLAY_STOP_ESMART_POWER 8 /* SYS_PD_CTRL bit 7 set (detail) */
#define YD_T6_DISPLAY_STOP_TAKE_OVER    9 /* vop2 take_over (refusal: vop2 Refusal, detail) */
#define YD_T6_DISPLAY_STOP_IOMMU        10 /* a vop_mmu set keeps paging (refusal, index: set, detail: STATUS) */
#define YD_T6_DISPLAY_STOP_OVERLAY      11 /* vop2 overlay_single (refusal, detail) */
#define YD_T6_DISPLAY_STOP_WINDOW       12 /* vop2 window_show refused the buffer (refusal) */
#define YD_T6_DISPLAY_STOP_FRAME        13 /* no frame start after the window (refusal, detail) */
#define YD_T6_DISPLAY_STOP_SHOWN        14 /* read-back index 0 YRGB_MST, 1 enable, 2 PORT_SEL, 3 LAYER_SEL (detail) */

struct yd_t6_display_bases {
	uintptr_t vop;
	uintptr_t vop_mmu[2];
	uintptr_t pmu;
	uintptr_t cru;
	uintptr_t sys_grf;
	uintptr_t phy_grf;
	uintptr_t hdmi;
};

struct yd_t6_display_adopt {
	uint32_t stop;          /* YD_T6_DISPLAY_STOP_* */
	uint32_t refusal;
	uint32_t index;
	uint32_t detail;
	/* as found */
	uint32_t pd_vop[6];     /* PD_VOP's PWR, STATUS, IDLE_REQ, IDLE_ACK, IDLE_ST, REPAIR */
	uint32_t cru_gate52;    /* CLKGATE_CON(52) */
	uint32_t version;
	uint32_t dsp_ctrl[4];   /* VP0..VP3 */
	uint32_t timing[4];     /* VP0 HTOTAL_HS_END, HACT_ST_END, VTOTAL_VS_END, VACT_ST_END */
	uint32_t dsp_if_en;
	uint32_t pd_ctrl;       /* SYS_PD_CTRL */
	uint32_t layer_sel;     /* OVL_LAYER_SEL */
	uint32_t port_sel;      /* OVL_PORT_SEL */
	uint32_t cluster0[2];   /* Cluster0 WIN_CTRL0, CLUSTER_CTRL */
	uint32_t esmart0_ctrl;  /* Esmart0 REGION0_CTRL */
	uint32_t mmu_status[2]; /* vop_mmu STATUS, DTE_ADDR of each set */
	uint32_t mmu_dte[2];
	/* what it did */
	uint32_t running;       /* ports found running, bit n = VPn */
	uint32_t off;           /* windows turned off: bit n Cluster n, bit 4 + n Esmart n */
	uint32_t mmu_status_now[2];
	uint32_t mmu_timeout;   /* a stall time-out with paging off all the same, 0 none */
	uint32_t ovl_layer_sel; /* written */
	uint32_t ovl_port_sel;
	uint32_t ovl_waited_us;
	uint32_t fb;            /* the buffer's physical address */
	uint32_t stride;
	uint32_t cfg_done_written; /* REG_CFG_DONE right after the window's write */
	uint32_t cfg_done_after;   /* and after the next frame start */
	uint32_t frame_waited_us;
	uint32_t shown[4];      /* after it: YRGB_MST, REGION0_CTRL, OVL_PORT_SEL, OVL_LAYER_SEL */
};

/* Section 5's read-backs of driver/docs/nanopc-t6-display.md. */
struct yd_t6_display_status {
	uint32_t refusal;       /* a frame wait's or the check's vop2 Refusal, 0 none */
	uint32_t detail;
	uint32_t frame_start;   /* over the check's wait: 1 = seen */
	uint32_t underflow;     /* POST_BUF_EMPTY */
	uint32_t bus_error[2];  /* SYS0, SYS1 */
	uint32_t raw;           /* VP0 INT_RAW_STATUS */
	uint32_t frames;        /* frame starts timed */
	uint32_t frames_us;     /* between the first and the last */
	uint32_t vop[15];       /* VERSION, SYS_PD_CTRL, REG_CFG_DONE, DSP_IF_EN, DSP_CTRL,
				 * HTOTAL_HS_END, VTOTAL_VS_END, OVL_PORT_SEL, OVL_LAYER_SEL,
				 * REGION0_CTRL, YRGB_MST, REGION0_VIR, INT_RAW_STATUS,
				 * SYS0_INT_STATUS, SYS1_INT_STATUS */
	uint32_t soc_status1;   /* sys_grf SOC_STATUS1: HDMI0 HPD in bit 16 */
	uint32_t phy_status;    /* HDPTX PHY0 GRF STATUS: PLL_LOCK_DONE 3, PHY_CLK_RDY 2, PHY_RDY 1 */
	uint32_t vo1_usable;    /* PD_VO1 usable and PCLK_HDMITX0 open: the words below are read
				 * only when 1 */
	uint32_t cmu[3];        /* CMU_STATUS, CMU_VIDQPCLK_FREQ, CMU_LINKQPCLK_FREQ */
	uint32_t monitor[7];    /* VIDEO_MONITOR_STATUS0..6 */
	uint32_t cru_gate60;    /* CLKGATE_CON(60), read when PD_VO1 is usable (PCLK_HDMITX0 bit 11) */
};

/* The pattern of section 5 into fb (height rows of stride_bytes, width pixels):
 * red, green / blue, yellow quadrants, a white 1-pixel border. 0 or -EINVAL. */
int yd_t6_display_pattern(uint32_t *fb, uint32_t width, uint32_t height, uint32_t stride_bytes);

int yd_t6_display_adopt(const struct yd_t6_display_bases *b, uint64_t fb_pa,
			void (*delay_us)(uint32_t us), struct yd_t6_display_adopt *out);

/* After a successful adopt: the frame check over wait_us, frames frame starts timed
 * with now_us() (microseconds), then the reads. 0, -EIO (out->refusal), -EINVAL. */
int yd_t6_display_status(const struct yd_t6_display_bases *b, uint32_t wait_us, uint32_t frames,
			 uint64_t (*now_us)(void), void (*delay_us)(uint32_t us),
			 struct yd_t6_display_status *out);

/* D8, the display brought up from cold after a normal kexec
 * (board::nanopc_t6_display_cold over soc::rk3588_display_chain with the
 * T6's configuration; feature rk3588): power, clocks and resets, the GRF
 * words, the PHY at 65 MHz, DCLK_VOP0 on the PHY, the HDMI controller bound,
 * VP0 at 1024x768@60 started, the controller enabled in DVI once VP0's
 * video clock reaches it (Linux's order: the VOP, then the controller),
 * Esmart0 on the buffer at physical fb_pa
 * (1024x768 XRGB8888, stride 4096, below 4 GiB, drawn and cleaned by the
 * caller), then the video check. Each stage logs a line on env before its
 * first access ("t6 display: stage N NAME"), so a hang names its stage.
 * stop_after 0 runs to the end, N (1..8) stops after stage N. 0 when the
 * chain ran through, -ECANCELED when it stopped after stop_after as asked,
 * -EIO when a stage failed (out names it), -EINVAL for a null argument, an
 * unknown flag or stop_after > 8 (nothing read). The bases are those of
 * the adopt with two differences: the CRU mapping covers the PMU1 CRU too
 * (0xfd7c0000, 0x31000 bytes), and the HDMI QP TX0's covers 0x5000 bytes;
 * then vop_grf (0xfd5a4000) and vo1_grf (0xfd5a8000), a page each, and the
 * HDPTX PHY0 (0xfed60000, 0x2000 bytes). */
/* The physical bases the display probes map (driver/docs/nanopc-t6-display.md
 * section 1; soc::rk3588_display_chain::RK3588). The entries take mappings,
 * and a mapped address says nothing about which block it is: the chain is
 * HDMI0's (it binds the controller as Port::Hdmi0, routes VP0 to HDMI0 and
 * runs PHY0), so the controller, the PHY and its GRF mapped must be HDMI0's,
 * and this list is where that is fixed. A Rust test holds each value to the
 * crate's constant. */
#define YD_T6_DISPLAY_VOP_PHYS        0xfdd90000u
#define YD_T6_DISPLAY_VOP_MMU_PHYS    0xfdd97000u /* the page of the two sets, +0xe00 and +0xf00 */
#define YD_T6_DISPLAY_PMU_PHYS        0xfd8d8000u
#define YD_T6_DISPLAY_CRU_PHYS        0xfd7c0000u /* the PMU1 CRU at +0x30000 */
#define YD_T6_DISPLAY_SYS_GRF_PHYS    0xfd58c000u
#define YD_T6_DISPLAY_VOP_GRF_PHYS    0xfd5a4000u
#define YD_T6_DISPLAY_VO1_GRF_PHYS    0xfd5a8000u
#define YD_T6_DISPLAY_HDMI0_PHYS      0xfde80000u /* DW HDMI QP TX0 */
#define YD_T6_DISPLAY_HDPTX0_PHYS     0xfed60000u /* HDMI0's PHY */
#define YD_T6_DISPLAY_HDPTX0_GRF_PHYS 0xfd5e0000u /* hdptxphy0_grf */

#define YD_T6_DISPLAY_COLD_POWER_CYCLE    (1u << 0) /* every block off and in reset first */
#define YD_T6_DISPLAY_COLD_FORCE_COLD     (1u << 1) /* stop a port found running */
#define YD_T6_DISPLAY_COLD_MODE_1920X1080 (1u << 2) /* 1920x1080@60 in place of 1024x768@60 */

#define YD_T6_DISPLAY_COLD_STAGE_START      1 /* the checks; what runs read (and stopped, powered off) */
#define YD_T6_DISPLAY_COLD_STAGE_POWER      2 /* PD_VOP, PD_VO1, the gates and resets */
#define YD_T6_DISPLAY_COLD_STAGE_GRF        3 /* vop_grf GRF_VOP_CON2, vo1_grf GRF_VO1_CON0 */
#define YD_T6_DISPLAY_COLD_STAGE_PHY        4 /* the PHY's PLL locked, its lanes ready */
#define YD_T6_DISPLAY_COLD_STAGE_DCLK       5 /* DCLK_VOP0 on the PHY's PLL */
#define YD_T6_DISPLAY_COLD_STAGE_CONTROLLER 6 /* the HDMI controller bound (enabled in stage 7) */
#define YD_T6_DISPLAY_COLD_STAGE_VOP        7 /* VP0 started, the controller enabled, Esmart0 shown */
#define YD_T6_DISPLAY_COLD_STAGE_VIDEO      8 /* the read-backs of the picture */

#define YD_T6_DISPLAY_COLD_ERROR_NONE           0  /* ran through */
#define YD_T6_DISPLAY_COLD_ERROR_STOPPED        1  /* stop_after reached */
#define YD_T6_DISPLAY_COLD_ERROR_MODE           2  /* the mode does not fit VP0 or the controller */
#define YD_T6_DISPLAY_COLD_ERROR_PHY            3  /* refusal: hdptx Refusal, detail: its word */
#define YD_T6_DISPLAY_COLD_ERROR_VOP            4  /* refusal: vop2 Refusal, detail: its read-back */
#define YD_T6_DISPLAY_COLD_ERROR_FOUND_RUNNING  5  /* detail: the ports running, bit n = VPn */
#define YD_T6_DISPLAY_COLD_ERROR_STANDBY        6  /* as _VOP: a running port did not stop */
#define YD_T6_DISPLAY_COLD_ERROR_DISPLAY        7  /* index: 1 clock, 2 domain (refusal: PdRefusal), 3 gate; detail */
#define YD_T6_DISPLAY_COLD_ERROR_GRF            8  /* index: GRF << 16 | offset (1 vop_grf, 2 vo1_grf); detail: the word */
#define YD_T6_DISPLAY_COLD_ERROR_GATE           9  /* detail: the CLKGATE_CON read */
#define YD_T6_DISPLAY_COLD_ERROR_DCLK_MUX       10 /* detail: CLKSEL_CON(112) read */
#define YD_T6_DISPLAY_COLD_ERROR_HDMI           11 /* refusal: dw_hdmi_qp Refusal, detail: its word */
#define YD_T6_DISPLAY_COLD_ERROR_IOMMU          12 /* refusal: rk_iommu Refusal, index: set, detail: STATUS */
#define YD_T6_DISPLAY_COLD_ERROR_VIDEO          13 /* detail: the video checks that failed */
#define YD_T6_DISPLAY_COLD_ERROR_VOP_UNREADABLE 14 /* index: 1 domain, 2 gate, 3 reset */
#define YD_T6_DISPLAY_COLD_ERROR_UNCLOCKED      15 /* detail: the ports without a pixel clock */

struct yd_t6_display_cold_bases {
	struct yd_t6_display_bases display; /* the adopt's; cru and hdmi mapped larger */
	uintptr_t vop_grf;
	uintptr_t vo1_grf;
	uintptr_t phy;
};

/* What stopped the chain; all 0 when it ran through. The log has the rest. */
struct yd_t6_display_cold {
	uint32_t stage;   /* YD_T6_DISPLAY_COLD_STAGE_*, 0 none */
	uint32_t error;   /* YD_T6_DISPLAY_COLD_ERROR_* */
	uint32_t refusal;
	uint32_t index;
	uint32_t detail;
};

int yd_t6_display_cold(const struct yd_t6_display_cold_bases *b, const struct yd_env *env,
		       uint32_t flags, uint32_t stop_after, uint64_t fb_pa,
		       struct yd_t6_display_cold *out);

/* Step D3, the screen a window surface is shown on: what yd_t6_screen_show and
 * yd_t6_screen_busy keep between calls. All zero before the first show, then
 * only theirs; one thread calls both. */
#define YD_T6_SCREEN_NEW     0 /* no show yet */
#define YD_T6_SCREEN_SHOWN   1 /* the first show ran to its end: adopted, or started from cold */
#define YD_T6_SCREEN_STOPPED 2 /* the first show stopped: final */

struct yd_t6_screen {
	uint64_t last;    /* the buffer of the last show that reached the VOP */
	uint64_t held[2]; /* shown before it, maybe still scanned: the first n_held */
	uint32_t state;   /* YD_T6_SCREEN_* */
	uint32_t n_held;  /* 3: more than held[] keeps; every buffer counts as busy */
	uint32_t width;   /* the first show's size and stride in bytes */
	uint32_t height;
	uint32_t stride;
	uint32_t flips;   /* shows that changed the address since the first (wraps) */
};

/* Which way a screen's first show went. */
#define YD_T6_SCREEN_ROUTE_NONE  0 /* not a first show: a flip, a show after a stop, a window refused */
#define YD_T6_SCREEN_ROUTE_ADOPT 1 /* the adopt ran, to its end or to a stop that is final */
#define YD_T6_SCREEN_ROUTE_COLD  2 /* the adopt found no picture and the chain ran from cold */

struct yd_t6_screen_start {
	uint32_t route;                 /* YD_T6_SCREEN_ROUTE_* */
	struct yd_t6_display_cold cold; /* _ROUTE_COLD: what stopped the chain; else all 0 */
};

/* Show the width x height XRGB8888 buffer at physical phys (rows stride_bytes
 * apart, top row first) at the screen's origin. The first call reads what was
 * left (record in *adopt): a picture that runs is adopted with this buffer; no
 * picture (YD_T6_DISPLAY_STOP_VOP_DOMAIN, _VOP_CLOCK or _STANDBY, which write
 * nothing) starts the chain from cold on this buffer, in the mode `mode` names
 * (0: 1024x768 at 60 Hz, YD_T6_DISPLAY_COLD_MODE_1920X1080), every line of it
 * in env's log; any other stop is final. *start says which of the two ran. A
 * later call with another address is a flip, which never waits and leaves
 * *adopt alone. 0; -ENOTSUP for a window the VOP cannot scan or one that is not
 * the first show's size and stride (nothing read or written); -ENODEV when the
 * first show stopped, now or earlier (a stopped screen is not tried again);
 * -EINVAL for a null argument or another mode (nothing read). */
int yd_t6_screen_show(const struct yd_t6_display_cold_bases *b, const struct yd_env *env,
		      uint32_t mode, struct yd_t6_screen *s, uint64_t phys, uint32_t width,
		      uint32_t height, uint32_t stride_bytes, struct yd_t6_display_adopt *adopt,
		      struct yd_t6_screen_start *start);

/* Which of the n buffers at phys[] the screen may still scan: bit k for
 * phys[k], of the first 32. Too large is possible (a buffer is freed up to one
 * frame late), too small never. Never waits, writes no register. Every bit for
 * a null argument with n not 0. b is the display of the bases the show takes. */
uint32_t yd_t6_screen_busy(const struct yd_t6_display_bases *b, struct yd_t6_screen *s,
			   const uint64_t *phys, size_t n);

/* ---- TI SN65DSI83/84 (ip::sn65dsi8x; yakogl,sn65dsi8x) ------------------
 * I2C bus 0 of the env is the bridge; GPIO line 0 its EN pin, line 1 the
 * display adapter's reset (logical, 1 = asserted). */

#define YD_SN65DSI8X_LVDS_24BPP   (1u << 0) /* CHA_24BPP_MODE */
#define YD_SN65DSI8X_FORMAT1      (1u << 1) /* CHA_24BPP_FORMAT1 ("JEIDA") */
#define YD_SN65DSI8X_TERM_100_OHM (1u << 2) /* CHA_LVDS_TERM = 0 */
#define YD_SN65DSI8X_HS_NEG       (1u << 3) /* LVDS-side polarities */
#define YD_SN65DSI8X_VS_NEG       (1u << 4)
#define YD_SN65DSI8X_DE_NEG       (1u << 5)
#define YD_SN65DSI8X_HAS_EN       (1u << 6) /* env line 0 exists */
#define YD_SN65DSI8X_HAS_RESET    (1u << 7) /* env line 1 exists */

/* yd_sn65dsi8x_health() bits, read from the part. */
#define YD_SN65DSI8X_HEALTH_ANSWERS     (1u << 0) /* the ID reads "58ISD   " */
#define YD_SN65DSI8X_HEALTH_PLL_EN_STAT (1u << 1) /* 0x0A.7 */
#define YD_SN65DSI8X_HEALTH_LINK_CLEAN  (1u << 2) /* 0xE5 reads 0 */
#define YD_SN65DSI8X_HEALTH_SINGLE_LINK (1u << 3) /* 0x18.4 reads 1 */

struct yd_sn65dsi8x_config {
	uint32_t flags;      /* YD_SN65DSI8X_* */
	uint32_t lanes;      /* DSI data lanes, 1..4 */
};

struct yd_sn65dsi8x_mode {
	uint32_t pixel_clock_hz;
	uint16_t hactive, vactive, hsync, vsync, hbp, vbp, hfp, vfp;
};

struct yd_sn65dsi8x_data {
	uint8_t id[9];          /* CSR 0x00..0x08 */
	uint8_t lvds_clk_range; /* 0x0A bits 3:1 */
	uint8_t dsi_clk_range;  /* 0x12 */
	uint8_t dsi_clk_div;    /* 0x0B bits 7:3 (divide - 1) */
	uint8_t lvds_fmt;       /* 0x18, the bits the driver owns */
	uint8_t irq_stat;       /* 0xE5 after the last link check */
	uint8_t started;
	uint8_t id_tries;
	uint32_t dsi_clk_khz;
	uint32_t lvds_clk_khz;
};

/* Data sheet Init seq 3-7 (EN cycle, ID, CSRs, PLL, soft reset), with the
 * host's DSI clock lane already in HS. lane_rate_hz: DSI bits/s per lane, 0
 * = pixel clock * 24 / lanes. */
int yd_sn65dsi8x_start(const struct yd_sn65dsi8x_config *cfg, struct yd_sn65dsi8x_data *data,
		       const struct yd_env *env, const struct yd_sn65dsi8x_mode *mode,
		       uint32_t lane_rate_hz);
/* Once video flows: 5 ms, IRQ_STAT <- 0xFF, 1 ms, read. Returns IRQ_STAT
 * (0 = clean) or a negative errno. */
int yd_sn65dsi8x_check_link(struct yd_sn65dsi8x_data *data, const struct yd_env *env);
/* EN low for the reset time. */
int yd_sn65dsi8x_stop(const struct yd_sn65dsi8x_config *cfg, struct yd_sn65dsi8x_data *data,
		      const struct yd_env *env);
/* Reads only. */
uint32_t yd_sn65dsi8x_health(const struct yd_env *env);
/* IRQ_STAT (0xE5) as it stands, read only: 0..255, or a negative errno. */
int yd_sn65dsi8x_irq_stat(const struct yd_env *env);

/* The DSI host's status after the video started (ip::sn65dsi8x::HostStatus). */
struct yd_dsi_host_status {
	uint32_t main_sts;       /* Cadence: MCTL_MAIN_STS */
	uint32_t vid_mode_sts;   /* Cadence: VID_MODE_STS */
	uint32_t reset;          /* 1: the host was reset by the last host_up */
};

/* The rest of the chain for a bridge that starts itself (ip::sn65dsi8x::
 * Chain). Each step returns 0 or a negative errno. source_off / source_on
 * NULL: no video source; host_down NULL: nothing to do; host_status NULL:
 * the status line says "n/a". host_up is required. */
struct yd_sn65dsi8x_chain {
	void *ctx;
	int (*source_off)(void *ctx);   /* stop the video source's stream */
	int (*host_up)(void *ctx);      /* reset the DSI host, link up, video mode on */
	void (*host_down)(void *ctx);   /* video and link off */
	int (*source_on)(void *ctx);    /* start the stream */
	int (*host_status)(void *ctx, struct yd_dsi_host_status *out);
};

/* The whole chain in order: source off, host reset and up, Init seq 3-7,
 * source on, Init seq 9-11, one "display link:" status line, and a restart
 * of the chain on a link error other than PLL_UNLOCK (up to 3 attempts).
 * Returns IRQ_STAT after the last attempt (0 = clean) or a negative errno. */
int yd_sn65dsi8x_bring_up(const struct yd_sn65dsi8x_config *cfg, struct yd_sn65dsi8x_data *data,
			  const struct yd_env *env, const struct yd_sn65dsi8x_chain *chain,
			  const struct yd_sn65dsi8x_mode *mode, uint32_t lane_rate_hz);

/* ---- PowerVR rgxlayer (gpu::pvr::rgxlayer) ------------------------------ *
 * The TI/Img DDK 25.2's rgxlayer.h, implemented in Rust under the vendored
 * rgxstartstop.c / rgxfwimageutils.c. The functions themselves are declared by
 * rgxlayer.h (DDK names and types); this is the context their `hPrivate`
 * points at. driver/compat/pvr_rgxlayer_check.c pins the DDK side (types,
 * error codes, the core's words below against the configuration headers). */

/* Register access hooks for a host check (addresses absolute: regs + offset).
 * NULL in struct yd_pvr_layer on the board. */
struct yd_pvr_bus {
	void *ctx;
	uint32_t (*read32)(void *ctx, uintptr_t addr);
	void (*write32)(void *ctx, uintptr_t addr, uint32_t val);
	void (*barrier)(void *ctx, uintptr_t addr);
};

/* hPrivate. Must stay writable (RGXSetPoweredState writes `powered`). */
struct yd_pvr_layer {
	uintptr_t regs;                 /* device_map() of the GPU registers */
	const struct yd_env *env;       /* busy wait, log (required) */
	const struct yd_pvr_bus *bus;   /* NULL: the hardware */
	uint64_t kernel_pc;             /* RGXAcquireKernelMMUPC */
	uint64_t fw_code_devva;         /* RGXAcquireBootCodeAddr */
	uint64_t fw_data_devva;         /* RGXAcquireBootDataAddr */
	uint32_t core_clock_hz;         /* RGXWaitCycles; 0: microseconds only */
	uint32_t poll_timeout_us;       /* RGXPollReg32/64; 0: 500000 */
	uint32_t poll_step_us;          /* 0: 50 */
	uint32_t powered;               /* RGXSetPoweredState */
};

/* The core's feature and erratum words (rgx_bvnc_defs_km.h bit positions, the
 * features of configs/rgxconfig_km_36.V.104.796.h, the errata of
 * cores/rgxcore_km_36.53.104.796.h); gpu::pvr::rgxlayer::FEATURES / ERNS_BRNS
 * hold the same numbers (a Rust test reads these two lines). */
#define YD_PVR_RGX_FEATURES 0x0000039a1d79af35ULL
#define YD_PVR_RGX_ERNS_BRNS 0x000000000008005aULL

/* ---- PowerVR kernel side (gpu::pvr::km, mem, mmu) ----------------------- *
 * Ours, against the vendored DDK types (docs/source-form.md step 7,
 * driver/docs/pvr-kernel-rust.md). One struct yd_pvr_km per GPU, owned by
 * driver/src/pvr_fw_boot.c; every entry point takes it. */

/* What the kernel side borrows from the OS. */
struct yd_pvr_km_ops {
	void *ctx;
	void (*flush)(void *ctx, const void *addr, size_t len); /* clean to memory */
	void (*invd)(void *ctx, const void *addr, size_t len);  /* invalidate */
	void (*fence)(void *ctx);                                /* barrier_dmem_fence_full() */
	void (*busy_wait_us)(void *ctx, uint32_t us);
	/* one line for the GPU driver's log (1 ERR .. 4 DBG), not NUL-terminated */
	void (*log)(void *ctx, uint32_t level, const uint8_t *buf, size_t len);
	/* The fence wait's sleep on the GPU interrupt (yakogl-drivers feature
	 * pvr-irq-wait, CONFIG_YAKOGL_DRV_GPU_PVR_IRQ_WAIT; called only with
	 * it). us > 0: sleep until the interrupt or us microseconds, whichever
	 * comes first; the microseconds slept, or a negative errno when the
	 * interrupt is not on (the caller polls instead). us == 0: a kick has
	 * completed; the first such call turns the interrupt on. Returns 0.
	 * NULL is -ENOTSUP. */
	int32_t (*wait_irq_us)(void *ctx, uint32_t us);
};

struct yd_pvr_span {
	uint64_t va;
	uint32_t span;
	uint32_t pad;
};

#define YD_PVR_PLACE_MAX 32
#define YD_PVR_FL_MAX 6
#define YD_PVR_FL_GROWS_MAX 64
/* gpu::pvr::render::STOP_WAIT_MS: a fence still for this long stops the
 * render service with the grow knob on (GPU_STOP cause 4). */
#define YD_PVR_STOP_WAIT_MS 10000

/* One freelist as the host knows it (gpu::pvr::freelist). */
struct yd_pvr_fl {
	uint32_t id;
	uint32_t fw_addr;               /* its RGXFWIF_FREELIST */
	uint32_t heap_off;
	uint32_t grow_threshold;         /* % of its pages kept as the firmware's ready pages; 0: none */
	uint32_t *arr;                  /* the PFN array */
	uint64_t backing_phys;          /* the first backing page */
	uint32_t npages, maxpages;      /* listed (the active stack), array size */
	uint32_t ready, grow;           /* ready pages, pages per grow */
	uint32_t backed, reserve;       /* backing pages listed so far / still unlisted */
	uint32_t grows;                 /* grows served */
	uint32_t pool_kib;              /* KiB taken from the render pool for on-demand grows */
	uint64_t arr_gpu;               /* the PFN array, GPU address (the host's; reconstruct writes it back) */
};

struct yd_pvr_km {
	/* filled by the driver before the first call */
	uint8_t *cpu;                   /* the carveout, mapped */
	uint64_t phys;                  /* its physical base */
	uint64_t size;                  /* its size */
	const struct yd_pvr_km_ops *ops;
	const struct yd_pvr_bus *bus;   /* NULL: the hardware */
	uintptr_t regs;                 /* the GPU registers, mapped */
	uint32_t fw_main_size;          /* PVR_FW_HEAP_MAIN_PHYS */
	uint32_t fw_config_off;         /* PVR_FW_HEAP_CONFIG_OFFSET (a heap offset) */
	uint32_t pt_area_off;           /* PVR_PT_AREA_OFFSET */
	uint32_t pt_area_end;           /* PVR_PT_AREA_END */
	uint32_t pool_off;              /* PVR_RENDER_POOL_OFFSET */
	/* state; the driver sets pt_next = pt_area_off, pool_next = pool_off */
	uint32_t heap_next;             /* firmware-heap bump (heap offset) */
	uint32_t pt_next;               /* page-table bump (carveout offset) */
	uint32_t pool_next;             /* render-pool bump (carveout offset) */
	uint32_t pc_off;                /* the page catalogue (0: not built) */
	uint32_t mmu_dirty;
	uint32_t place_n;
	struct yd_pvr_span place[YD_PVR_PLACE_MAX];
	/* the CCBs (gpu::pvr::ccb): heap offsets, set when they are built */
	uint32_t kccb_ctl_off, kccb_cmds_off, kccb_rtn_off;
	uint32_t fwccb_ctl_off, fwccb_cmds_off;
	uint32_t kccb_posts;
	/* the freelists (gpu::pvr::freelist) */
	uint32_t pm_bump;               /* PM-META protect heap cursor */
	uint32_t fl_reserve_mult;       /* grows a list keeps of its own (no pool); the driver sets 4 */
	uint32_t fl_pool_pages, fl_pool_used, fl_pool_peak;
	uint32_t fl_no_grow;            /* grow requests refused */
	uint32_t fl_grow_reqs, fl_grows_done;
	uint32_t nfls;
	uint32_t fl_ready_threshold;     /* grow_threshold of the next growable list built (0: none) */
	uint64_t fl_pool_phys;
	struct yd_pvr_fl fls[YD_PVR_FL_MAX];
	/* the FWIF structures (gpu::pvr::fwinit): heap offsets */
	uint32_t sysinit_off;
	uint32_t tracebuf_off;          /* RGXFWIF_TRACEBUF */
	uint32_t trace_buf_off;         /* its thread-0 ring */
	uint32_t hwrinfobuf_off;
	/* the grows' pages and the firmware's notices (gpu::pvr::freelist) */
	uint32_t fl_grow_pfn[YD_PVR_FL_MAX][YD_PVR_FL_GROWS_MAX]; /* each grow's first PFN, per list */
	uint32_t fl_spare_pfn[YD_PVR_FL_MAX]; /* a refilled one-grow reserve (0: none) */
	uint32_t fl_refill_refused_kib;  /* KiB the refills asked for and did not get */
	uint32_t fl_refills_refused;
	uint32_t fw_stats[7];            /* UPDATE_STATS notices by element (0: other) */
	/* why the render service stopped taking kicks (gpu::pvr::freelist
	 * STOP_*; 0: it has not), the list and KiB the cause names, the fence a
	 * wait found it on, and whether the wait said so */
	uint32_t stop_cause, stop_fl, stop_kib, stop_fence, stop_said;
	/* the FWCCB check (CONFIG_YAKOGL_DRV_GPU_PVR_FWCCB_CHECK, gpu::pvr::ccb):
	 * the switch, the last write offset read (and whether there is one),
	 * slots read without the command magic and those filled within the
	 * bound, and times the write offset went back */
	uint32_t fwccb_check, fwccb_last_wo, fwccb_wo_seen;
	uint32_t fwccb_empty, fwccb_filled, fwccb_wo_back;
	/* CONFIG_YAKOGL_DRV_GPU_PVR_FW_UNCACHED (gpu::pvr::mem heap_fwaddr): 1 hands
	 * the firmware the uncached window for the host's objects */
	uint32_t fw_uncached;
	uint32_t fl_probe_serve_max;    /* probe: refuse grows after this many served (0: off) */
	/* the render pool's top region (gpu::pvr::mem bo_alloc_top, gpu::pvr::pool):
	 * GENERAL requests of more than pool_top_above bytes are placed from the
	 * carveout's end downward (0: off); the bytes handed out from the top
	 * now and at most */
	uint32_t pool_top_above;
	uint32_t pool_top, pool_top_hw;
	/* gpu::pvr::ccb at_maximum_awaits_pr (partial-render knob on): per list
	 * slot, the at-maximum notice said (bits 0-5) and awaiting the
	 * firmware's partial render (bits 16-21); 0 with the knob off */
	uint32_t atmax_pr;
};
/* The driver's pool_top_above: 256 KiB
 * (docs/notes/pvr-render-pool.md, the top region). */
#define YD_PVR_POOL_TOP_ABOVE (256u * 1024u)

/* What the driver chooses for the FWIF structures (gpu::pvr::fwinit). */
#define YD_PVR_FWINIT_ASSERT_ON_HWR (1u << 0) /* halt, do not reset, on a HWR */
#define YD_PVR_FWINIT_CTXSWITCH_OFF (1u << 1) /* no context switching */
/* = gpu::pvr::fwinit::FWINIT_PARTIAL_RENDER: the partial-render knob is on;
 * unmask the firmware's SPM and MAIN debug trace groups. */
#define YD_PVR_FWINIT_PARTIAL_RENDER (1u << 2)
/* = gpu::pvr::fwinit::FWINIT_HWPERF: the firmware's HWPerf event stream into
 * a buffer of hwperf_buf_size bytes (CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF; an
 * instrument, docs/notes/pvr-hwperf.md). */
#define YD_PVR_FWINIT_HWPERF (1u << 3)
struct yd_pvr_fwinit {
	uint32_t pm_latency_ms;         /* RGXFWIF_RUNTIME_CFG.ui32ActivePMLatencyms */
	uint32_t core_clock_hz;         /* the core (and SOC) clock the firmware is told */
	uint32_t flags;                 /* YD_PVR_FWINIT_* */
	/* 0: the DDK structure's size (the driver); the host check's former sizes otherwise */
	uint32_t ccb_ctl_size;
	uint32_t tracebuf_size;
	uint32_t gpu_util_size;
	/* with YD_PVR_FWINIT_HWPERF: the HWPerf buffer's bytes (0: 1 MiB) */
	uint32_t hwperf_buf_size;
};

/* struct pvr_gpu_bo (driver/src/pvr_types.h), the same layout. */
struct yd_pvr_bo {
	uint64_t gpu;
	uint8_t *cpu;
	uint32_t heap_off;
};

/* gpu::pvr::mem: the firmware heap, the page-table pages, the render pool. */
uint32_t yd_pvr_heap_alloc(struct yd_pvr_km *km, uint32_t size, uint32_t align);
uint8_t *yd_pvr_heap_cpu(const struct yd_pvr_km *km, uint32_t off);
uint32_t yd_pvr_heap_fwaddr(const struct yd_pvr_km *km, uint32_t off);
uint64_t yd_pvr_heap_gpu(const struct yd_pvr_km *km, uint32_t off);
uint64_t yd_pvr_heap_phys(const struct yd_pvr_km *km, uint32_t off);
struct yd_pvr_bo yd_pvr_bo_alloc(struct yd_pvr_km *km, uint64_t heap_base, uint32_t *heap_bump,
				 uint32_t size, uint64_t l0flags);
struct yd_pvr_bo yd_pvr_bo_alloc_pm(struct yd_pvr_km *km, uint64_t heap_base, uint32_t *heap_bump,
				    uint32_t size);
bool yd_pvr_bo_rollback(struct yd_pvr_km *km, uint32_t *heap_bump, uint32_t heap_off,
			const uint8_t *cpu, uint32_t size);
struct yd_pvr_bo yd_pvr_bo_place(struct yd_pvr_km *km, uint64_t heap_base, uint32_t start_off,
				 uint32_t size, uint64_t l0flags);
void yd_pvr_pool_align(struct yd_pvr_km *km, uint32_t align);
uint64_t yd_pvr_bo_phys(const struct yd_pvr_km *km, const struct yd_pvr_bo *bo);

/* gpu::pvr::pool: the render pool's free lists, one per heap the render
 * service serves (GENERAL, PDS, USC, enum pvr_render_heap order), and the
 * pool's summary lines. The struct is the render service's (zero before the
 * first call) and opaque here; `bumps` are its three device-VA cursors. */
#define YD_PVR_POOL_BYTES 6304
struct yd_pvr_pool {
	uint64_t opaque[YD_PVR_POOL_BYTES / 8];
};
/* 0, -EINVAL (a bad heap or size), -ENOMEM (exhausted: the bump's line and
 * the summary at ERR are logged) */
int yd_pvr_pool_alloc(struct yd_pvr_pool *pool, struct yd_pvr_km *km, uint32_t *const bumps[3],
		      uint32_t heap, uint32_t size, struct yd_pvr_bo *out);
void yd_pvr_pool_free(struct yd_pvr_pool *pool, struct yd_pvr_km *km, uint32_t *const bumps[3],
		      const struct yd_pvr_bo *bo, uint32_t size, bool rollback);
/* the summary at INF: the run-end report */
void yd_pvr_pool_report(struct yd_pvr_pool *pool, struct yd_pvr_km *km, uint32_t *const bumps[3]);
/* out[0]: bytes the physical cursor handed out; out[1]: bytes free in the lists */
void yd_pvr_pool_usage(struct yd_pvr_pool *pool, struct yd_pvr_km *km, uint32_t *const bumps[3], uint64_t *out);
/* dropped[4] (KiB per heap, then no heap), slots_peak[3], ovf_peak[3],
 * ovf_now[3]; any pointer may be NULL */
void yd_pvr_pool_counters(const struct yd_pvr_pool *pool, uint32_t *dropped, uint32_t *slots_peak,
			  uint32_t *slots_cap, uint32_t *ovf_peak, uint32_t *ovf_now, uint32_t *bad);

/* gpu::pvr::mmu: the page tables (rgxmmudefs_km.h formats). */
void yd_pvr_mmu_init(struct yd_pvr_km *km);
void yd_pvr_mmu_map(struct yd_pvr_km *km, uint64_t va, uint64_t phys, uint64_t size, uint64_t l0flags);
void yd_pvr_mmu_map_fw_heap(struct yd_pvr_km *km);
bool yd_pvr_mmu_take_dirty(struct yd_pvr_km *km);
uint64_t yd_pvr_mmu_lookup(const struct yd_pvr_km *km, uint64_t va);
uint32_t yd_pvr_mmu_audit(const struct yd_pvr_km *km, const uint64_t *lo, const uint64_t *hi, uint32_t n);
uint64_t yd_pvr_mmu_pc_phys(const struct yd_pvr_km *km);

/* gpu::pvr::ccb: the kernel CCB (post: slot; cmd is sizeof(RGXFWIF_KCCB_CMD)
 * bytes), the doorbell, the slot probe (print only), the firmware CCB. */
uint32_t yd_pvr_kccb_post(struct yd_pvr_km *km, const uint8_t *cmd);
void yd_pvr_kccb_doorbell(const struct yd_pvr_km *km);
void yd_pvr_kccb_probe_slot(const struct yd_pvr_km *km, uint32_t slot, const char *why);
int yd_pvr_fwccb_service(struct yd_pvr_km *km);

/* gpu::pvr::freelist: the grow pool, a freelist (returns the heap offset of
 * its RGXFWIF_FREELIST), the PFN-array audit. */
void yd_pvr_fl_pool_init(struct yd_pvr_km *km, uint32_t *gen_b, uint32_t pages);
uint32_t yd_pvr_fl_build(struct yd_pvr_km *km, uint32_t *gen_b, uint32_t npages, uint32_t maxpages,
			 uint32_t grow, uint32_t ready, uint32_t fl_id);
/* CONFIG_YAKOGL_DRV_GPU_PVR_FL_READY_PAGES: on (non-zero) builds the next growable
 * lists with Mesa's global grow threshold (gpu::pvr::freelist::ready_pages). */
void yd_pvr_fl_set_ready_pages(struct yd_pvr_km *km, uint32_t on);
uint32_t yd_pvr_fl_audit(const struct yd_pvr_km *km);

/* gpu::pvr::fwinit: the structures the firmware reads at boot (the image
 * loaded, km->heap_next where the host's objects start), and the wait for its
 * bFirmwareStarted (0, -ETIMEDOUT after 5 s with the trace and assert dumped). */
void yd_pvr_fwinit_build(struct yd_pvr_km *km, const struct yd_pvr_fwinit *cfg);
int yd_pvr_fw_wait_started(struct yd_pvr_km *km);

#if defined(CONFIG_YAKOGL_TEST_KNOBS) || defined(CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP)
/* gpu::pvr::transfer (the crate's feature test-knobs; the PowerVR debug
 * namespace, docs/notes/pvr-test-knobs.md): an experiment-only transfer-queue
 * (TQ3D) context and one TQ_3D job on it, to time a transfer job against a
 * render kick (issue #1199 candidate 8, docs/notes/pvr-tq-mipmap.md arm 2).
 * Not for a product image.
 *
 * struct pvr_debug_tq is the caller's, zeroed before the first create; only
 * `params` is the caller's to read: `params.gpu` the device address of the
 * block in the TQ3DPARAMETERS heap, `params.cpu` where the job's ISP input is
 * written (NULL: no block was asked for). */
struct pvr_debug_tq {
	uint32_t live;
	uint32_t built;
	uint32_t tc_off;
	uint32_t cccb_off;
	uint32_t cccbctl_off;
	uint32_t state_off;
	uint32_t ufo_off;
	uint32_t mc_sync_off;
	uint32_t mc_seq;
	uint32_t wo;
	uint32_t seq;
	uint32_t params_bump;
	uint32_t params_bytes;
	uint32_t kicks;
	uint32_t params_acked;
	struct yd_pvr_bo params;
};
/* The most bytes of one command (pvr_debug_tq_submit). */
#define PVR_DEBUG_TQ_CMD_MAX_BYTES 4096u

struct yd_pvr_render;
#endif /* CONFIG_YAKOGL_TEST_KNOBS || CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP */

#ifdef CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP
/* gpu::pvr::transfer with the crate's feature pvr-tq-mipmap
 * (CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP, default n): the same transfer context
 * as the carrier of a glGenerateMipmap chain, one TQ_3D job a level
 * (driver/src/pvr_tq_mip.c is the caller; docs/notes/pvr-tq-mipmap.md). */
/* The most jobs of one chain: the levels above 0 of a 13-level chain. */
#define YD_PVR_TQ_CHAIN_MAX_JOBS 12u
/* pvr_debug_tq_create without a parameter block: the blits have no
 * host-built ISP input. */
int yd_pvr_tq_create(struct yd_pvr_km *km, const struct yd_pvr_render *r, struct pvr_debug_tq *tq);
/* Queue `count` jobs, `bodies` their command bodies of `body_bytes` each
 * back to back, in order, each followed by the UPDATE of the context's fence
 * word to its own number, with one KICK. `after` not 0: the chain starts with
 * a FENCE on the render service's fragment fence word holding `after` (render
 * kick `after` has completed). The firmware tests that for equality, so the
 * caller keeps later render kicks back until the chain has completed.
 * `*fence_out` is the last job's number. A mapping made since the last
 * render kick gets its MMU cache invalidate first. 0; -EINVAL; -ESHUTDOWN;
 * -EBUSY: no room in the client CCB yet, nothing written; -ETIMEDOUT: the
 * invalidate was not acknowledged, nothing written. */
int yd_pvr_tq_submit_chain(struct yd_pvr_km *km, const struct yd_pvr_render *r, struct pvr_debug_tq *tq,
			   const uint32_t *bodies, uint32_t body_bytes, uint32_t count, uint32_t after,
			   uint32_t *fence_out);
/* pvr_debug_tq_wait and pvr_debug_tq_completed. */
int yd_pvr_tq_wait(struct yd_pvr_km *km, const struct pvr_debug_tq *tq, uint32_t fence, uint32_t timeout_us);
uint32_t yd_pvr_tq_completed(const struct yd_pvr_km *km, const struct pvr_debug_tq *tq);
#endif /* CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP */

#ifdef CONFIG_YAKOGL_TEST_KNOBS
/* Build the context (its client CCB, control and state, its fence word) on
 * the render service's memory context and, the first time, map a block of
 * `params_bytes` (0: none) in the TQ3DPARAMETERS heap. 0; -EINVAL before the
 * render service is up, on a live context, or for a bigger block than the
 * first create's; -ESHUTDOWN on a stopped render service; -ENOMEM; -ETIMEDOUT
 * when the firmware did not acknowledge the mapping. */
int pvr_debug_tq_create(struct yd_pvr_km *km, const struct yd_pvr_render *r, struct pvr_debug_tq *tq,
			uint32_t params_bytes);
/* Queue one RGXFWIF_CCB_CMD_TYPE_TQ_3D command and the UPDATE of the fence
 * word, and kick the context. `cmd` is the command's body, `cmd_bytes` of
 * whole dwords, written as it is: its layout (the DDK 25.2 firmware's
 * RGXFWIF_CMDTRANSFER) is not in the vendored headers, so the caller brings
 * the words of a DDK capture (gpu/pvr/transfer.rs says what is missing).
 * `*fence_out` is the number pvr_debug_tq_wait takes. 0, -EINVAL, -ESHUTDOWN. */
int pvr_debug_tq_submit(struct yd_pvr_km *km, struct pvr_debug_tq *tq, const uint32_t *cmd,
			uint32_t cmd_bytes, uint32_t *fence_out);
/* Wait for `fence`, reading the fence word every 20 us and doing nothing
 * else (no doorbell, no re-post). 0, -ETIMEDOUT after `timeout_us`, -EINVAL. */
int pvr_debug_tq_wait(struct yd_pvr_km *km, const struct pvr_debug_tq *tq, uint32_t fence,
		      uint32_t timeout_us);
/* The last fence the firmware wrote (0: none). */
uint32_t pvr_debug_tq_completed(const struct yd_pvr_km *km, const struct pvr_debug_tq *tq);
/* Have the firmware let go of the context (a CLEANUP of the common context).
 * 0: released, and a later create builds it again in the same memory; -EBUSY:
 * a job is still running (wait for its fence and call again); -ETIMEDOUT: no
 * answer in 100 ms; -EINVAL: not live. */
int pvr_debug_tq_destroy(struct yd_pvr_km *km, struct pvr_debug_tq *tq);
#endif /* CONFIG_YAKOGL_TEST_KNOBS */

/* gpu::pvr::hwperf: summarise the HWPerf packets the firmware wrote from byte
 * `from` of its buffer to its write index, as record lines in the driver's
 * log ("pvr-hwperf: ..." and one "pvr-hwperf lane=..." per lane). Read only
 * (RIdx is never written). Returns the write index reached (the next call's
 * `from`), or -ENODEV when the firmware init did not set HWPerf up. */
int yd_pvr_hwperf_drain(struct yd_pvr_km *km, uint32_t from, uint32_t core_clock_hz);

struct yd_pvr_render;
/* The same drain with the kick-to-start measured from each task's own kick:
 * `r`'s post ring (feature pvr-hwperf) names each kick's post time by the
 * packets' ext_job_ref (= the kick's seq), and the clock pair (the CPU counter
 * and its frequency, RGX_CR_TIMER, read back to back before the frames)
 * converts it to the packets' clock. Same record lines as yd_pvr_hwperf_drain
 * plus "pvr-hwperf-k2s: source=..." and up to 32 "pvr-hwperf kick ..." lines
 * (docs/notes/pvr-hwperf.md, driver/tools/pvrlab/README.md case 216). A kick
 * with no post time falls back to the firmware's background stamp, counted. */
int yd_pvr_hwperf_drain_join(struct yd_pvr_km *km, const struct yd_pvr_render *r, uint32_t from,
			     uint64_t cpu_count, uint32_t cpu_hz, uint64_t cr_timer,
			     uint32_t core_clock_hz);

/* One task of a joined drain (gpu::pvr::hwperf::YdPvrHwperfKick): the numbers
 * of a "pvr-hwperf kick" line. lane: 0 TA, 1 3D, 2 partial-render 3D, 3 3D
 * transfer, 4 compute, 5 TLA, 6 transfer. ctx: the GL context that submitted
 * the kick, 0 for none named, 0xffffffff when the post ring has no entry.
 * flags: 1 when k2s_ns runs from the kick's own post, 2 when from the
 * firmware's background stamp. start_ns and end_ns count from the drain's
 * first packet. */
struct yd_pvr_hwperf_kick {
	uint32_t seq;
	uint32_t lane;
	uint32_t ctx;
	uint32_t flags;
	uint64_t k2s_ns;
	uint64_t start_ns;
	uint64_t end_ns;
};
/* yd_pvr_hwperf_drain_join for a caller that reads the tasks itself: the
 * first `cap` tasks (at most 80) go to `out`, their count to `*n`, and no
 * line is logged unless the stretch is not whole (packets lost, a reader
 * error, unpaired tasks, more tasks than `cap`: then the totals line, as a
 * warning). Returns the write index reached or -ENODEV. */
int yd_pvr_hwperf_drain_kicks(struct yd_pvr_km *km, const struct yd_pvr_render *r, uint32_t from,
			      uint64_t cpu_count, uint32_t cpu_hz, uint64_t cr_timer,
			      uint32_t core_clock_hz, struct yd_pvr_hwperf_kick *out, uint32_t cap,
			      uint32_t *n);

/* ---- the render service's firmware side (gpu::pvr::render) ------------- *
 * The render context, the render-target datasets, the client CCBs, the
 * submit and the fence wait; owned by driver/src/pvr_render.c (the static
 * PDS/USC areas, the pool and the Zephyr-facing API stay there). */

#define YD_PVR_HWRT_SETS 32

/* One render-target dataset (an HWRT data and its buffers). */
struct yd_pvr_hwrt {
	uint32_t used, w, h, samples;
	uint32_t hcmn_off, hrt_off, hrt_fwaddr;
	uint32_t rta_valid_off;         /* the partial render's sValidRenderTargets array */
	struct yd_pvr_bo tpc, vheap, rgnhdr, macrotile, mlist;
	uint32_t tpc_alloc, rgn_alloc;  /* bytes behind tpc / rgnhdr */
	uint32_t fw_built;              /* the HWRT data structures exist */
	uint32_t last_seq;              /* the last kick that used it */
	uint32_t next;                  /* the pair member the next render takes (even slot) */
	uint32_t rta_partial_off;       /* the partial render's sRTANumPartialRenders array */
};

/* The run-time switches (pvr_render.c has what each is for), 0/1 but
 * mmu_ack_reping (ms). */
struct yd_pvr_render_cfg {
	uint32_t combined_kick, wait_rering, wait_repost, mmu_ack, mmu_gate;
	uint32_t mmu_ack_probe, mmu_ack_reping, hwrt_refuse, hwrt_cleanup, hwrt_reinit;
	uint32_t verbose;               /* PVR_RENDER_VERBOSE */
	uint32_t fl_grow_on_demand;     /* serve a freelist grow from the render pool */
	uint32_t partial_render;        /* the firmware's partial render commands */
	uint32_t pr_bgnd_placement;     /* probe: where pds_pr_bgnd goes (0 none, 1..4 A..D) */
};

struct yd_pvr_render_ops {
	void *ctx;
	/* give a render-pool block back (the pool's free lists) */
	void (*free_bo)(void *ctx, const struct yd_pvr_bo *bo, uint32_t size);
};

/* gpu::pvr::kick_times (feature pvr-kick-times): one kick's stamps in
 * ARM generic-timer ticks, 0 = not yet. A "seen" time comes with the last
 * read that did not see the fence (the error bar). */
#define YD_PVR_KT_RING 8
struct yd_pvr_kick_stamp {
	uint64_t t_submit, t_posted;
	uint64_t t_geom_miss, t_geom, t_frag_miss, t_frag;
	uint64_t t_wait;                /* the first wait for its fence */
	uint64_t mmu_ticks;             /* the pre-kick MMU cache invalidate */
	uint32_t seq;                   /* 0: free */
	uint32_t mmu_synced;
};

struct yd_pvr_kick_times {
	uint32_t hz, done, lost, pad;
	uint64_t prev_frag;
	struct yd_pvr_kick_stamp last;
	struct yd_pvr_kick_stamp ring[YD_PVR_KT_RING];
};

/* Where the application's current scene began (gpu::pvr::render, feature
 * pvr-grow-scene): scenes marked, the last kick submitted then, the clock. */
struct yd_pvr_grow_scene {
	uint32_t n, seq0;
	uint64_t t0;
};

#define YD_PVR_POST_RING 64
/* Each kick's post time (CPU counter) and submitting GL context by
 * seq % YD_PVR_POST_RING, filled with pvr-hwperf
 * (gpu::pvr::kick_times::PostRing); seq 0: free slot. */
struct yd_pvr_post_slot {
	uint64_t t;
	uint32_t seq, ctx;
};
struct yd_pvr_post_ring {
	struct yd_pvr_post_slot slot[YD_PVR_POST_RING];
};

/* The dump of the first kick that had a partial render (gpu::pvr::render,
 * pr_dump_poll): printed, the kick, the last kicks' SPM scratch addresses. */
#define YD_PVR_GEOM_UFO_SLOTS 16
struct yd_pvr_pr_dump {
	uint32_t said, kick;
	uint64_t scratch[YD_PVR_GEOM_UFO_SLOTS];
};

/* The last completed kick in microseconds (yd_pvr_render_last_kick_us). */
#define YD_PVR_KICK_US_GEOM_SEEN (1u << 0)  /* kick_geom_us, geom_err_us valid */
#define YD_PVR_KICK_US_PREV (1u << 1)       /* frag_frag_us valid */
#define YD_PVR_KICK_US_WAITED (1u << 2)     /* wait_us valid */
struct yd_pvr_kick_us {
	uint32_t seq;
	uint32_t submit_us;             /* submit entry to the kick posted */
	uint32_t mmu_us, mmu_synced;
	uint32_t kick_geom_us, geom_err_us;   /* the event lies in [v - err, v] */
	uint32_t kick_frag_us, frag_err_us;
	uint32_t frag_frag_us;          /* the previous kick's fragment fence to this one's */
	uint32_t wait_us;               /* the first wait for it to the fence seen */
	uint32_t flags;
	uint32_t done, lost;
};

struct yd_pvr_render {
	struct yd_pvr_render_cfg cfg;
	const struct yd_pvr_render_ops *ops;
	uint32_t inited;
	uint32_t gen_b;                 /* the general heap's device-VA cursor */
	uint32_t gfl_off, gfl2_off, fl_off;   /* the freelists, set by the C */
	uint32_t fmc_off, rc_off;
	uint32_t gcccb_off, gcccbctl_off, gstate_off, gufo_off;
	uint32_t fcccb_off, fcccbctl_off, fstate_off, fufo_off;
	uint32_t gwo, fwo;              /* client CCB write offsets */
	uint32_t mc_sync_off, mc_seq;
	uint32_t seq;                   /* the completion fence sequence */
	uint32_t hwr_seen;
	int32_t last_hs;                /* the dataset the last kick used, -1 none */
	uint64_t dbg_vdm;
	struct yd_pvr_bo vdm_cs;
	uint32_t reposts, hwrt_busy_reuse, stall_dumped, stall_dumped_after_refusal;
	uint32_t mc_unseen, mc_io_armed, mc_io_want, mc_io_slot;
	uint32_t last_kick_n, last_frag_seq;
	uint32_t last_frag_cmd[80];
	uint8_t last_kick[2][160];
	struct yd_pvr_hwrt hwrt[YD_PVR_HWRT_SETS];
	struct yd_pvr_kick_times kick_times;   /* zero without pvr-kick-times */
	struct yd_pvr_grow_scene grow_scene;   /* zero without pvr-grow-scene */
	struct yd_pvr_post_ring post_ring;     /* zero without pvr-hwperf */
	struct yd_pvr_pr_dump pr_dump;         /* zero without cfg.partial_render */
};

/* kick: a struct pvr_render_kick (driver/src/pvr_render.h; 352 bytes: the
 * frag regs at 32, the partial-render block frag_pr at 232, 120 bytes). */
void yd_pvr_render_ctx_init(struct yd_pvr_km *km, struct yd_pvr_render *r);
int yd_pvr_render_submit(struct yd_pvr_km *km, struct yd_pvr_render *r, const void *kick,
			 uint32_t *fence_out);
int yd_pvr_render_wait(struct yd_pvr_km *km, struct yd_pvr_render *r, uint32_t fence,
		       uint32_t timeout_ms, const char *who, const char *site);
uint32_t yd_pvr_render_completed(const struct yd_pvr_km *km, const struct yd_pvr_render *r);
/* the firmware's HWR counter (recoveries since it booted) */
uint32_t yd_pvr_render_hwr_counter(const struct yd_pvr_km *km);
/* the run-end line of freelist grows and GPU recoveries since `since` */
void yd_pvr_render_grow_report(struct yd_pvr_km *km, uint32_t since);
/* The driver's owner lines (statics: page-rounded bytes per heap [general,
 * pds, usc] of the C side's one-time objects, nstatics blocks); returns KiB. */
uint64_t yd_pvr_render_pool_owners(struct yd_pvr_km *km, const struct yd_pvr_render *r,
				   const uint32_t *statics, uint32_t nstatics);
/* 0; -ENOTSUP built without pvr-kick-times; -ENODATA before the first kick
 * completed. */
int yd_pvr_render_last_kick_us(const struct yd_pvr_render *r, struct yd_pvr_kick_us *out);
/* The application's scene starts now (pvr-grow-scene; nothing without it). */
void yd_pvr_render_scene_begin(struct yd_pvr_render *r);
/* Grow requests, served, refused, out-of-memory notices, FWCCB slots read
 * empty and filled, re-posts, stop cause, partial renders
 * (gpu::pvr::render::fl_counters). */
#define YD_PVR_FL_COUNTERS 9
void yd_pvr_render_fl_counters(const struct yd_pvr_km *km, const struct yd_pvr_render *r, uint32_t *out);
/* One pass of the wait's FWCCB service outside a wait: the commands taken,
 * -EINVAL before init, -ESHUTDOWN once stopped (gpu::pvr::render::service). */
int yd_pvr_render_service(struct yd_pvr_km *km, struct yd_pvr_render *r);
/* The host check's MH tag table (rgxmhdefs_km.h encoding names, in order). */
bool yd_pvr_mh_tag(uint32_t i, const uint8_t **name, size_t *len);

/* gpu::pvr::fwif: the host check's pin table (C expression, value) and the
 * alignment-check table the firmware is given. */
bool yd_pvr_fwif_pin(uint32_t i, const uint8_t **expr, size_t *len, uint64_t *val);
bool yd_pvr_fwif_align_check(uint32_t i, uint32_t *val);

/* ---- i.MX 8M Plus display power domains (soc::imx8mp::media;
 *      yakogl,imx8mp-media-blk-ctrl) -------------------------------------- */

#define YD_IMX8MP_MEDIA_PD_LCDIF1    0u
#define YD_IMX8MP_MEDIA_PD_MIPI_DSI1 1u

/* yd_imx8mp_media_status() bits: GPC, CCM and ANATOP read live,
 * MEDIA_BLK_CTRL as last sampled while MEDIAMIX was up. */
#define YD_MEDIA_ST_MEDIAMIX_MAPPED     (1u << 0)
#define YD_MEDIA_ST_MIPI_PHY1_MAPPED    (1u << 1)
#define YD_MEDIA_ST_MEDIAMIX_PUP_CLEAN  (1u << 2)  /* no trigger pending or failed */
#define YD_MEDIA_ST_MIPI_PHY1_PUP_CLEAN (1u << 3)
#define YD_MEDIA_ST_ADB_REQ             (1u << 4)
#define YD_MEDIA_ST_ADB_ACK             (1u << 5)
#define YD_MEDIA_ST_PCR_CLEAR           (1u << 6)
#define YD_MEDIA_ST_POWERED_FROM_OFF    (1u << 7)  /* PSR was 1 at our power-up */
#define YD_MEDIA_ST_MEDIA_AXI_ROOT      (1u << 8)
#define YD_MEDIA_ST_MEDIA_APB_ROOT      (1u << 9)
#define YD_MEDIA_ST_MEDIA_GATE          (1u << 10)
#define YD_MEDIA_ST_DISP1_PIX_ROOT      (1u << 11)
#define YD_MEDIA_ST_PHY1_REF_ROOT       (1u << 12)
#define YD_MEDIA_ST_VIDEO_PLL1_RUNNING  (1u << 13)
#define YD_MEDIA_ST_SYS_PLL1_RUNNING    (1u << 14)
#define YD_MEDIA_ST_SYS_PLL2_RUNNING    (1u << 15)
#define YD_MEDIA_ST_BLK_BUS             (1u << 16) /* clocked and out of reset */
#define YD_MEDIA_ST_BLK_LCDIF1          (1u << 17)
#define YD_MEDIA_ST_BLK_MIPI_DSI1       (1u << 18)
#define YD_MEDIA_ST_BLK_PHY             (1u << 19) /* GPR_MIPI_M_RESETN */
#define YD_MEDIA_ST_BLK_HURRY           (1u << 20)
#define YD_MEDIA_ST_BLK_SAMPLED         (1u << 21)
/* bits 31:24: the last operation: step 27:24 (1 bus roots, 2 gate,
 * 3 MEDIAMIX, 4 BLK bus, 5 ADB ack, 6 hurry, 7 MIPI_PHY1, 8 block clocks,
 * 9 on, 10 reset pulse, 11 off, 12 VIDEO_PLL1, 13 pixel root, 14 PHY ref),
 * failed 28, error 31:29 (1 timeout, 2 I/O, 3 invalid, 4 other). */
#define YD_MEDIA_ST_LAST_SHIFT          24

/* Whether an LCDIF1 register access would be answered now (soc::imx8mp::
 * media::lcdif_unreachable): 0, or why not. Reads the GPC, the CCM and,
 * only when those say it answers, MEDIA_BLK_CTRL; writes nothing. For a
 * caller with its own mappings, at any init level. */
#define YD_LCDIF_UNREACH_MEDIAMIX  (1u << 0) /* MEDIAMIX not on (GPC) */
#define YD_LCDIF_UNREACH_APB_ROOT  (1u << 1) /* MEDIA_APB_CLK_ROOT disabled */
#define YD_LCDIF_UNREACH_GATE      (1u << 2) /* CCGR93 MEDIA closed */
#define YD_LCDIF_UNREACH_LCDIF_APB (1u << 3) /* MEDIA_BLK_CTRL: LCDIF APB clock off or in reset */
uint32_t yd_imx8mp_lcdif_unreachable(uintptr_t gpc_base, uintptr_t ccm_base, uintptr_t blk_base);

struct yd_imx8mp_media_data {
	uintptr_t blk_base;    /* device_map() of MEDIA_BLK_CTRL, GPC, CCM, CCM_ANALOG */
	uintptr_t gpc_base;
	uintptr_t ccm_base;
	uintptr_t anatop_base;
	uint32_t users;        /* sub-domains on (bit = YD_IMX8MP_MEDIA_PD_*) */
	uint32_t sampled;
	uint32_t last;
	uint32_t reserved;
};

int yd_imx8mp_media_pd_on(struct yd_imx8mp_media_data *data, const struct yd_env *env,
			  uint32_t pd);
int yd_imx8mp_media_pd_off(struct yd_imx8mp_media_data *data, const struct yd_env *env,
			   uint32_t pd);
int yd_imx8mp_media_pd_reset(struct yd_imx8mp_media_data *data, const struct yd_env *env,
			     uint32_t pd);
/* VIDEO_PLL1 to video_pll1_hz (0: leave it), the pixel clock root nearest
 * want_hz; the rate in *out_hz. */
int yd_imx8mp_media_set_pixel_clock(struct yd_imx8mp_media_data *data, const struct yd_env *env,
				    uint32_t want_hz, uint32_t video_pll1_hz, uint32_t *out_hz);
/* What the pixel clock root produces now; 0 when unknown. */
uint32_t yd_imx8mp_media_pixel_clock(const struct yd_imx8mp_media_data *data);
/* MEDIA_MIPI_PHY1_REF = 24 MHz / n at most hz; the rate, 0 on error. */
uint32_t yd_imx8mp_media_set_phy_ref_clock(struct yd_imx8mp_media_data *data, uint32_t hz);
uint32_t yd_imx8mp_media_status(const struct yd_imx8mp_media_data *data);
/* Roots: ENABLE only; gates: domain 0 on. Registers written, or -errno. */
int yd_imx8mp_ccm_early_clocks(uintptr_t ccm_base, const uint32_t *roots, size_t n_roots,
			       const uint32_t *gates, size_t n_gates);

/* ---- i.MX 8M Plus HDMI display (soc::imx8mp::hdmi_chain; yakogl,imx8mp-hdmi)
 * LCDIF3 -> PVI -> DesignWare HDMI TX -> HDMI PHY, brought up from cold or,
 * without FORCE_COLD, adopted when found scanning. driver/docs/x2-hdmi-cold.md. */

#define YD_IMX8MP_HDMI_HSYNC_HIGH   (1u << 0)  /* sync polarities at the connector */
#define YD_IMX8MP_HDMI_VSYNC_HIGH   (1u << 1)
#define YD_IMX8MP_HDMI_DE_HIGH      (1u << 2)
#define YD_IMX8MP_HDMI_PXCK_RISING  (1u << 3)  /* LCDIF CTRL[INV_PXCK] */
#define YD_IMX8MP_HDMI_FORCE_COLD   (1u << 4)  /* cold even when LCDIF3 scans */
#define YD_IMX8MP_HDMI_POWER_CYCLE  (1u << 5)  /* HDMIMIX + PHY off first if on */
#define YD_IMX8MP_HDMI_PIPE_SEL_SET (1u << 6)  /* write RTX_CLK_CTL1[HTX_PIPE_CLK_SEL] */
#define YD_IMX8MP_HDMI_PIPE_SEL_ONE (1u << 7)  /* ... to 1 (else 0) */
#define YD_IMX8MP_HDMI_PHY_SEL_SET  (1u << 8)  /* write RTX_CLK_CTL1[HTXPHY_CLK_SEL] */
#define YD_IMX8MP_HDMI_PHY_SEL_ONE  (1u << 9)
#define YD_IMX8MP_HDMI_CONF0_SET    (1u << 10) /* write phy_conf0 */
#define YD_IMX8MP_HDMI_PHYRSTZ_SET  (1u << 11) /* write mc_phyrstz */
#define YD_IMX8MP_HDMI_TEST_FORCED  (1u << 12) /* staging: controller's forced video */
#define YD_IMX8MP_HDMI_TEST_BGND    (1u << 13) /* staging: LCDIF background colour */
#define YD_IMX8MP_HDMI_LCDIF_SEL_SET (1u << 14) /* write RTX_CLK_CTL1[LCDIF_CLK_SEL] */
#define YD_IMX8MP_HDMI_LCDIF_SEL_ONE (1u << 15)

/* yd_imx8mp_hdmi_health() bits; bit 0 is IMX8MP_DISPLAY_HEALTH_LCDIF_RUNNING. */
#define YD_IMX8MP_HDMI_H_LCDIF_RUNNING  (1u << 0)
#define YD_IMX8MP_HDMI_H_HDMIMIX_UP     (1u << 8)
#define YD_IMX8MP_HDMI_H_BLK_ENABLED    (1u << 9)
#define YD_IMX8MP_HDMI_H_PHY_PLL_LOCK   (1u << 10)
#define YD_IMX8MP_HDMI_H_PHY_READY      (1u << 11)
#define YD_IMX8MP_HDMI_H_HPD            (1u << 12)
#define YD_IMX8MP_HDMI_H_TMDS_CLOCK     (1u << 13)
#define YD_IMX8MP_HDMI_H_PIXEL_CLOCK    (1u << 14)
#define YD_IMX8MP_HDMI_H_PVI_ON         (1u << 15)
#define YD_IMX8MP_HDMI_H_PVI_FIFO_ERROR (1u << 16)
#define YD_IMX8MP_HDMI_H_RX_SENSE       (1u << 17)

/* Stages (stop_after; data.stage): 1 start, 2 power, 3 block control,
 * 4 PHY PLL locked, 5 controller, 6 PVI, 7 LCDIF3 scanning, 8 video check. */

struct yd_imx8mp_hdmi_config {
	uint32_t pixel_clock_hz;
	uint32_t hactive, hfront, hsync, hback;
	uint32_t vactive, vfront, vsync, vback;
	uint32_t flags;        /* YD_IMX8MP_HDMI_* */
	uint32_t max_ppm;      /* pixel clock error accepted from the integer PLL */
	uint32_t desc3_extra;  /* LCDIF CTRLDESCL0_3 bits above PITCH (0 = RM only) */
	uint32_t noc_hurry;    /* TX_CONTROL0[LCDIF_NOC_HURRY], 0..7 */
	uint32_t panic_low;    /* LCDIF PANIC0_THRES, both 0 = not set */
	uint32_t panic_high;
	uint32_t stop_after;   /* 0 = run to the end */
	uint32_t test_rgb;     /* TEST_BGND colour, 0xRRGGBB */
	uint8_t phy_conf0;     /* with CONF0_SET */
	uint8_t phyrstz;       /* with PHYRSTZ_SET */
	uint8_t reserved[2];
	uint8_t phy_regs[47];  /* PHY_REG1..47 as measured (phy-regs), with phy_regs_set */
	uint8_t phy_regs_set;  /* not 0: write phy_regs instead of the planned PLL */
	uint32_t blk_clk0;     /* RTX_CLK_CTL0 bits beyond the driver's (blk-clk-ctl0) */
	uint32_t blk_clk1;     /* RTX_CLK_CTL1 enables beyond the driver's (blk-clk-ctl1) */
	uint32_t blk_resets;   /* RTX_RESET_CTL0 releases beyond the driver's (blk-reset-ctl0) */
};

struct yd_imx8mp_hdmi_data {
	uintptr_t lcdif;       /* device_map() of LCDIF3, the TX controller, the PHY, */
	uintptr_t hdmi;        /* the HDMI block control, the PVI, GPC, CCM */
	uintptr_t phy;
	uintptr_t blk;
	uintptr_t pvi;
	uintptr_t gpc;
	uintptr_t ccm;
	uint64_t fb;           /* the buffer we scan */
	uint64_t prev_fb;      /* adopted: the previous owner's buffer and layout */
	uint32_t prev_desc3;
	uint32_t prev_desc5;
	uint32_t width, height, pitch;
	uint32_t tmds_hz;      /* the PLL's rate (= pixel clock at 8 bpc) */
	int32_t err_ppm;
	uint32_t pll_pms;      /* P | M << 8 | S << 16 */
	uint32_t refresh_mhz;
	uint32_t stage;        /* reached, or failed in */
	int32_t error;
	uint8_t on;
	uint8_t adopted;
	uint8_t reserved[2];
};

/* Start scanning fb_phys (XRGB8888, pitch bytes per line, 0 = width * 4).
 * -ECANCELED after stop_after; data->stage says where it stopped or failed. */
int yd_imx8mp_hdmi_on(const struct yd_imx8mp_hdmi_config *cfg, struct yd_imx8mp_hdmi_data *data,
		      const struct yd_env *env, uint64_t fb_phys, uint32_t pitch);
/* Flip: the address and a shadow load, waited for (up to two frames). */
int yd_imx8mp_hdmi_set_fb(struct yd_imx8mp_hdmi_data *data, const struct yd_env *env,
			  uint64_t fb_phys);
/* Adopted: give the previous owner's buffer back. Cold: stop scanning, stay
 * powered. */
void yd_imx8mp_hdmi_off(struct yd_imx8mp_hdmi_data *data, const struct yd_env *env);
/* Read only; touches a block only when its domain, clock and reset allow. */
uint32_t yd_imx8mp_hdmi_health(const struct yd_imx8mp_hdmi_data *data);
uint64_t yd_imx8mp_hdmi_scanout(const struct yd_imx8mp_hdmi_data *data);
bool yd_imx8mp_hdmi_is_running(const struct yd_imx8mp_hdmi_data *data);
uint32_t yd_imx8mp_hdmi_layer_control(const struct yd_imx8mp_hdmi_data *data);

/* Adopt or cold at boot (soc::imx8mp::hdmi_boot): the build's choice ... */
#define YD_IMX8MP_HDMI_BOOT_AUTO  0u   /* adopt what scans a frame buffer, else cold */
#define YD_IMX8MP_HDMI_BOOT_ADOPT 1u
#define YD_IMX8MP_HDMI_BOOT_COLD  2u
/* ... and why the answer is what it is (struct yd_imx8mp_hdmi_boot.why) */
#define YD_IMX8MP_HDMI_BOOT_WHY_RUNNING         0u /* LCDIF3 scans a frame buffer */
#define YD_IMX8MP_HDMI_BOOT_WHY_FORCED          1u /* the build's choice */
#define YD_IMX8MP_HDMI_BOOT_WHY_HDMIMIX_OFF     2u
#define YD_IMX8MP_HDMI_BOOT_WHY_APB_CLOCK_OFF   3u /* HDMI_APB_CLK_ROOT or CCGR95 */
#define YD_IMX8MP_HDMI_BOOT_WHY_LCDIF_GATED     4u /* block control clocks/resets */
#define YD_IMX8MP_HDMI_BOOT_WHY_LCDIF_STOPPED   5u /* not timing frames */
#define YD_IMX8MP_HDMI_BOOT_WHY_NO_FRAME_BUFFER 6u /* the layer is not in DRAM */

struct yd_imx8mp_hdmi_boot {
	uint64_t phys;         /* what LCDIF3 scans (all 0: nothing read) */
	uint32_t width, height, pitch, bytes_pp;
	uint32_t adopt;        /* 1 adopt, 0 cold */
	uint32_t why;          /* YD_IMX8MP_HDMI_BOOT_WHY_* */
};

/* 1 adopt, 0 cold (*out filled), -EINVAL for an unknown choice. Reads only;
 * a forced cold reads nothing. */
int yd_imx8mp_hdmi_boot_decide(const struct yd_imx8mp_hdmi_data *data, uint32_t choice,
			       struct yd_imx8mp_hdmi_boot *out);

/* ---- i.MX 8M Plus LCDIFv3 (ip::lcdifv3; yakogl,imx8mp-lcdif) and the
 * Samsung MIPI DSI host (ip::samsung_dsim; yakogl,samsung-dsim): the Verdin's
 * LCDIF1 -> DSIM -> SN65DSI84 chain, and any LCDIFv3 adopted as it runs.
 * driver/docs/imx8mp-display-cold.md. */

#define YD_LCDIF_PXCK_RISING (1u << 0)  /* CTRL[INV_PXCK]: consumer samples on the rising edge */
#define YD_LCDIF_HSYNC_LOW   (1u << 1)
#define YD_LCDIF_VSYNC_LOW   (1u << 2)
#define YD_LCDIF_DE_LOW      (1u << 3)
#define YD_LCDIF_ADOPT_ONLY  (1u << 4)  /* never configure: adopt a running layer or nothing */
#define YD_LCDIF_PANIC       (1u << 5)  /* panic_low / panic_high are set */

/* INT_STATUS_D0 bits (yd_lcdif_isr) */
#define YD_LCDIF_IRQ_VSYNC    (1u << 0)
#define YD_LCDIF_IRQ_UNDERRUN (1u << 1)
#define YD_LCDIF_IRQ_VS_BLANK (1u << 2)

struct yd_lcdif_config {
	uint32_t flags;        /* YD_LCDIF_* */
	uint32_t hactive;      /* the size the layer runs / is expected to run */
	uint32_t vactive;
	uint32_t desc3_extra;  /* CTRLDESCL0_3 bits above PITCH (risk R1; 0 = RM / SDK) */
	uint16_t panic_low;    /* PANIC0_THRES, 128-bit FIFO units, with YD_LCDIF_PANIC */
	uint16_t panic_high;
};

struct yd_lcdif_mode {
	uint32_t pixel_clock_hz;
	uint32_t hactive, hfront, hsync, hback;
	uint32_t vactive, vfront, vsync, vback;
};

struct yd_lcdif_data {
	uintptr_t base;        /* device_map() of the LCDIF */
	uint64_t fb;           /* the buffer scanned now */
	uint64_t prev_fb;      /* adopted: the previous owner's buffer and layout */
	uint32_t prev_desc3;
	uint32_t prev_desc5;
	uint32_t our_pitch;
	uint32_t pitch;
	uint32_t width, height;
	uint32_t irq_status;   /* INT_STATUS_D0 of the last interrupt */
	uint8_t on;
	uint8_t adopted;
	uint8_t held;          /* adopted: the previous owner's layer captured */
	uint8_t ours;          /* adopted: our pitch and format in place */
};

struct yd_lcdif_scanout {
	uint32_t width, height, pitch, bytes_pp;
	uint32_t bpp_code;     /* CTRLDESCL0_5[BPP]: 0x4 RGB565, 0x9 ARGB8888, 0xA ABGR8888 */
	uint32_t reserved;
	uint64_t phys;
};

/* What a layer holds while its flips do not wait (yd_lcdif_flip_nowait): the
 * buffer the LCDIF scans and the one whose shadow load is requested (0 none).
 * It may name a buffer the LCDIF has just left, never miss one it scans. */
struct yd_lcdif_flip {
	uint64_t shown;
	uint64_t pending;
};

/* Timing and layer, display and layer off (-ENODEV with YD_LCDIF_ADOPT_ONLY). */
int yd_lcdif_configure(const struct yd_lcdif_config *cfg, struct yd_lcdif_data *data,
		       const struct yd_lcdif_mode *mode, uint64_t fb_phys, uint32_t pitch);
/* Panic thresholds, the VS_BLANK interrupt, DISP_ON, the layer; waits for the
 * first shadow load (-ETIMEDOUT: no pixel clock). */
int yd_lcdif_enable(const struct yd_lcdif_config *cfg, struct yd_lcdif_data *data,
		    const struct yd_env *env, bool vblank_irq);
/* Take over a running layer of cfg's size; fb_phys 0 writes nothing. */
int yd_lcdif_adopt(const struct yd_lcdif_config *cfg, struct yd_lcdif_data *data,
		   const struct yd_env *env, uint64_t fb_phys, uint32_t pitch);
/* Flip (adopted: the first buffer brings our pitch and XRGB8888). */
int yd_lcdif_set_fb(struct yd_lcdif_data *data, const struct yd_env *env, uint64_t fb_phys);
/* Adopted: hand the previous owner's layer back. Cold: stop, display off. */
int yd_lcdif_release(struct yd_lcdif_data *data, const struct yd_env *env);
/* Stateless, on a mapping alone (the panel console at PRE_KERNEL_1). */
bool yd_lcdif_is_running(uintptr_t base);
uint32_t yd_lcdif_layer_control(uintptr_t base);
bool yd_lcdif_read_scanout(uintptr_t base, struct yd_lcdif_scanout *out);
/* A flip of a running layer on a mapping alone, waited for with the timer. */
int yd_lcdif_flip(uintptr_t base, const struct yd_env *env, uint64_t fb_phys);
/* A flip whose wait counts register reads (no timer yet). */
int yd_lcdif_flip_polled(uintptr_t base, uint64_t fb_phys, uint32_t max_reads);
/* A flip that does not wait: the address and SHADOW_LOAD_EN are written and
 * the call returns. An address still pending is replaced (the next VSYNC
 * loads the one written last), so the LCDIF holds st->shown and st->pending
 * at most. -EAGAIN, nothing written: the address is in another 4 GiB than the
 * pending one; flip again once yd_lcdif_flip_busy() is false. One caller at a
 * time per st. */
int yd_lcdif_flip_nowait(uintptr_t base, struct yd_lcdif_flip *st, uint64_t fb_phys);
/* Whether a flip is still pending (one read of CTRLDESCL0_5, no wait); st is
 * brought up to date. */
bool yd_lcdif_flip_busy(uintptr_t base, struct yd_lcdif_flip *st);
/* After an address was written and waited for (yd_lcdif_set_fb, _adopt,
 * _enable, _release, yd_lcdif_flip): st from the registers. */
void yd_lcdif_flip_settle(uintptr_t base, struct yd_lcdif_flip *st);
/* The interrupt: INT_STATUS_D0 read and cleared (YD_LCDIF_IRQ_*). */
uint32_t yd_lcdif_isr(struct yd_lcdif_data *data);

#define YD_SAMSUNG_DSIM_BURST (1u << 0)

/* ip::samsung_dsim::LINK_MARGIN_PERMILLE: the lane rate must be at least
 * pixel clock x 24 / lanes x (1000 + this) / 1000, the room for every line's
 * packet overhead (the board's measured bound: 0 broke the picture twice,
 * 25.97 per mille is the plan it was seen right at). A compile-time figure
 * so a devicetree plan can be checked with BUILD_ASSERT. */
#define YD_SAMSUNG_DSIM_LINK_MARGIN_PERMILLE 25u

/* yd_samsung_dsim_health() bits */
#define YD_SAMSUNG_DSIM_H_PLL_STABLE (1u << 0)
#define YD_SAMSUNG_DSIM_H_HS_CLOCK   (1u << 1)
#define YD_SAMSUNG_DSIM_H_HELD       (1u << 2)  /* data lanes held: attached, video not started */

/* Steps (data.step): 1 plan, 2 PLL, 3 software reset, 4 lanes, 5 held, 6 video. */

struct yd_samsung_dsim_config {
	uint32_t pll_ref_hz;   /* MEDIA_MIPI_PHY1_REF */
	uint32_t lane_rate_hz; /* burst-clock-frequency; 0 = slowest rate carrying the stream */
	uint32_t esc_max_hz;   /* capped at 20 MHz */
	uint32_t lanes;
	uint32_t flags;        /* YD_SAMSUNG_DSIM_* */
};

struct yd_samsung_dsim_mode {
	uint32_t pixel_clock_hz;
	uint32_t hactive, hfront, hsync, hback;
	uint32_t vactive, vfront, vsync, vback;
	uint32_t lanes;        /* 0 = the devicetree's */
};

struct yd_samsung_dsim_data {
	uintptr_t base;
	uint32_t pixel_clock_hz;
	uint32_t lane_rate_hz; /* the PLL's output: bit rate per lane */
	uint32_t byte_hz;
	uint32_t esc_hz;
	uint32_t plltmr;
	uint32_t pll_p, pll_m, pll_s;
	uint32_t phytiming[3]; /* PHYTIMING, PHYTIMING1, PHYTIMING2 as written */
	uint32_t step;         /* reached, or failed in */
	int32_t error;
	uint8_t attached;
	uint8_t reserved[3];
};

/* PLL, software reset, D-PHY timings, clocks, FIFOs, lanes, the mode and
 * MainStandby, with the data lanes held in stop state (ForceStopstate): the
 * clock lane runs in HS, no video. The block's power, clocks, resets and PLL
 * reference are the caller's. */
int yd_samsung_dsim_attach(const struct yd_samsung_dsim_config *cfg,
			   struct yd_samsung_dsim_data *data, const struct yd_env *env,
			   const struct yd_samsung_dsim_mode *mode);
/* Release the data lanes (risk R5: the driver-specific start). */
int yd_samsung_dsim_video_start(struct yd_samsung_dsim_data *data);
/* Lanes held, standby off, clocks off, PLL off. */
void yd_samsung_dsim_detach(struct yd_samsung_dsim_data *data);
uint32_t yd_samsung_dsim_health(const struct yd_samsung_dsim_data *data);

/* ---- TI AM62P DSS1 (soc::am62p::dss over ip::ti_dss7; yakogl,am62p-dss) --
 * One video port, the application plane (VID, layer 0) under the safety
 * layer (VIDL1, layer 1). The ISR and the thread share `data` without a
 * lock: every mutable field is read and written atomically on the Rust side
 * (C reads them as plain 32-bit loads). */

#define YD_AM62P_DSS_HSYNC_LOW      (1u << 0)
#define YD_AM62P_DSS_VSYNC_LOW      (1u << 1)
#define YD_AM62P_DSS_DE_LOW         (1u << 2)
#define YD_AM62P_DSS_PIXCLK_NEGEDGE (1u << 3)
#define YD_AM62P_DSS_HAS_IRQ        (1u << 4)

/* yd_am62p_dss_isr() result bits */
#define YD_AM62P_DSS_EV_VSYNC       (1u << 0)
#define YD_AM62P_DSS_EV_SYNC_LOST   (1u << 1)
#define YD_AM62P_DSS_EV_UNDERFLOW   (1u << 2)

struct yd_am62p_dss_config {
	uint32_t pixel_clock_hz;
	uint16_t hactive, hfp, hsync, hbp;
	uint16_t vactive, vfp, vsync, vbp;
	uint32_t flags;          /* YD_AM62P_DSS_* */
	uint32_t vp_index;       /* 0 = VP1 */
	uint32_t safety_width;   /* the safety layer (devicetree width/height) */
	uint32_t safety_height;
};

struct yd_am62p_dss_stats {
	uint32_t vsyncs;
	uint32_t app_frames;
	uint32_t underflows;
	uint32_t sync_lost;
	uint32_t go_timeouts;
	uint32_t go_waits;
	uint32_t safety_flips;
};

struct yd_am62p_dss_data {
	uintptr_t common;        /* device_map() of the regions (the shim) */
	uintptr_t vid;
	uintptr_t vidl1;
	uintptr_t ovr;           /* the overlay and port of vp_index */
	uintptr_t vp;
	uint64_t safety_buf[2];  /* the safety layer's buffers (the shim) */
	uint64_t app_addr;       /* the rest is the Rust side's */
	uint32_t app_width;
	uint32_t app_height;
	uint32_t app_stride;
	uint32_t app_format;
	uint32_t app_seq_pending;
	uint32_t app_seq_shown;
	uint32_t app_commit_pending;
	uint32_t safety_flip_pending;
	uint32_t safety_front;
	uint32_t app_enabled;
	uint32_t output_enabled;
	struct yd_am62p_dss_stats stats;
	/* what the plane may scan (yd_am62p_dss_app_busy), the setting
	 * thread's only */
	uint64_t app_addr_pending;
	uint64_t app_addr_shown;
	uint64_t app_addr_unsure;
	uint32_t go_enter;       /* GO writes begun / ended, every writer */
	uint32_t go_exit;
	uint32_t app_go_mark;
	uint32_t app_go_clean;
	uint32_t app_busy_all;
};

struct yd_am62p_dss_plane {
	uint32_t seq;
	uint32_t format;         /* AM62P_DSS_FMT_* */
	uint64_t addr;
	uint32_t width;
	uint32_t height;
	uint32_t stride_bytes;
	uint32_t reserved;
};

int yd_am62p_dss_init(const struct yd_am62p_dss_config *cfg, const struct yd_am62p_dss_data *data,
		      const struct yd_env *env);
int yd_am62p_dss_set_app_buffer(const struct yd_am62p_dss_data *data,
				const struct yd_am62p_dss_plane *plane);
int yd_am62p_dss_enable_app_plane(const struct yd_am62p_dss_data *data, bool on);
/* bit k: the application plane may still scan addrs[k] (n <= 32); from the
 * thread that sets the application buffer */
uint32_t yd_am62p_dss_app_busy(const struct yd_am62p_dss_data *data, const uint64_t *addrs, size_t n);
void yd_am62p_dss_safety_premultiplied(const struct yd_am62p_dss_data *data, bool on);
void yd_am62p_dss_safety_flip(const struct yd_am62p_dss_data *data);
uint64_t yd_am62p_dss_safety_back(const struct yd_am62p_dss_data *data);
uint64_t yd_am62p_dss_safety_front(const struct yd_am62p_dss_data *data);
void yd_am62p_dss_output_enable(const struct yd_am62p_dss_data *data, bool on);
uint32_t yd_am62p_dss_isr(const struct yd_am62p_dss_config *cfg, const struct yd_am62p_dss_data *data);
bool yd_am62p_dss_poll_vsync(const struct yd_am62p_dss_config *cfg,
			     const struct yd_am62p_dss_data *data);

/* ---- Cadence DSI host + D-PHY TX (ip::cdns_dsi, ip::cdns_dphy;
 * yakogl,cdns-dsi-j721e) ------------------------------------------------- */

#define YD_CDNS_DSI_SYNC_PULSE (1u << 0) /* non-burst with sync pulses (else events) */
#define YD_CDNS_DSI_EOT        (1u << 1) /* HOST_EOT_GEN */

struct yd_cdns_dsi_data {
	uintptr_t dsi;           /* device_map() of the regions (the shim) */
	uintptr_t wrap;
	uintptr_t dphy;
	uint32_t wiz;            /* the D-PHY's WIZ registers' offset (init) */
	uint32_t link_up;
	uint64_t rate;           /* lane rate of the running link, bit/s */
	uint32_t ipdiv, opdiv, fbdiv, band;
	uint32_t line_bytes;
	uint32_t reserved;
};

struct yd_cdns_dsi_request {
	uint32_t pixel_clock_hz;
	uint16_t hactive, hfp, hsync, hbp;
	uint16_t vactive, vfp, vsync, vbp;
	uint32_t bpp;            /* 16 or 24 */
	uint32_t lanes;
	uint32_t flags;          /* YD_CDNS_DSI_* */
	uint32_t datatype;       /* MIPI DSI data type of the pixel packets */
	uint32_t pll_ref_hz;
	uint32_t psm_hz;
};

int yd_cdns_dsi_init(struct yd_cdns_dsi_data *data, const struct yd_env *env);
int yd_cdns_dsi_attach(struct yd_cdns_dsi_data *data, const struct yd_env *env,
		       const struct yd_cdns_dsi_request *req);
/* One direct write command; the bytes sent or a negative errno. */
int yd_cdns_dsi_transfer(struct yd_cdns_dsi_data *data, const struct yd_env *env, uint8_t channel,
			 uint8_t datatype, bool lp, const uint8_t *buf, size_t len);
void yd_cdns_dsi_detach(struct yd_cdns_dsi_data *data);
/* MCTL_MAIN_STS and VID_MODE_STS as they stand, reads only. */
void yd_cdns_dsi_status(const struct yd_cdns_dsi_data *data, uint32_t *main_sts,
			uint32_t *vid_mode_sts);

/* ---- Vivante GC7000 kernel side (gpu::vivante; vivante,gc with
 *      CONFIG_YAKOGL_DRV_GPU_VIVANTE) ------------------------------------------
 * The shim is driver/drivers/gpu/gpu_vivante_gc_rust.c. `core` is its
 * struct gc_dev (driver/src/vivante/gc_internal.h), of which the Rust side
 * mirrors the part before the kernel objects; the shim pins those offsets
 * with _Static_asserts against the numbers src/ffi/vivante.rs asserts.
 * `id` is a struct gc_identity (gc.h), `s` a struct gc_submit (gc_render.h).
 * Each function is the gc_internal.h function of the same name without the
 * yd_ prefix; the shim holds the submit mutex around yd_gc_ring_submit and
 * the spinlock around yd_gc_event_claim and yd_gc_irq_handle. */
struct gc_identity;
struct gc_submit;
struct yd_gc_core;

/* `mark` (may be NULL) is called with `ctx` and a gpu::vivante::power::step
 * number before each sub-step of the power-up; it must not touch the CCM, the
 * GPC or the GPU. */
int yd_gc_power_on(uintptr_t ccm, uintptr_t gpc, const struct yd_env *env,
		   void (*mark)(void *ctx, uint32_t step), void *ctx);
/* The i.MX 8M Nano's sequence (soc::imx8mn::gpu_power), for the board
 * layer's gc_board_power_on (lib/board/imx8mn/gc_power_imx8mn.c); only in a
 * crate built with the imx8mn feature. `anatop` is the mapped CCM_ANALOG
 * block (the GPU PLL); `src` is the mapped SRC block, 0 for
 * no SRC_GPU_RCR pulse; `mark` (may be NULL) sees the 8M Nano's step numbers
 * 1..6 (soc::imx8mn::gpu_power::step). */
int yd_gc_power_on_imx8mn(uintptr_t anatop, uintptr_t ccm, uintptr_t gpc, uintptr_t src,
			  const struct yd_env *env, void (*mark)(void *ctx, uint32_t step), void *ctx);
int yd_gc_identify(uintptr_t regs, const struct yd_env *env, struct gc_identity *id);
int yd_gc_reset(uintptr_t regs, const struct yd_env *env, const struct gc_identity *id);
int yd_gc_hw_init(struct yd_gc_core *core, const struct yd_env *env);
uint32_t yd_gc_rd_fe(const struct yd_gc_core *core, uint32_t off);
void yd_gc_idle_state_decode(const struct yd_env *env, uint32_t idle);
int yd_gc_mmu_init(struct yd_gc_core *core, const struct yd_env *env);
int yd_gc_mmu_map(struct yd_gc_core *core, const struct yd_env *env, uint32_t gpu_va,
		  uint64_t phys, size_t size);
int yd_gc_mmu_enable(struct yd_gc_core *core, const struct yd_env *env);
void yd_gc_mmu_dump(const struct yd_gc_core *core, const struct yd_env *env);
void yd_gc_fe_start(const struct yd_gc_core *core, uint32_t address, uint32_t prefetch);
int yd_gc_fe_wait_idle(const struct yd_gc_core *core, const struct yd_env *env,
		       uint32_t timeout_ms);
uint32_t yd_gc_cmd_build_pta_config(const struct yd_gc_core *core, uint32_t index);
int yd_gc_ring_init(struct yd_gc_core *core, const struct yd_env *env, uint32_t clock_hz);
int yd_gc_ring_submit(struct yd_gc_core *core, const struct yd_env *env,
		      const struct gc_submit *s, uint32_t event, uint32_t fence,
		      uint32_t clock_hz);
void yd_gc_ring_dump(const struct yd_gc_core *core, const struct yd_env *env);
/* An event id for `fence`, -EAGAIN when all 30 are in flight, -EIO for a
 * corrupt bitmap. */
int yd_gc_event_claim(struct yd_gc_core *core, uint32_t fence);
/* True when this GPU raised the interrupt; *freed: events freed. */
bool yd_gc_irq_handle(struct yd_gc_core *core, uint64_t now_ns, uint32_t *freed);

/* ---- i.MX 8M Nano EVK display (soc::imx8mn::display) ------------------- */

/* LCDIF -> DSIM -> ADV7535 -> HDMI; only in a crate built with the imx8mn
 * feature. The structs are the twins of display.rs's `Bases` and
 * `ffi::YdImx8mnMode`. Call prepare, draw the buffer at the mode's size, clean
 * it from the caches, then start; then flip. */

/* The blocks' register bases as mapped (physical: CCM 0x30380000,
 * CCM_ANALOG 0x30360000, GPC 0x303A0000, DISPLAY_BLK_CTRL 0x32E28000,
 * LCDIF 0x32E00000, MIPI_DSI 0x32E10000, I2C2 0x30A30000). */
struct yd_imx8mn_display_bases {
	uintptr_t ccm;
	uintptr_t anatop;
	uintptr_t gpc;
	uintptr_t blk;
	uintptr_t lcdif;
	uintptr_t dsim;
	uintptr_t i2c2;
};

/* The chosen mode. flags: bit 0 hsync high, 1 vsync high, 2 DE high, 3 the
 * sink is HDMI, 4 it takes the HDMI vendor infoframe.
 * stage: the failed step of display.rs's `stage` (0: none). */
struct yd_imx8mn_display_mode {
	uint32_t pixel_clock_hz;
	uint32_t hactive;
	uint32_t hfront;
	uint32_t hsync;
	uint32_t hback;
	uint32_t vactive;
	uint32_t vfront;
	uint32_t vsync;
	uint32_t vback;
	uint32_t flags;
	uint32_t lanes;
	uint32_t lane_rate_hz;
	uint32_t from_edid;
	uint32_t stage;
};

_Static_assert(sizeof(struct yd_imx8mn_display_bases) == 56, "display.rs Bases");
_Static_assert(sizeof(struct yd_imx8mn_display_mode) == 56, "display.rs YdImx8mnMode");

/* Clocks, power, block control, the ADV7535's probe and EDID, the mode;
 * logs "display: mode WxH@<Hz> from edid|fallback, fit <verdict>". */
int yd_imx8mn_display_prepare(const struct yd_env *env, const struct yd_imx8mn_display_bases *bases,
			      size_t fb_bytes, struct yd_imx8mn_display_mode *out);

/* yd_imx8mn_display_prepare with the mode forced to 1920x1080@60 (CEA VIC 16)
 * whatever the EDID, still read, prefers; the line says "forced" for
 * "from edid|fallback". */
int yd_imx8mn_display_prepare_1080p(const struct yd_env *env,
				    const struct yd_imx8mn_display_bases *bases, size_t fb_bytes,
				    struct yd_imx8mn_display_mode *out);

/* The pixel clock, LCDIF, DSIM and ADV7535 for `mode`, scanning out
 * fb_phys (XRGB8888, hactive x vactive, a line of hactive pixels). */
int yd_imx8mn_display_start(const struct yd_env *env, const struct yd_imx8mn_display_bases *bases,
			    struct yd_imx8mn_display_mode *mode, uint64_t fb_phys);

/* The byte orders the LCDIF scans out here (ip::elcdif, rule 7), lowest
 * address first; the X byte is not read. */
#define YD_IMX8MN_DISPLAY_FMT_XRGB8888 0 /* B, G, R, X: yd_imx8mn_display_start's */
#define YD_IMX8MN_DISPLAY_FMT_XBGR8888 1 /* R, G, B, X: a GL RGBA8888 window */

/* yd_imx8mn_display_start for a buffer, and later flips, of `format`
 * (YD_IMX8MN_DISPLAY_FMT_*; -EINVAL for another value). */
int yd_imx8mn_display_start_format(const struct yd_env *env,
				   const struct yd_imx8mn_display_bases *bases,
				   struct yd_imx8mn_display_mode *mode, uint64_t fb_phys,
				   uint32_t format);

/* After a start: show the buffer at fb_phys (same size and format, 4-byte
 * aligned, below 4 GiB, clean in memory) from the next frame boundary on.
 * Writes the next-buffer register and does not wait. 0, -EINVAL, or -ENODEV
 * when the LCDIF does not run. */
int yd_imx8mn_display_flip(const struct yd_env *env, const struct yd_imx8mn_display_bases *bases,
			   uint64_t fb_phys);
/* 1 when the LCDIF has taken the last flip's buffer (the one before is free),
 * 0 while it has not, -EINVAL, or -ENODEV when it does not run. */
int yd_imx8mn_display_flip_done(const struct yd_env *env,
				const struct yd_imx8mn_display_bases *bases);

/* ---- layout pins (the Rust side asserts the same numbers) --------------- */
#if defined(__LP64__)
_Static_assert(sizeof(struct yd_imx8mp_hdmi_config) == 132, "struct yd_imx8mp_hdmi_config");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_config, vback) == 32, "yd_imx8mp_hdmi_config.vback");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_config, flags) == 36, "yd_imx8mp_hdmi_config.flags");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_config, stop_after) == 60, "yd_imx8mp_hdmi_config.stop_after");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_config, test_rgb) == 64, "yd_imx8mp_hdmi_config.test_rgb");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_config, phy_conf0) == 68, "yd_imx8mp_hdmi_config.phy_conf0");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_config, phyrstz) == 69, "yd_imx8mp_hdmi_config.phyrstz");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_config, phy_regs) == 72, "yd_imx8mp_hdmi_config.phy_regs");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_config, phy_regs_set) == 119, "yd_imx8mp_hdmi_config.phy_regs_set");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_config, blk_clk0) == 120, "yd_imx8mp_hdmi_config.blk_clk0");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_config, blk_resets) == 128, "yd_imx8mp_hdmi_config.blk_resets");
_Static_assert(sizeof(struct yd_imx8mp_hdmi_data) == 120, "struct yd_imx8mp_hdmi_data");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_data, ccm) == 48, "yd_imx8mp_hdmi_data.ccm");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_data, fb) == 56, "yd_imx8mp_hdmi_data.fb");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_data, prev_fb) == 64, "yd_imx8mp_hdmi_data.prev_fb");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_data, prev_desc3) == 72, "yd_imx8mp_hdmi_data.prev_desc3");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_data, width) == 80, "yd_imx8mp_hdmi_data.width");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_data, tmds_hz) == 92, "yd_imx8mp_hdmi_data.tmds_hz");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_data, err_ppm) == 96, "yd_imx8mp_hdmi_data.err_ppm");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_data, stage) == 108, "yd_imx8mp_hdmi_data.stage");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_data, error) == 112, "yd_imx8mp_hdmi_data.error");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_data, on) == 116, "yd_imx8mp_hdmi_data.on");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_data, adopted) == 117, "yd_imx8mp_hdmi_data.adopted");
_Static_assert(sizeof(struct yd_imx8mp_hdmi_boot) == 32, "struct yd_imx8mp_hdmi_boot");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_boot, width) == 8, "yd_imx8mp_hdmi_boot.width");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_boot, adopt) == 24, "yd_imx8mp_hdmi_boot.adopt");
_Static_assert(offsetof(struct yd_imx8mp_hdmi_boot, why) == 28, "yd_imx8mp_hdmi_boot.why");
_Static_assert(sizeof(struct yd_env) == 56, "struct yd_env");
_Static_assert(offsetof(struct yd_env, ctx) == 0, "yd_env.ctx");
_Static_assert(offsetof(struct yd_env, busy_wait_us) == 8, "yd_env.busy_wait_us");
_Static_assert(offsetof(struct yd_env, sleep_ms) == 16, "yd_env.sleep_ms");
_Static_assert(offsetof(struct yd_env, log) == 24, "yd_env.log");
_Static_assert(offsetof(struct yd_env, i2c_write) == 32, "yd_env.i2c_write");
_Static_assert(offsetof(struct yd_env, i2c_write_read) == 40, "yd_env.i2c_write_read");
_Static_assert(offsetof(struct yd_env, gpio_set) == 48, "yd_env.gpio_set");
_Static_assert(sizeof(struct yd_imx_pwm_config) == 8, "struct yd_imx_pwm_config");
_Static_assert(offsetof(struct yd_imx_pwm_config, ccm_root) == 0, "yd_imx_pwm_config.ccm_root");
_Static_assert(offsetof(struct yd_imx_pwm_config, ccm_gate) == 4, "yd_imx_pwm_config.ccm_gate");
_Static_assert(sizeof(struct yd_imx_pwm_data) == 32, "struct yd_imx_pwm_data");
_Static_assert(offsetof(struct yd_imx_pwm_data, pwm_base) == 0, "yd_imx_pwm_data.pwm_base");
_Static_assert(offsetof(struct yd_imx_pwm_data, ccm_base) == 8, "yd_imx_pwm_data.ccm_base");
_Static_assert(offsetof(struct yd_imx_pwm_data, rate_hz) == 16, "yd_imx_pwm_data.rate_hz");
_Static_assert(offsetof(struct yd_imx_pwm_data, period) == 20, "yd_imx_pwm_data.period");
_Static_assert(offsetof(struct yd_imx_pwm_data, pulse) == 24, "yd_imx_pwm_data.pulse");
_Static_assert(offsetof(struct yd_imx_pwm_data, flags) == 28, "yd_imx_pwm_data.flags");
_Static_assert(sizeof(struct yd_record_writer) == 8, "struct yd_record_writer");
_Static_assert(sizeof(struct yd_imx8mp_hold) == 36, "struct yd_imx8mp_hold");
_Static_assert(offsetof(struct yd_imx8mp_hold, code) == 8, "yd_imx8mp_hold.code");
_Static_assert(offsetof(struct yd_imx8mp_hold, reset_max) == 32, "yd_imx8mp_hold.reset_max");
_Static_assert(offsetof(struct yd_record_writer, seq) == 0, "yd_record_writer.seq");
_Static_assert(offsetof(struct yd_record_writer, have_result) == 1, "yd_record_writer.have_result");
_Static_assert(offsetof(struct yd_record_writer, progress_count) == 4, "yd_record_writer.progress_count");
_Static_assert(sizeof(struct yd_record_screen) == 7794, "struct yd_record_screen");
_Static_assert(offsetof(struct yd_record_screen, len) == 7584, "yd_record_screen.len");
_Static_assert(offsetof(struct yd_record_screen, record) == 7632, "yd_record_screen.record");
_Static_assert(offsetof(struct yd_record_screen, record_len) == 7790, "yd_record_screen.record_len");
_Static_assert(sizeof(struct yd_glmark2_outcome) == 56, "struct yd_glmark2_outcome");
_Static_assert(offsetof(struct yd_glmark2_outcome, failed_entry) == 24, "yd_glmark2_outcome.failed_entry");
_Static_assert(offsetof(struct yd_glmark2_outcome, unsupported_entries) == 32,
	       "yd_glmark2_outcome.unsupported_entries");
_Static_assert(offsetof(struct yd_glmark2_outcome, h) == 44, "yd_glmark2_outcome.h");
_Static_assert(offsetof(struct yd_glmark2_outcome, gl_errors) == 48, "yd_glmark2_outcome.gl_errors");
_Static_assert(offsetof(struct yd_glmark2_outcome, incomplete_draws) == 52,
	       "yd_glmark2_outcome.incomplete_draws");
_Static_assert(sizeof(struct yd_gm_list_scene) == 48, "struct yd_gm_list_scene");
_Static_assert(offsetof(struct yd_gm_list_scene, error) == 16, "yd_gm_list_scene.error");
_Static_assert(offsetof(struct yd_gm_list_scene, entry) == 32, "yd_gm_list_scene.entry");
_Static_assert(offsetof(struct yd_gm_list_scene, why) == 44, "yd_gm_list_scene.why");
_Static_assert(sizeof(struct yd_gm_end) == 56, "struct yd_gm_end");
_Static_assert(offsetof(struct yd_gm_end, offscreen) == 28, "yd_gm_end.offscreen");
_Static_assert(offsetof(struct yd_gm_end, pass) == 52, "yd_gm_end.pass");
_Static_assert(sizeof(struct yd_record_display) == 32, "struct yd_record_display");
_Static_assert(offsetof(struct yd_record_display, irq_now) == 12, "yd_record_display.irq_now");
_Static_assert(offsetof(struct yd_record_display, pitch) == 28, "yd_record_display.pitch");
_Static_assert(sizeof(struct yd_imx_wdog_arm) == 20, "struct yd_imx_wdog_arm");
_Static_assert(offsetof(struct yd_imx_wdog_arm, wcr_found) == 0, "yd_imx_wdog_arm.wcr_found");
_Static_assert(offsetof(struct yd_imx_wdog_arm, wmcr_found) == 2, "yd_imx_wdog_arm.wmcr_found");
_Static_assert(offsetof(struct yd_imx_wdog_arm, wcr_now) == 4, "yd_imx_wdog_arm.wcr_now");
_Static_assert(offsetof(struct yd_imx_wdog_arm, flags) == 8, "yd_imx_wdog_arm.flags");
_Static_assert(offsetof(struct yd_imx_wdog_arm, refusal) == 12, "yd_imx_wdog_arm.refusal");
_Static_assert(offsetof(struct yd_imx_wdog_arm, timeout_ms) == 16, "yd_imx_wdog_arm.timeout_ms");
_Static_assert(sizeof(struct yd_wdog32_arm) == 36, "struct yd_wdog32_arm");
_Static_assert(offsetof(struct yd_wdog32_arm, cs_now) == 8, "yd_wdog32_arm.cs_now");
_Static_assert(offsetof(struct yd_wdog32_arm, flags) == 16, "yd_wdog32_arm.flags");
_Static_assert(offsetof(struct yd_wdog32_arm, refusal) == 20, "yd_wdog32_arm.refusal");
_Static_assert(offsetof(struct yd_wdog32_arm, timeout_ms) == 24, "yd_wdog32_arm.timeout_ms");
_Static_assert(offsetof(struct yd_wdog32_arm, rcs_polls) == 32, "yd_wdog32_arm.rcs_polls");
_Static_assert(sizeof(struct yd_mp2_wdt) == 16, "struct yd_mp2_wdt");
_Static_assert(offsetof(struct yd_mp2_wdt, value) == 0, "yd_mp2_wdt.value");
_Static_assert(offsetof(struct yd_mp2_wdt, cmd) == 8, "yd_mp2_wdt.cmd");
_Static_assert(offsetof(struct yd_mp2_wdt, code) == 12, "yd_mp2_wdt.code");
_Static_assert(sizeof(struct yd_dw_wdt_arm) == 44, "struct yd_dw_wdt_arm");
_Static_assert(offsetof(struct yd_dw_wdt_arm, comp_type) == 0, "yd_dw_wdt_arm.comp_type");
_Static_assert(offsetof(struct yd_dw_wdt_arm, cr_found) == 12, "yd_dw_wdt_arm.cr_found");
_Static_assert(offsetof(struct yd_dw_wdt_arm, cr_now) == 20, "yd_dw_wdt_arm.cr_now");
_Static_assert(offsetof(struct yd_dw_wdt_arm, flags) == 32, "yd_dw_wdt_arm.flags");
_Static_assert(offsetof(struct yd_dw_wdt_arm, refusal) == 36, "yd_dw_wdt_arm.refusal");
_Static_assert(offsetof(struct yd_dw_wdt_arm, period_ms) == 40, "yd_dw_wdt_arm.period_ms");
_Static_assert(sizeof(struct yd_t6_mmu_up) == 348, "struct yd_t6_mmu_up");
_Static_assert(offsetof(struct yd_t6_mmu_up, walk_va) == 100, "yd_t6_mmu_up.walk_va");
_Static_assert(offsetof(struct yd_t6_mmu_up, enable_op) == 156, "yd_t6_mmu_up.enable_op");
_Static_assert(offsetof(struct yd_t6_mmu_up, after) == 228, "yd_t6_mmu_up.after");
_Static_assert(offsetof(struct yd_t6_mmu_up, stop) == 332, "yd_t6_mmu_up.stop");
_Static_assert(sizeof(struct yd_t6_fw_backing) == 24, "struct yd_t6_fw_backing");
_Static_assert(offsetof(struct yd_t6_fw_backing, cpu) == 8, "yd_t6_fw_backing.cpu");
_Static_assert(offsetof(struct yd_t6_fw_backing, size) == 16, "yd_t6_fw_backing.size");
_Static_assert(sizeof(struct yd_t6_fw_up) == 208, "struct yd_t6_fw_up");
_Static_assert(offsetof(struct yd_t6_fw_up, image_version) == 20, "yd_t6_fw_up.image_version");
_Static_assert(offsetof(struct yd_t6_fw_up, gpu_id) == 32, "yd_t6_fw_up.gpu_id");
_Static_assert(offsetof(struct yd_t6_fw_up, tables_used) == 48, "yd_t6_fw_up.tables_used");
_Static_assert(offsetof(struct yd_t6_fw_up, clean_rc) == 64, "yd_t6_fw_up.clean_rc");
_Static_assert(offsetof(struct yd_t6_fw_up, version) == 84, "yd_t6_fw_up.version");
_Static_assert(offsetof(struct yd_t6_fw_up, csg0) == 112, "yd_t6_fw_up.csg0");
_Static_assert(offsetof(struct yd_t6_fw_up, core_en_mask) == 140, "yd_t6_fw_up.core_en_mask");
_Static_assert(offsetof(struct yd_t6_fw_up, acked) == 168, "yd_t6_fw_up.acked");
_Static_assert(offsetof(struct yd_t6_fw_up, glb_ack) == 188, "yd_t6_fw_up.glb_ack");
_Static_assert(offsetof(struct yd_t6_fw_up, supply_enabled) == 192, "yd_t6_fw_up.supply_enabled");
_Static_assert(offsetof(struct yd_t6_fw_up, supply_after) == 196, "yd_t6_fw_up.supply_after");
_Static_assert(offsetof(struct yd_t6_fw_up, supply_waited_us) == 204, "yd_t6_fw_up.supply_waited_us");
_Static_assert(sizeof(struct yd_t6_submit_mem) == 192, "struct yd_t6_submit_mem");
_Static_assert(offsetof(struct yd_t6_submit_mem, queue) == 0, "yd_t6_submit_mem.queue");
_Static_assert(offsetof(struct yd_t6_submit_mem, regions) == 24, "yd_t6_submit_mem.regions");
_Static_assert(offsetof(struct yd_t6_submit_mem, vm_pool) == 168, "yd_t6_submit_mem.vm_pool");
_Static_assert(offsetof(struct yd_t6_submit_mem, vm_pool_pages) == 176, "yd_t6_submit_mem.vm_pool_pages");
_Static_assert(offsetof(struct yd_t6_submit_mem, vm_tables_pa) == 184, "yd_t6_submit_mem.vm_tables_pa");
_Static_assert(sizeof(struct yd_t6_submit_up) == 448, "struct yd_t6_submit_up");
_Static_assert(offsetof(struct yd_t6_submit_up, step) == 0, "yd_t6_submit_up.step");
_Static_assert(offsetof(struct yd_t6_submit_up, refusal) == 4, "yd_t6_submit_up.refusal");
_Static_assert(offsetof(struct yd_t6_submit_up, detail) == 8, "yd_t6_submit_up.detail");
_Static_assert(offsetof(struct yd_t6_submit_up, fw) == 16, "yd_t6_submit_up.fw");
_Static_assert(offsetof(struct yd_t6_submit_up, as_present) == 224, "yd_t6_submit_up.as_present");
_Static_assert(offsetof(struct yd_t6_submit_up, l2_features) == 228, "yd_t6_submit_up.l2_features");
_Static_assert(offsetof(struct yd_t6_submit_up, as0_tables_used) == 232, "yd_t6_submit_up.as0_tables_used");
_Static_assert(offsetof(struct yd_t6_submit_up, vm_tables_used) == 236, "yd_t6_submit_up.vm_tables_used");
_Static_assert(offsetof(struct yd_t6_submit_up, suspend_size) == 240, "yd_t6_submit_up.suspend_size");
_Static_assert(offsetof(struct yd_t6_submit_up, protm_suspend_size) == 244, "yd_t6_submit_up.protm_suspend_size");
_Static_assert(offsetof(struct yd_t6_submit_up, heap_ctx) == 248, "yd_t6_submit_up.heap_ctx");
_Static_assert(offsetof(struct yd_t6_submit_up, heap_chunk) == 256, "yd_t6_submit_up.heap_chunk");
_Static_assert(offsetof(struct yd_t6_submit_up, heap_chunk_size) == 264, "yd_t6_submit_up.heap_chunk_size");
_Static_assert(offsetof(struct yd_t6_submit_up, heap_stride) == 268, "yd_t6_submit_up.heap_stride");
_Static_assert(offsetof(struct yd_t6_submit_up, csg_req) == 272, "yd_t6_submit_up.csg_req");
_Static_assert(offsetof(struct yd_t6_submit_up, csg_ack) == 276, "yd_t6_submit_up.csg_ack");
_Static_assert(offsetof(struct yd_t6_submit_up, cs_req) == 280, "yd_t6_submit_up.cs_req");
_Static_assert(offsetof(struct yd_t6_submit_up, cs_ack) == 284, "yd_t6_submit_up.cs_ack");
_Static_assert(offsetof(struct yd_t6_submit_up, csg_ack_us) == 288, "yd_t6_submit_up.csg_ack_us");
_Static_assert(offsetof(struct yd_t6_submit_up, cs_ack_us) == 292, "yd_t6_submit_up.cs_ack_us");
_Static_assert(offsetof(struct yd_t6_submit_up, latest_flush) == 296, "yd_t6_submit_up.latest_flush");
_Static_assert(offsetof(struct yd_t6_submit_up, sync_updates) == 300, "yd_t6_submit_up.sync_updates");
_Static_assert(offsetof(struct yd_t6_submit_up, insert) == 304, "yd_t6_submit_up.insert");
_Static_assert(offsetof(struct yd_t6_submit_up, extract_at_done) == 312, "yd_t6_submit_up.extract_at_done");
_Static_assert(offsetof(struct yd_t6_submit_up, seqno) == 320, "yd_t6_submit_up.seqno");
_Static_assert(offsetof(struct yd_t6_submit_up, sync_status) == 328, "yd_t6_submit_up.sync_status");
_Static_assert(offsetof(struct yd_t6_submit_up, wait_us) == 332, "yd_t6_submit_up.wait_us");
_Static_assert(offsetof(struct yd_t6_submit_up, status_cmd_ptr) == 336, "yd_t6_submit_up.status_cmd_ptr");
_Static_assert(offsetof(struct yd_t6_submit_up, info) == 344, "yd_t6_submit_up.info");
_Static_assert(offsetof(struct yd_t6_submit_up, stop_us) == 352, "yd_t6_submit_up.stop_us");
_Static_assert(offsetof(struct yd_t6_submit_up, stop_refusal) == 356, "yd_t6_submit_up.stop_refusal");
_Static_assert(offsetof(struct yd_t6_submit_up, terminate_us) == 360, "yd_t6_submit_up.terminate_us");
_Static_assert(offsetof(struct yd_t6_submit_up, terminate_refusal) == 364, "yd_t6_submit_up.terminate_refusal");
_Static_assert(offsetof(struct yd_t6_submit_up, cleared) == 368, "yd_t6_submit_up.cleared");
_Static_assert(offsetof(struct yd_t6_submit_up, red) == 380, "yd_t6_submit_up.red");
_Static_assert(offsetof(struct yd_t6_submit_up, blue) == 384, "yd_t6_submit_up.blue");
_Static_assert(offsetof(struct yd_t6_submit_up, fill) == 388, "yd_t6_submit_up.fill");
_Static_assert(offsetof(struct yd_t6_submit_up, other) == 392, "yd_t6_submit_up.other");
_Static_assert(offsetof(struct yd_t6_submit_up, pixels) == 396, "yd_t6_submit_up.pixels");
_Static_assert(offsetof(struct yd_t6_submit_up, digest) == 400, "yd_t6_submit_up.digest");
_Static_assert(offsetof(struct yd_t6_submit_up, extract_drained) == 408, "yd_t6_submit_up.extract_drained");
_Static_assert(offsetof(struct yd_t6_submit_up, extract_at_end) == 416, "yd_t6_submit_up.extract_at_end");
_Static_assert(offsetof(struct yd_t6_submit_up, drain_us) == 424, "yd_t6_submit_up.drain_us");
_Static_assert(offsetof(struct yd_t6_submit_up, drain_refusal) == 428, "yd_t6_submit_up.drain_refusal");
_Static_assert(offsetof(struct yd_t6_submit_up, drain_sync_updates) == 432, "yd_t6_submit_up.drain_sync_updates");
_Static_assert(offsetof(struct yd_t6_submit_up, drain_cs_ack) == 436, "yd_t6_submit_up.drain_cs_ack");
_Static_assert(offsetof(struct yd_t6_submit_up, drain_cs_irq_acks) == 440, "yd_t6_submit_up.drain_cs_irq_acks");
_Static_assert(offsetof(struct yd_t6_submit_up, drain_idle_acks) == 444, "yd_t6_submit_up.drain_idle_acks");
_Static_assert(sizeof(struct yd_t6_osal_mem) == 200, "struct yd_t6_osal_mem");
_Static_assert(offsetof(struct yd_t6_osal_mem, fw) == 0, "yd_t6_osal_mem.fw");
_Static_assert(offsetof(struct yd_t6_osal_mem, pool) == 24, "yd_t6_osal_mem.pool");
_Static_assert(offsetof(struct yd_t6_osal_mem, pool_pages) == 32, "yd_t6_osal_mem.pool_pages");
_Static_assert(offsetof(struct yd_t6_osal_mem, tables_pa) == 40, "yd_t6_osal_mem.tables_pa");
_Static_assert(offsetof(struct yd_t6_osal_mem, queue) == 48, "yd_t6_osal_mem.queue");
_Static_assert(offsetof(struct yd_t6_osal_mem, ring) == 72, "yd_t6_osal_mem.ring");
_Static_assert(offsetof(struct yd_t6_osal_mem, heap_pool) == 96, "yd_t6_osal_mem.heap_pool");
_Static_assert(offsetof(struct yd_t6_osal_mem, heap_chunks) == 120, "yd_t6_osal_mem.heap_chunks");
_Static_assert(offsetof(struct yd_t6_osal_mem, carve) == 144, "yd_t6_osal_mem.carve");
_Static_assert(offsetof(struct yd_t6_osal_mem, vm_pool) == 168, "yd_t6_osal_mem.vm_pool");
_Static_assert(offsetof(struct yd_t6_osal_mem, vm_pool_pages) == 176, "yd_t6_osal_mem.vm_pool_pages");
_Static_assert(offsetof(struct yd_t6_osal_mem, vm_tables_pa) == 184, "yd_t6_osal_mem.vm_tables_pa");
_Static_assert(offsetof(struct yd_t6_osal_mem, heap_initial_chunks) == 192, "yd_t6_osal_mem.heap_initial_chunks");
_Static_assert(offsetof(struct yd_t6_osal_mem, carve_reserved) == 196, "yd_t6_osal_mem.carve_reserved");
_Static_assert(sizeof(struct yd_t6_osal_counts) == 80, "struct yd_t6_osal_counts");
_Static_assert(offsetof(struct yd_t6_osal_counts, submitted) == 0, "yd_t6_osal_counts.submitted");
_Static_assert(offsetof(struct yd_t6_osal_counts, completed) == 8, "yd_t6_osal_counts.completed");
_Static_assert(offsetof(struct yd_t6_osal_counts, live_pages) == 16, "yd_t6_osal_counts.live_pages");
_Static_assert(offsetof(struct yd_t6_osal_counts, live_pages_high) == 20, "yd_t6_osal_counts.live_pages_high");
_Static_assert(offsetof(struct yd_t6_osal_counts, held) == 24, "yd_t6_osal_counts.held");
_Static_assert(offsetof(struct yd_t6_osal_counts, refused_frees) == 28, "yd_t6_osal_counts.refused_frees");
_Static_assert(offsetof(struct yd_t6_osal_counts, dead_refusal) == 32, "yd_t6_osal_counts.dead_refusal");
_Static_assert(offsetof(struct yd_t6_osal_counts, dead_value) == 36, "yd_t6_osal_counts.dead_value");
_Static_assert(offsetof(struct yd_t6_osal_counts, restarts) == 40, "yd_t6_osal_counts.restarts");
_Static_assert(offsetof(struct yd_t6_osal_counts, last_refusal) == 44, "yd_t6_osal_counts.last_refusal");
_Static_assert(offsetof(struct yd_t6_osal_counts, last_value) == 48, "yd_t6_osal_counts.last_value");
_Static_assert(offsetof(struct yd_t6_osal_counts, oom_chunks) == 52, "yd_t6_osal_counts.oom_chunks");
_Static_assert(offsetof(struct yd_t6_osal_counts, oom_no_chunk) == 56, "yd_t6_osal_counts.oom_no_chunk");
_Static_assert(offsetof(struct yd_t6_osal_counts, heap_chunks) == 60, "yd_t6_osal_counts.heap_chunks");
_Static_assert(offsetof(struct yd_t6_osal_counts, unended) == 64, "yd_t6_osal_counts.unended");
_Static_assert(offsetof(struct yd_t6_osal_counts, down) == 68, "yd_t6_osal_counts.down");
_Static_assert(offsetof(struct yd_t6_osal_counts, memory_kept) == 72, "yd_t6_osal_counts.memory_kept");
_Static_assert(offsetof(struct yd_t6_osal_counts, stops_refused) == 76, "yd_t6_osal_counts.stops_refused");
_Static_assert(sizeof(struct yd_t6_display_bases) == 64, "struct yd_t6_display_bases");
_Static_assert(offsetof(struct yd_t6_display_bases, vop_mmu) == 8, "yd_t6_display_bases.vop_mmu");
_Static_assert(offsetof(struct yd_t6_display_bases, hdmi) == 56, "yd_t6_display_bases.hdmi");
_Static_assert(sizeof(struct yd_t6_display_adopt) == 192, "struct yd_t6_display_adopt");
_Static_assert(offsetof(struct yd_t6_display_adopt, pd_vop) == 16, "yd_t6_display_adopt.pd_vop");
_Static_assert(offsetof(struct yd_t6_display_adopt, version) == 44, "yd_t6_display_adopt.version");
_Static_assert(offsetof(struct yd_t6_display_adopt, timing) == 64, "yd_t6_display_adopt.timing");
_Static_assert(offsetof(struct yd_t6_display_adopt, mmu_status) == 108, "yd_t6_display_adopt.mmu_status");
_Static_assert(offsetof(struct yd_t6_display_adopt, running) == 124, "yd_t6_display_adopt.running");
_Static_assert(offsetof(struct yd_t6_display_adopt, ovl_layer_sel) == 144, "yd_t6_display_adopt.ovl_layer_sel");
_Static_assert(offsetof(struct yd_t6_display_adopt, fb) == 156, "yd_t6_display_adopt.fb");
_Static_assert(offsetof(struct yd_t6_display_adopt, shown) == 176, "yd_t6_display_adopt.shown");
_Static_assert(sizeof(struct yd_t6_display_status) == 152, "struct yd_t6_display_status");
_Static_assert(offsetof(struct yd_t6_display_status, frames) == 28, "yd_t6_display_status.frames");
_Static_assert(offsetof(struct yd_t6_display_status, vop) == 36, "yd_t6_display_status.vop");
_Static_assert(offsetof(struct yd_t6_display_status, soc_status1) == 96, "yd_t6_display_status.soc_status1");
_Static_assert(offsetof(struct yd_t6_display_status, vo1_usable) == 104, "yd_t6_display_status.vo1_usable");
_Static_assert(offsetof(struct yd_t6_display_status, monitor) == 120, "yd_t6_display_status.monitor");
_Static_assert(offsetof(struct yd_t6_display_status, cru_gate60) == 148, "yd_t6_display_status.cru_gate60");
_Static_assert(sizeof(struct yd_t6_screen) == 48, "struct yd_t6_screen");
_Static_assert(offsetof(struct yd_t6_screen, last) == 0, "yd_t6_screen.last");
_Static_assert(offsetof(struct yd_t6_screen, held) == 8, "yd_t6_screen.held");
_Static_assert(offsetof(struct yd_t6_screen, state) == 24, "yd_t6_screen.state");
_Static_assert(offsetof(struct yd_t6_screen, n_held) == 28, "yd_t6_screen.n_held");
_Static_assert(offsetof(struct yd_t6_screen, width) == 32, "yd_t6_screen.width");
_Static_assert(offsetof(struct yd_t6_screen, height) == 36, "yd_t6_screen.height");
_Static_assert(offsetof(struct yd_t6_screen, stride) == 40, "yd_t6_screen.stride");
_Static_assert(offsetof(struct yd_t6_screen, flips) == 44, "yd_t6_screen.flips");
_Static_assert(sizeof(struct yd_t6_display_cold_bases) == 88, "struct yd_t6_display_cold_bases");
_Static_assert(offsetof(struct yd_t6_display_cold_bases, vop_grf) == 64, "yd_t6_display_cold_bases.vop_grf");
_Static_assert(offsetof(struct yd_t6_display_cold_bases, vo1_grf) == 72, "yd_t6_display_cold_bases.vo1_grf");
_Static_assert(offsetof(struct yd_t6_display_cold_bases, phy) == 80, "yd_t6_display_cold_bases.phy");
_Static_assert(sizeof(struct yd_t6_display_cold) == 20, "struct yd_t6_display_cold");
_Static_assert(offsetof(struct yd_t6_display_cold, error) == 4, "yd_t6_display_cold.error");
_Static_assert(offsetof(struct yd_t6_display_cold, refusal) == 8, "yd_t6_display_cold.refusal");
_Static_assert(offsetof(struct yd_t6_display_cold, index) == 12, "yd_t6_display_cold.index");
_Static_assert(offsetof(struct yd_t6_display_cold, detail) == 16, "yd_t6_display_cold.detail");
_Static_assert(sizeof(struct yd_t6_screen_start) == 24, "struct yd_t6_screen_start");
_Static_assert(offsetof(struct yd_t6_screen_start, route) == 0, "yd_t6_screen_start.route");
_Static_assert(offsetof(struct yd_t6_screen_start, cold) == 4, "yd_t6_screen_start.cold");
_Static_assert(sizeof(struct yd_sn65dsi8x_config) == 8, "struct yd_sn65dsi8x_config");
_Static_assert(offsetof(struct yd_sn65dsi8x_config, flags) == 0, "yd_sn65dsi8x_config.flags");
_Static_assert(offsetof(struct yd_sn65dsi8x_config, lanes) == 4, "yd_sn65dsi8x_config.lanes");
_Static_assert(sizeof(struct yd_sn65dsi8x_mode) == 20, "struct yd_sn65dsi8x_mode");
_Static_assert(offsetof(struct yd_sn65dsi8x_mode, hactive) == 4, "yd_sn65dsi8x_mode.hactive");
_Static_assert(offsetof(struct yd_sn65dsi8x_mode, vfp) == 18, "yd_sn65dsi8x_mode.vfp");
_Static_assert(sizeof(struct yd_sn65dsi8x_data) == 24, "struct yd_sn65dsi8x_data");
_Static_assert(offsetof(struct yd_sn65dsi8x_data, lvds_clk_range) == 9, "yd_sn65dsi8x_data.lvds_clk_range");
_Static_assert(offsetof(struct yd_sn65dsi8x_data, irq_stat) == 13, "yd_sn65dsi8x_data.irq_stat");
_Static_assert(offsetof(struct yd_sn65dsi8x_data, id_tries) == 15, "yd_sn65dsi8x_data.id_tries");
_Static_assert(offsetof(struct yd_sn65dsi8x_data, dsi_clk_khz) == 16, "yd_sn65dsi8x_data.dsi_clk_khz");
_Static_assert(offsetof(struct yd_sn65dsi8x_data, lvds_clk_khz) == 20, "yd_sn65dsi8x_data.lvds_clk_khz");
_Static_assert(sizeof(struct yd_dsi_host_status) == 12, "struct yd_dsi_host_status");
_Static_assert(offsetof(struct yd_dsi_host_status, reset) == 8, "yd_dsi_host_status.reset");
_Static_assert(sizeof(struct yd_sn65dsi8x_chain) == 48, "struct yd_sn65dsi8x_chain");
_Static_assert(offsetof(struct yd_sn65dsi8x_chain, host_status) == 40, "yd_sn65dsi8x_chain.host_status");
_Static_assert(sizeof(struct yd_pvr_bus) == 32, "struct yd_pvr_bus");
_Static_assert(offsetof(struct yd_pvr_bus, ctx) == 0, "yd_pvr_bus.ctx");
_Static_assert(offsetof(struct yd_pvr_bus, read32) == 8, "yd_pvr_bus.read32");
_Static_assert(offsetof(struct yd_pvr_bus, write32) == 16, "yd_pvr_bus.write32");
_Static_assert(offsetof(struct yd_pvr_bus, barrier) == 24, "yd_pvr_bus.barrier");
_Static_assert(sizeof(struct yd_pvr_layer) == 64, "struct yd_pvr_layer");
_Static_assert(offsetof(struct yd_pvr_layer, regs) == 0, "yd_pvr_layer.regs");
_Static_assert(offsetof(struct yd_pvr_layer, env) == 8, "yd_pvr_layer.env");
_Static_assert(offsetof(struct yd_pvr_layer, bus) == 16, "yd_pvr_layer.bus");
_Static_assert(offsetof(struct yd_pvr_layer, kernel_pc) == 24, "yd_pvr_layer.kernel_pc");
_Static_assert(offsetof(struct yd_pvr_layer, fw_code_devva) == 32, "yd_pvr_layer.fw_code_devva");
_Static_assert(offsetof(struct yd_pvr_layer, fw_data_devva) == 40, "yd_pvr_layer.fw_data_devva");
_Static_assert(offsetof(struct yd_pvr_layer, core_clock_hz) == 48, "yd_pvr_layer.core_clock_hz");
_Static_assert(offsetof(struct yd_pvr_layer, poll_timeout_us) == 52, "yd_pvr_layer.poll_timeout_us");
_Static_assert(offsetof(struct yd_pvr_layer, poll_step_us) == 56, "yd_pvr_layer.poll_step_us");
_Static_assert(offsetof(struct yd_pvr_layer, powered) == 60, "yd_pvr_layer.powered");
_Static_assert(sizeof(struct yd_pvr_km_ops) == 56, "struct yd_pvr_km_ops");
_Static_assert(offsetof(struct yd_pvr_km_ops, flush) == 8, "yd_pvr_km_ops.flush");
_Static_assert(offsetof(struct yd_pvr_km_ops, invd) == 16, "yd_pvr_km_ops.invd");
_Static_assert(offsetof(struct yd_pvr_km_ops, fence) == 24, "yd_pvr_km_ops.fence");
_Static_assert(offsetof(struct yd_pvr_km_ops, busy_wait_us) == 32, "yd_pvr_km_ops.busy_wait_us");
_Static_assert(offsetof(struct yd_pvr_km_ops, log) == 40, "yd_pvr_km_ops.log");
_Static_assert(offsetof(struct yd_pvr_km_ops, wait_irq_us) == 48, "yd_pvr_km_ops.wait_irq_us");
_Static_assert(sizeof(struct yd_pvr_span) == 16, "struct yd_pvr_span");
_Static_assert(offsetof(struct yd_pvr_km, phys) == 8, "yd_pvr_km.phys");
_Static_assert(offsetof(struct yd_pvr_km, size) == 16, "yd_pvr_km.size");
_Static_assert(offsetof(struct yd_pvr_km, ops) == 24, "yd_pvr_km.ops");
_Static_assert(offsetof(struct yd_pvr_km, bus) == 32, "yd_pvr_km.bus");
_Static_assert(offsetof(struct yd_pvr_km, regs) == 40, "yd_pvr_km.regs");
_Static_assert(offsetof(struct yd_pvr_km, fw_main_size) == 48, "yd_pvr_km.fw_main_size");
_Static_assert(offsetof(struct yd_pvr_km, pool_off) == 64, "yd_pvr_km.pool_off");
_Static_assert(offsetof(struct yd_pvr_km, heap_next) == 68, "yd_pvr_km.heap_next");
_Static_assert(offsetof(struct yd_pvr_km, place_n) == 88, "yd_pvr_km.place_n");
_Static_assert(offsetof(struct yd_pvr_km, place) == 96, "yd_pvr_km.place");
_Static_assert(offsetof(struct yd_pvr_km, kccb_ctl_off) == 608, "yd_pvr_km.kccb_ctl_off");
_Static_assert(offsetof(struct yd_pvr_km, kccb_posts) == 628, "yd_pvr_km.kccb_posts");
_Static_assert(offsetof(struct yd_pvr_km, pm_bump) == 632, "yd_pvr_km.pm_bump");
_Static_assert(offsetof(struct yd_pvr_km, nfls) == 664, "yd_pvr_km.nfls");
_Static_assert(offsetof(struct yd_pvr_km, fl_pool_phys) == 672, "yd_pvr_km.fl_pool_phys");
_Static_assert(offsetof(struct yd_pvr_km, fls) == 680, "yd_pvr_km.fls");
_Static_assert(sizeof(struct yd_pvr_fl) == 72, "struct yd_pvr_fl");
_Static_assert(offsetof(struct yd_pvr_fl, arr) == 16, "yd_pvr_fl.arr");
_Static_assert(offsetof(struct yd_pvr_fl, backing_phys) == 24, "yd_pvr_fl.backing_phys");
_Static_assert(offsetof(struct yd_pvr_fl, npages) == 32, "yd_pvr_fl.npages");
_Static_assert(offsetof(struct yd_pvr_fl, grows) == 56, "yd_pvr_fl.grows");
_Static_assert(offsetof(struct yd_pvr_fl, arr_gpu) == 64, "yd_pvr_fl.arr_gpu");
_Static_assert(offsetof(struct yd_pvr_km, sysinit_off) == 680 + 72 * YD_PVR_FL_MAX, "yd_pvr_km.sysinit_off");
_Static_assert(offsetof(struct yd_pvr_km, hwrinfobuf_off) == 680 + 72 * YD_PVR_FL_MAX + 12,
	       "yd_pvr_km.hwrinfobuf_off");
_Static_assert(offsetof(struct yd_pvr_km, fl_grow_pfn) == 680 + 72 * YD_PVR_FL_MAX + 16,
	       "yd_pvr_km.fl_grow_pfn");
_Static_assert(offsetof(struct yd_pvr_km, fw_stats) ==
		       680 + 72 * YD_PVR_FL_MAX + 16 + 4 * YD_PVR_FL_GROWS_MAX * YD_PVR_FL_MAX + 4 * YD_PVR_FL_MAX + 8,
	       "yd_pvr_km.fw_stats");
_Static_assert(offsetof(struct yd_pvr_km, stop_cause) ==
		       680 + 72 * YD_PVR_FL_MAX + 16 + 4 * YD_PVR_FL_GROWS_MAX * YD_PVR_FL_MAX + 4 * YD_PVR_FL_MAX + 36,
	       "yd_pvr_km.stop_cause");
_Static_assert(offsetof(struct yd_pvr_km, fwccb_check) ==
		       680 + 72 * YD_PVR_FL_MAX + 16 + 4 * YD_PVR_FL_GROWS_MAX * YD_PVR_FL_MAX + 4 * YD_PVR_FL_MAX + 56,
	       "yd_pvr_km.fwccb_check");
_Static_assert(offsetof(struct yd_pvr_km, fw_uncached) ==
		       680 + 72 * YD_PVR_FL_MAX + 16 + 4 * YD_PVR_FL_GROWS_MAX * YD_PVR_FL_MAX + 4 * YD_PVR_FL_MAX + 80,
	       "yd_pvr_km.fw_uncached");
_Static_assert(offsetof(struct yd_pvr_km, pool_top_above) ==
		       680 + 72 * YD_PVR_FL_MAX + 16 + 4 * YD_PVR_FL_GROWS_MAX * YD_PVR_FL_MAX + 4 * YD_PVR_FL_MAX + 88,
	       "yd_pvr_km.pool_top_above");
_Static_assert(sizeof(struct yd_pvr_km) ==
		       680 + 72 * YD_PVR_FL_MAX + 16 + 4 * YD_PVR_FL_GROWS_MAX * YD_PVR_FL_MAX + 4 * YD_PVR_FL_MAX + 104,
	       "struct yd_pvr_km");
_Static_assert(sizeof(struct yd_pvr_fwinit) == 28, "struct yd_pvr_fwinit");
_Static_assert(sizeof(struct yd_pvr_hwrt) == 176, "struct yd_pvr_hwrt");
_Static_assert(offsetof(struct yd_pvr_hwrt, tpc) == 32, "yd_pvr_hwrt.tpc");
_Static_assert(offsetof(struct yd_pvr_hwrt, mlist) == 128, "yd_pvr_hwrt.mlist");
_Static_assert(offsetof(struct yd_pvr_hwrt, next) == 168, "yd_pvr_hwrt.next");
_Static_assert(sizeof(struct yd_pvr_render_cfg) == 56, "struct yd_pvr_render_cfg");
_Static_assert(sizeof(struct yd_pvr_render_ops) == 16, "struct yd_pvr_render_ops");
_Static_assert(offsetof(struct yd_pvr_render, ops) == 56, "yd_pvr_render.ops");
_Static_assert(offsetof(struct yd_pvr_render, gen_b) == 68, "yd_pvr_render.gen_b");
_Static_assert(offsetof(struct yd_pvr_render, last_hs) == 148, "yd_pvr_render.last_hs");
_Static_assert(offsetof(struct yd_pvr_render, vdm_cs) == 160, "yd_pvr_render.vdm_cs");
_Static_assert(offsetof(struct yd_pvr_render, reposts) == 184, "yd_pvr_render.reposts");
_Static_assert(offsetof(struct yd_pvr_render, last_frag_cmd) == 224, "yd_pvr_render.last_frag_cmd");
_Static_assert(offsetof(struct yd_pvr_render, last_kick) == 544, "yd_pvr_render.last_kick");
_Static_assert(offsetof(struct yd_pvr_render, hwrt) == 864, "yd_pvr_render.hwrt");
_Static_assert(sizeof(struct yd_pvr_kick_stamp) == 72, "struct yd_pvr_kick_stamp");
_Static_assert(sizeof(struct yd_pvr_kick_times) == 24 + 72 * (1 + YD_PVR_KT_RING),
	       "struct yd_pvr_kick_times");
_Static_assert(sizeof(struct yd_pvr_kick_us) == 52, "struct yd_pvr_kick_us");
_Static_assert(offsetof(struct yd_pvr_kick_stamp, t_wait) == 48, "yd_pvr_kick_stamp.t_wait");
_Static_assert(offsetof(struct yd_pvr_kick_stamp, seq) == 64, "yd_pvr_kick_stamp.seq");
_Static_assert(offsetof(struct yd_pvr_kick_times, prev_frag) == 16, "yd_pvr_kick_times.prev_frag");
_Static_assert(offsetof(struct yd_pvr_kick_times, ring) == 24 + 72, "yd_pvr_kick_times.ring");
_Static_assert(offsetof(struct yd_pvr_kick_us, kick_geom_us) == 16, "yd_pvr_kick_us.kick_geom_us");
_Static_assert(offsetof(struct yd_pvr_kick_us, frag_frag_us) == 32, "yd_pvr_kick_us.frag_frag_us");
_Static_assert(offsetof(struct yd_pvr_kick_us, flags) == 40, "yd_pvr_kick_us.flags");
_Static_assert(offsetof(struct yd_pvr_render, kick_times) == 864 + 176 * YD_PVR_HWRT_SETS,
	       "yd_pvr_render.kick_times");
_Static_assert(offsetof(struct yd_pvr_render, grow_scene) ==
		       864 + 176 * YD_PVR_HWRT_SETS + sizeof(struct yd_pvr_kick_times),
	       "yd_pvr_render.grow_scene");
_Static_assert(sizeof(struct yd_pvr_grow_scene) == 16, "struct yd_pvr_grow_scene");
_Static_assert(sizeof(struct yd_pvr_render) ==
	       864 + 176 * YD_PVR_HWRT_SETS + sizeof(struct yd_pvr_kick_times) + 16 +
		       sizeof(struct yd_pvr_post_ring) + sizeof(struct yd_pvr_pr_dump),
	       "struct yd_pvr_render");
_Static_assert(sizeof(struct yd_pvr_pr_dump) == 8 + 8 * YD_PVR_GEOM_UFO_SLOTS, "struct yd_pvr_pr_dump");
_Static_assert(sizeof(struct yd_pvr_post_ring) == 16 * YD_PVR_POST_RING, "struct yd_pvr_post_ring");
_Static_assert(offsetof(struct yd_pvr_render, post_ring) ==
		       864 + 176 * YD_PVR_HWRT_SETS + sizeof(struct yd_pvr_kick_times) + 16,
	       "yd_pvr_render.post_ring");
_Static_assert(sizeof(struct yd_pvr_bo) == 24, "struct yd_pvr_bo");
_Static_assert(offsetof(struct yd_pvr_bo, heap_off) == 16, "yd_pvr_bo.heap_off");
_Static_assert(sizeof(struct yd_pvr_pool) == YD_PVR_POOL_BYTES, "struct yd_pvr_pool");
#if defined(CONFIG_YAKOGL_TEST_KNOBS) || defined(CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP)
_Static_assert(sizeof(struct pvr_debug_tq) == 88, "struct pvr_debug_tq");
_Static_assert(offsetof(struct pvr_debug_tq, kicks) == 52, "pvr_debug_tq.kicks");
_Static_assert(offsetof(struct pvr_debug_tq, params) == 64, "pvr_debug_tq.params");
#endif

_Static_assert(sizeof(struct yd_imx8mp_media_data) == 48, "struct yd_imx8mp_media_data");
_Static_assert(offsetof(struct yd_imx8mp_media_data, anatop_base) == 24, "yd_imx8mp_media_data.anatop_base");
_Static_assert(offsetof(struct yd_imx8mp_media_data, users) == 32, "yd_imx8mp_media_data.users");
_Static_assert(offsetof(struct yd_imx8mp_media_data, last) == 40, "yd_imx8mp_media_data.last");
_Static_assert(sizeof(struct yd_am62p_dss_config) == 36, "struct yd_am62p_dss_config");
_Static_assert(offsetof(struct yd_am62p_dss_config, hactive) == 4, "yd_am62p_dss_config.hactive");
_Static_assert(offsetof(struct yd_am62p_dss_config, vbp) == 18, "yd_am62p_dss_config.vbp");
_Static_assert(offsetof(struct yd_am62p_dss_config, flags) == 20, "yd_am62p_dss_config.flags");
_Static_assert(offsetof(struct yd_am62p_dss_config, vp_index) == 24, "yd_am62p_dss_config.vp_index");
_Static_assert(offsetof(struct yd_am62p_dss_config, safety_height) == 32, "yd_am62p_dss_config.safety_height");
_Static_assert(sizeof(struct yd_am62p_dss_stats) == 28, "struct yd_am62p_dss_stats");
_Static_assert(sizeof(struct yd_am62p_dss_data) == 184, "struct yd_am62p_dss_data");
_Static_assert(offsetof(struct yd_am62p_dss_data, vp) == 32, "yd_am62p_dss_data.vp");
_Static_assert(offsetof(struct yd_am62p_dss_data, safety_buf) == 40, "yd_am62p_dss_data.safety_buf");
_Static_assert(offsetof(struct yd_am62p_dss_data, app_addr) == 56, "yd_am62p_dss_data.app_addr");
_Static_assert(offsetof(struct yd_am62p_dss_data, app_format) == 76, "yd_am62p_dss_data.app_format");
_Static_assert(offsetof(struct yd_am62p_dss_data, app_seq_pending) == 80, "yd_am62p_dss_data.app_seq_pending");
_Static_assert(offsetof(struct yd_am62p_dss_data, app_seq_shown) == 84, "yd_am62p_dss_data.app_seq_shown");
_Static_assert(offsetof(struct yd_am62p_dss_data, app_commit_pending) == 88, "yd_am62p_dss_data.app_commit_pending");
_Static_assert(offsetof(struct yd_am62p_dss_data, safety_flip_pending) == 92, "yd_am62p_dss_data.safety_flip_pending");
_Static_assert(offsetof(struct yd_am62p_dss_data, safety_front) == 96, "yd_am62p_dss_data.safety_front");
_Static_assert(offsetof(struct yd_am62p_dss_data, app_enabled) == 100, "yd_am62p_dss_data.app_enabled");
_Static_assert(offsetof(struct yd_am62p_dss_data, output_enabled) == 104, "yd_am62p_dss_data.output_enabled");
_Static_assert(offsetof(struct yd_am62p_dss_data, stats) == 108, "yd_am62p_dss_data.stats");
_Static_assert(offsetof(struct yd_am62p_dss_data, app_addr_pending) == 136, "yd_am62p_dss_data.app_addr_pending");
_Static_assert(offsetof(struct yd_am62p_dss_data, app_addr_shown) == 144, "yd_am62p_dss_data.app_addr_shown");
_Static_assert(offsetof(struct yd_am62p_dss_data, app_addr_unsure) == 152, "yd_am62p_dss_data.app_addr_unsure");
_Static_assert(offsetof(struct yd_am62p_dss_data, go_enter) == 160, "yd_am62p_dss_data.go_enter");
_Static_assert(offsetof(struct yd_am62p_dss_data, go_exit) == 164, "yd_am62p_dss_data.go_exit");
_Static_assert(offsetof(struct yd_am62p_dss_data, app_go_mark) == 168, "yd_am62p_dss_data.app_go_mark");
_Static_assert(offsetof(struct yd_am62p_dss_data, app_go_clean) == 172, "yd_am62p_dss_data.app_go_clean");
_Static_assert(offsetof(struct yd_am62p_dss_data, app_busy_all) == 176, "yd_am62p_dss_data.app_busy_all");
_Static_assert(sizeof(struct yd_am62p_dss_plane) == 32, "struct yd_am62p_dss_plane");
_Static_assert(offsetof(struct yd_am62p_dss_plane, addr) == 8, "yd_am62p_dss_plane.addr");
_Static_assert(offsetof(struct yd_am62p_dss_plane, stride_bytes) == 24, "yd_am62p_dss_plane.stride_bytes");
_Static_assert(sizeof(struct yd_cdns_dsi_data) == 64, "struct yd_cdns_dsi_data");
_Static_assert(offsetof(struct yd_cdns_dsi_data, wiz) == 24, "yd_cdns_dsi_data.wiz");
_Static_assert(offsetof(struct yd_cdns_dsi_data, rate) == 32, "yd_cdns_dsi_data.rate");
_Static_assert(offsetof(struct yd_cdns_dsi_data, band) == 52, "yd_cdns_dsi_data.band");
_Static_assert(offsetof(struct yd_cdns_dsi_data, line_bytes) == 56, "yd_cdns_dsi_data.line_bytes");
_Static_assert(sizeof(struct yd_cdns_dsi_request) == 44, "struct yd_cdns_dsi_request");
_Static_assert(offsetof(struct yd_cdns_dsi_request, vbp) == 18, "yd_cdns_dsi_request.vbp");
_Static_assert(offsetof(struct yd_cdns_dsi_request, bpp) == 20, "yd_cdns_dsi_request.bpp");
_Static_assert(offsetof(struct yd_cdns_dsi_request, psm_hz) == 40, "yd_cdns_dsi_request.psm_hz");
_Static_assert(sizeof(struct yd_lcdif_flip) == 16, "struct yd_lcdif_flip");
_Static_assert(offsetof(struct yd_lcdif_flip, pending) == 8, "yd_lcdif_flip.pending");
_Static_assert(sizeof(struct yd_lcdif_config) == 20, "struct yd_lcdif_config");
_Static_assert(offsetof(struct yd_lcdif_config, desc3_extra) == 12, "yd_lcdif_config.desc3_extra");
_Static_assert(offsetof(struct yd_lcdif_config, panic_high) == 18, "yd_lcdif_config.panic_high");
_Static_assert(sizeof(struct yd_lcdif_mode) == 36, "struct yd_lcdif_mode");
_Static_assert(offsetof(struct yd_lcdif_mode, vback) == 32, "yd_lcdif_mode.vback");
_Static_assert(sizeof(struct yd_lcdif_data) == 56, "struct yd_lcdif_data");
_Static_assert(offsetof(struct yd_lcdif_data, fb) == 8, "yd_lcdif_data.fb");
_Static_assert(offsetof(struct yd_lcdif_data, prev_desc3) == 24, "yd_lcdif_data.prev_desc3");
_Static_assert(offsetof(struct yd_lcdif_data, irq_status) == 48, "yd_lcdif_data.irq_status");
_Static_assert(offsetof(struct yd_lcdif_data, on) == 52, "yd_lcdif_data.on");
_Static_assert(offsetof(struct yd_lcdif_data, ours) == 55, "yd_lcdif_data.ours");
_Static_assert(sizeof(struct yd_lcdif_scanout) == 32, "struct yd_lcdif_scanout");
_Static_assert(offsetof(struct yd_lcdif_scanout, bpp_code) == 16, "yd_lcdif_scanout.bpp_code");
_Static_assert(offsetof(struct yd_lcdif_scanout, phys) == 24, "yd_lcdif_scanout.phys");
_Static_assert(sizeof(struct yd_samsung_dsim_config) == 20, "struct yd_samsung_dsim_config");
_Static_assert(offsetof(struct yd_samsung_dsim_config, flags) == 16, "yd_samsung_dsim_config.flags");
_Static_assert(sizeof(struct yd_samsung_dsim_mode) == 40, "struct yd_samsung_dsim_mode");
_Static_assert(offsetof(struct yd_samsung_dsim_mode, lanes) == 36, "yd_samsung_dsim_mode.lanes");
_Static_assert(sizeof(struct yd_samsung_dsim_data) == 64, "struct yd_samsung_dsim_data");
_Static_assert(offsetof(struct yd_samsung_dsim_data, pixel_clock_hz) == 8, "yd_samsung_dsim_data.pixel_clock_hz");
_Static_assert(offsetof(struct yd_samsung_dsim_data, pll_p) == 28, "yd_samsung_dsim_data.pll_p");
_Static_assert(offsetof(struct yd_samsung_dsim_data, phytiming) == 40, "yd_samsung_dsim_data.phytiming");
_Static_assert(offsetof(struct yd_samsung_dsim_data, step) == 52, "yd_samsung_dsim_data.step");
_Static_assert(offsetof(struct yd_samsung_dsim_data, attached) == 60, "yd_samsung_dsim_data.attached");
#else
#error "yakogl_drivers.h: LP64 targets only"
#endif

#ifdef __cplusplus
}
#endif

#endif /* YAKOGL_DRIVERS_H */
