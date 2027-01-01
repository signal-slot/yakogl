/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * v3d_board_tap_mock: the V3D deqp image's printk tap and record
 * (driver/samples/zephyr/deqp/src/v3d_board.c, included unchanged) on the
 * host, against a UART and a screen that are buffers, a clock and a work
 * queue the test drives (test/stub/zephyr).
 *
 * What it holds: every dEQP result line on the UART has its
 * "v3d_deqp: case #N" line with the same case name, in order, before the
 * photo deadline's record, across it and after it; the record cuts no line;
 * the screen keeps the record once it is taken. That is the rule
 * tools/cts/deqp-uart-tally.py reads a console by (a result line whose name
 * no case line carries is damaged and left out): in the reTerminal's S1 of
 * tools/cts/log/2026-12-15-reterminal-gles2-59697b9e and
 * 2026-12-16-reterminal-gles2-2bdda075 the image stopped its case lines at
 * the record, and its record cut a case line, so the cases after the
 * deadline had no result. And after an INCOMPLETE record the UART's last
 * line is the closing record ("v3d_deqp: build <id> INCOMPLETE END (...)"),
 * after every case line, whether dEQP or the lifetime ends the run: the
 * capture (tools/board/pi4.sh, reterminal.sh, pi5.sh) ends on it, and ended
 * on the INCOMPLETE record before, which cut off the cases after it.
 *
 * And the clocks (rpi_arm_clock.h): the ARM clock's maximum is asked for
 * once, after the V3D's, with the measured rate printed at boot; the rate at
 * the run's end is printed once, on the line before the run's last record (DONE
 * or the closing record), and not asked for while the V3D's clock switch holds
 * the mailbox.
 *
 * Each scenario runs in its own process (the image's state is static and
 * taken once per boot); the counts come back through shared memory.
 *
 * Built and run by its row in driver/samples/zephyr/deqp/test/check.rows
 * (tools/host_c_check.sh).
 */
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

#define CONFIG_DEQP_CASE "dEQP-GLES2.functional.shaders.operator.*"
#define CONFIG_V3D_DEQP_LIFETIME_S 240
#define CONFIG_V3D_DEQP_PHOTO_S 30
#define V3D_BUILD "mock"
#define CONFIG_YAKOGL_SHADERC_KEEP_BYTES (4u << 20)

/* v3d_board.c's links: the wrapped EGL and GL calls' real sides, the
 * board's mailbox, screen and watchdog, the back end's counters. */
#include <EGL/egl.h>
#include <GLES2/gl2.h>
EGLDisplay __real_eglGetDisplay(EGLNativeDisplayType id);
EGLDisplay __real_eglGetDisplay(EGLNativeDisplayType id)
{
	(void)id;
	return EGL_NO_DISPLAY;
}
EGLDisplay __real_eglGetPlatformDisplay(EGLenum platform, void *native, const EGLAttrib *attribs);
EGLDisplay __real_eglGetPlatformDisplay(EGLenum platform, void *native, const EGLAttrib *attribs)
{
	(void)platform;
	(void)native;
	(void)attribs;
	return EGL_NO_DISPLAY;
}
void __real_glGetShaderiv(GLuint shader, GLenum pname, GLint *params);
void __real_glGetShaderiv(GLuint shader, GLenum pname, GLint *params)
{
	(void)shader;
	(void)pname;
	*params = GL_TRUE;
}
void __real_glGetProgramiv(GLuint program, GLenum pname, GLint *params);
void __real_glGetProgramiv(GLuint program, GLenum pname, GLint *params)
{
	(void)program;
	(void)pname;
	*params = GL_TRUE;
}
void __real_glGetShaderInfoLog(GLuint shader, GLsizei size, GLsizei *length, GLchar *log);
void __real_glGetShaderInfoLog(GLuint shader, GLsizei size, GLsizei *length, GLchar *log)
{
	(void)shader;
	(void)size;
	(void)log;
	*length = 0;
}
void __real_glGetProgramInfoLog(GLuint program, GLsizei size, GLsizei *length, GLchar *log);
void __real_glGetProgramInfoLog(GLuint program, GLsizei size, GLsizei *length, GLchar *log)
{
	(void)program;
	(void)size;
	(void)log;
	*length = 0;
}

#include "../src/v3d_board.c"

/* ---- the board around it -------------------------------------------------- */

static char uart[1 << 20];
static size_t uart_len;
static char screen[1 << 16]; /* what fbcon drew since it was last attached */
static size_t screen_len;
static unsigned attaches;
static uint8_t fb_mem[64];
static printk_hook_fn_t hook;
static int64_t now_ms;

static int uart_put(int c)
{
	if (uart_len < sizeof(uart) - 1)
		uart[uart_len++] = (char)c;
	return c;
}

static int screen_put(int c)
{
	if (screen_len < sizeof(screen) - 1)
		screen[screen_len++] = (char)c;
	return c;
}

void __printk_hook_install(printk_hook_fn_t fn)
{
	hook = fn;
}

printk_hook_fn_t __printk_get_hook(void)
{
	return hook;
}

void printk(const char *fmt, ...)
{
	char b[2048];
	va_list ap;

	va_start(ap, fmt);
	vsnprintf(b, sizeof(b), fmt, ap);
	va_end(ap);
	for (const char *p = b; *p; p++)
		hook((unsigned char)*p);
}

void __stdout_hook_install(int (*h)(int c))
{
	(void)h;
}

void fbcon_attach(uint8_t *fbp, uint32_t width, uint32_t pitch, uint32_t rows_px, uint32_t scale)
{
	(void)fbp;
	(void)width;
	(void)pitch;
	(void)rows_px;
	(void)scale;
	attaches++;
	screen_len = 0; /* the screen is cleared */
	__printk_hook_install(screen_put);
}

int rpi_mbox_init(void)
{
	return 0;
}

int rpi_fb_alloc(uint32_t width, uint32_t height, struct rpi_fb *f)
{
	memset(f, 0, sizeof(*f));
	f->cpu = fb_mem;
	f->width = width;
	f->height = height;
	f->pitch = width * 4;
	return 0;
}

/* the firmware: the ids of the rate requests in order, and the measured ARM
 * clock the test sets */
static uint32_t asked_id[8], asked_hz[8];
static unsigned n_asked, n_measured;
static uint32_t measured_arm_hz = 1500000000u;
/* run inside the V3D clock switch, as a work item that preempts it */
static void (*during_clock_switch)(void);

int rpi_clock_state(uint32_t id, bool on)
{
	(void)id;
	(void)on;
	if (during_clock_switch)
		during_clock_switch();
	return 0;
}

int rpi_clock_rate(uint32_t id, uint32_t *hz)
{
	*hz = id == RPI_FW_CLK_ARM ? 600000000u : 250000000u;
	return 0;
}

int rpi_clock_max_rate(uint32_t id, uint32_t *hz)
{
	*hz = id == RPI_FW_CLK_ARM ? 1500000000u : 500000000u;
	return 0;
}

int rpi_clock_set_rate(uint32_t id, uint32_t hz)
{
	if (n_asked < ARRAY_SIZE(asked_id)) {
		asked_id[n_asked] = id;
		asked_hz[n_asked] = hz;
	}
	n_asked++;
	return 0;
}

int rpi_clock_measured_rate(uint32_t id, uint32_t *hz)
{
	n_measured++;
	*hz = id == RPI_FW_CLK_ARM ? measured_arm_hz : 0;
	return 0;
}

void rpi_wdog_announce(void)
{
	printk("board: PM watchdog resets (mock)\n");
}

void osal_v3d_diag_print(void)
{
}

uint32_t v3d_refused_draws(void)
{
	return 0;
}

int shc_online_keep_stats(size_t *in_use, size_t *peak)
{
	*in_use = 0;
	*peak = 0;
	return 0;
}

int64_t k_uptime_get(void)
{
	return now_ms;
}

int32_t k_sleep(k_timeout_t t)
{
	(void)t;
	return 0;
}

static bool in_isr;

bool k_is_in_isr(void)
{
	return in_isr;
}

int k_work_schedule(struct k_work_delayable *dwork, k_timeout_t delay)
{
	dwork->scheduled = true;
	dwork->due_ms = delay.abs ? delay.ms : now_ms + delay.ms;
	return 1;
}

/* the work queue: the item runs when the test says its time has come */
static void fire(struct k_work_delayable *dwork)
{
	if (!dwork->scheduled)
		return;
	if (now_ms < dwork->due_ms)
		now_ms = dwork->due_ms;
	dwork->scheduled = false;
	dwork->work.handler(&dwork->work);
}

/* ---- the checks ------------------------------------------------------------- */

struct counts {
	int checks, failures;
};
static struct counts *counts;

#define CHECK(cond, ...)                                     \
	do {                                                 \
		counts->checks++;                            \
		if (!(cond)) {                               \
			counts->failures++;                  \
			printf("FAIL %s:%d: ", __FILE__, __LINE__); \
			printf(__VA_ARGS__);                 \
			printf("\n");                        \
		}                                            \
	} while (0)

static const char prefix[] = "dEQP-GLES2.functional.shaders.operator.unary_operator.";

/* a dEQP result line, as the deqp sample prints it (deqp_log.c) */
static void result(unsigned i)
{
	now_ms += 70;
	printk("deqp: Pass %spre_increment_effect.case_%u\n", prefix, i);
}

/* the UART's lines, in order */
static int uart_lines(char ***out)
{
	static char copy[sizeof(uart)];
	static char *lines[1 << 14];
	int n = 0;

	memcpy(copy, uart, uart_len);
	copy[uart_len] = 0;
	for (char *s = strtok(copy, "\n"); s && n < (int)ARRAY_SIZE(lines); s = strtok(NULL, "\n"))
		lines[n++] = s;
	*out = lines;
	return n;
}

/* The tally's rule (deqp-uart-tally.py scan(): "damaged"): each result line
 * names a case a "v3d_deqp: case #N" line carries, the N in order from 0,
 * and every line of the UART is one of the image's whole lines (no line is
 * cut by another). Returns the number of result lines. */
static unsigned check_uart(const char *what)
{
	char **l;
	int n = uart_lines(&l);
	unsigned results = 0, cases = 0;

	for (int k = 0; k < n; k++) {
		const char *name;

		if (strncmp(l[k], "deqp: Pass ", 11) == 0) {
			name = l[k] + 11;
			CHECK(strncmp(name, prefix, sizeof(prefix) - 1) == 0 && !strstr(name, "v3d_deqp"),
			      "%s: a result line is whole: '%s'", what, l[k]);
			/* its case line is the next line, with its number and name */
			char want[64];

			snprintf(want, sizeof(want), "v3d_deqp: case #%u P ", results);
			bool ok = k + 1 < n && strncmp(l[k + 1], want, strlen(want)) == 0;
			const char *tail = ok ? strrchr(l[k + 1], ' ') : NULL;

			CHECK(ok && tail && strcmp(tail + 1, name) == 0,
			      "%s: result %u '%s' has its case line, got '%s'", what, results, name,
			      k + 1 < n ? l[k + 1] : "(none)");
			results++;
		} else if (strncmp(l[k], "v3d_deqp: case #", 16) == 0) {
			cases++;
		} else {
			/* the record's lines and the build lines: none carries a cut line */
			CHECK(!strstr(l[k], "deqp: Pass") && !strstr(l[k], "case #"),
			      "%s: a line holds a piece of a result or case line: '%s'", what, l[k]);
		}
	}
	CHECK(cases == results, "%s: %u case lines for %u result lines", what, cases, results);
	return results;
}

static unsigned count_in(const char *hay, size_t len, const char *needle)
{
	unsigned n = 0;
	size_t nl = strlen(needle);

	for (size_t i = 0; i + nl <= len; i++)
		if (memcmp(hay + i, needle, nl) == 0)
			n++;
	return n;
}

static void boot(void)
{
	hook = uart_put; /* the console's hook before the board's */
	v3d_deqp_board_init();
}

#define END_CLOCK "board: ARM clock measured 600000000 Hz at the end of the run ("

/* The line before `record` is the end's clock line, and there is one. */
static void check_end_clock(const char *what, const char *record)
{
	char **l;
	int n = uart_lines(&l);
	int at = -1;

	for (int k = 0; k < n; k++)
		if (strncmp(l[k], record, strlen(record)) == 0)
			at = k;
	CHECK(at > 0 && strncmp(l[at - 1], END_CLOCK, strlen(END_CLOCK)) == 0,
	      "%s: the line before '%s' is the end's clock, got '%s'", what, record,
	      at > 0 ? l[at - 1] : "(none)");
	CHECK(count_in(uart, uart_len, "at the end of the run") == 1, "%s: one end clock line",
	      what);
}

/* The bring-up asks for the V3D's clock, then once for the ARM's maximum. */
static void clocks_at_boot(void)
{
	boot();
	CHECK(n_asked == 2 && asked_id[0] == RPI_FW_CLK_V3D && asked_id[1] == RPI_FW_CLK_ARM &&
		      asked_hz[1] == 1500000000u,
	      "the V3D's rate, then the ARM's maximum: %u requests, ids %u %u, ARM %u Hz", n_asked,
	      asked_id[0], asked_id[1], asked_hz[1]);
	CHECK(count_in(uart, uart_len, "board: ARM clock requested 1500000000 Hz\n") == 1,
	      "the request is printed");
	CHECK(count_in(uart, uart_len, "board: ARM clock measured 1500000000 Hz at boot (") == 1,
	      "the measured rate at boot is printed");
}

static void closing_in_switch(void)
{
	fire(&closing_late_work);
}

/* The work queue takes the closing record while the V3D's clock switch is in
 * its mailbox request: no second request, and the line says so. */
static void closing_while_mailbox_busy(void)
{
	boot();
	result(0);
	fire(&deadline_work);
	result(1);
	fire(&lifetime_work);
	unsigned before = n_measured;

	during_clock_switch = closing_in_switch;
	plat.clock_set(plat.clock_ctx, true);
	CHECK(n_measured == before, "no request into the busy mailbox");
	CHECK(count_in(uart, uart_len,
		       "board: ARM clock not measured at the end of the run (-16)\n"
		       "v3d_deqp: build mock INCOMPLETE END (") == 1,
	      "the line says why, before the closing record");
}

/* The run goes on past the deadline: the record comes at the end of the
 * next result line (whose case line comes first), the case lines go on
 * after it, and the screen keeps the record. */
static void deadline_while_running(void)
{
	boot();
	for (unsigned i = 0; i < 10; i++)
		result(i);
	CHECK(deadline_work.scheduled &&
		      deadline_work.due_ms == (CONFIG_V3D_DEQP_LIFETIME_S - CONFIG_V3D_DEQP_PHOTO_S) * 1000,
	      "the deadline is set at LIFETIME_S - PHOTO_S");
	fire(&deadline_work);
	CHECK(!atomic_get(&record_taken), "the deadline waits for a line's end");
	result(10);
	CHECK(atomic_get(&record_taken) && mode == TAP_FROZEN, "the record is taken at that line's end");
	CHECK(strstr(screen, "v3d_deqp INCOMPLETE (the photo deadline came first)") == screen,
	      "the screen shows the INCOMPLETE record");
	CHECK(strstr(screen, "11 cases") != NULL, "the record counts the cases before it: '%.60s'",
	      screen);
	char shown[sizeof(screen)];
	size_t shown_len = screen_len;
	unsigned attached = attaches;

	memcpy(shown, screen, screen_len);
	for (unsigned i = 11; i < 40; i++)
		result(i);
	printk("yakogl/v3d: a driver line after the record\n");
	fire(&deadline_late_work); /* the late fallback finds the record taken */
	CHECK(screen_len == shown_len && memcmp(shown, screen, shown_len) == 0 && attaches == attached,
	      "the screen keeps the record");
	CHECK(count_in(uart, uart_len, "v3d_deqp INCOMPLETE") == 1, "one record on the UART");
	CHECK(check_uart("deadline while running") == 40, "40 result lines");
	/* the record is on the UART after case #10's line, before #11's */
	const char *rec = strstr(uart, "v3d_deqp INCOMPLETE");
	const char *c10 = strstr(uart, "v3d_deqp: case #10 ");
	const char *c11 = strstr(uart, "v3d_deqp: case #11 ");

	CHECK(rec && c10 && c11 && c10 < rec && rec < c11, "the record sits between case #10 and #11");
}

/* A run that prints nothing after the deadline (a hung job): the work
 * queue takes the record; the case lines still go on when the run does. */
static void deadline_while_silent(void)
{
	boot();
	for (unsigned i = 0; i < 5; i++)
		result(i);
	fire(&deadline_work);
	in_isr = true;
	printk("osal(v3d): a line from an interrupt\n");
	in_isr = false;
	CHECK(!atomic_get(&record_taken), "no record before the late fallback (nor in an interrupt)");
	CHECK(deadline_late_work.scheduled && deadline_late_work.due_ms == now_ms + DEADLINE_LINE_WAIT_MS,
	      "the fallback is DEADLINE_LINE_WAIT_MS after the deadline");
	fire(&deadline_late_work);
	CHECK(atomic_get(&record_taken) && mode == TAP_FROZEN, "the fallback takes the record");
	CHECK(strstr(screen, "5 cases") != NULL, "the record counts 5 cases");
	size_t shown_len = screen_len;

	for (unsigned i = 5; i < 12; i++)
		result(i);
	CHECK(screen_len == shown_len, "the screen keeps the record");
	CHECK(check_uart("deadline while silent") == 12, "12 result lines");
}

/* A run that ends before the deadline: its record, DONE, and no other. */
static void done_before_deadline(void)
{
	boot();
	for (unsigned i = 0; i < 4; i++)
		result(i);
	measured_arm_hz = 600000000u;
	finish_record(0);
	fire(&deadline_work);
	result(4); /* a line after it does not take a second record */
	fire(&lifetime_work);
	result(5); /* nor a closing record at the lifetime's end */
	fire(&closing_late_work);
	CHECK(count_in(uart, uart_len, "v3d_deqp DONE, all passed") == 1, "the DONE record, once");
	CHECK(count_in(uart, uart_len, "INCOMPLETE") == 0, "no INCOMPLETE record, no closing record");
	check_end_clock("done before deadline", "v3d_deqp DONE, all passed");
	CHECK(check_uart("done before deadline") == 6, "6 result lines");
	char **l;
	int n = uart_lines(&l);

	CHECK(n > 0 && strncmp(l[n - 1], "v3d_deqp: case #5 ", 18) == 0,
	      "the lines after the DONE record still go out: '%s'", n > 0 ? l[n - 1] : "");
}

/* The UART's last line is the closing record, after every case line, and
 * names the cases with a result (tools/board/{pi4,reterminal,pi5}.sh end the
 * capture on it). */
static void check_closing(const char *what, const char *why, unsigned cases)
{
	char want[256];
	char **l;
	int n = uart_lines(&l);

	snprintf(want, sizeof(want),
		 "v3d_deqp: build mock INCOMPLETE END (%s): %u cases, P %u F 0 R 0 N 0 other 0", why,
		 cases, cases);
	CHECK(n > 0 && strcmp(l[n - 1], want) == 0, "%s: the last line is '%s', got '%s'", what, want,
	      n > 0 ? l[n - 1] : "(none)");
	CHECK(count_in(uart, uart_len, "INCOMPLETE END") == 1, "%s: one closing record", what);
	CHECK(mode == TAP_CLOSED, "%s: the tap is closed", what);
	check_end_clock(what, "v3d_deqp: build mock INCOMPLETE END");
}

/* Past the deadline, dEQP ends before the lifetime: after the INCOMPLETE
 * record come the rest of the case lines, dEQP's done and summary lines,
 * then the closing record, last; the lifetime's end adds nothing. */
static void incomplete_then_deqp_ends(void)
{
	boot();
	measured_arm_hz = 600000000u;
	for (unsigned i = 0; i < 6; i++)
		result(i);
	fire(&deadline_work);
	result(6); /* the INCOMPLETE record at this line's end */
	CHECK(atomic_get(&incomplete_taken), "the INCOMPLETE record is taken");
	for (unsigned i = 7; i < 30; i++)
		result(i);
	printk("deqp: done: 30 passed, 0 failed, 0 not supported, 0 warnings, complete=1\n");
	printk("deqp: summary: 30 cases begun, 30 with a result, 0 without\n");
	finish_record(-1);
	check_closing("dEQP ends", "dEQP ended after the record", 30);
	printk("yakogl/v3d: a line after the closing record\n");
	fire(&lifetime_work);
	fire(&closing_late_work);
	check_closing("dEQP ends, then the lifetime", "dEQP ended after the record", 30);
	CHECK(check_uart("incomplete then dEQP ends") == 30, "30 result lines, each with its case line");
	const char *sum = strstr(uart, "deqp: summary: ");
	const char *end = strstr(uart, "INCOMPLETE END");

	CHECK(sum && end && sum < end, "the summary comes before the closing record");
}

/* Past the deadline, the lifetime ends first: the closing record at the
 * end of the next line, and nothing after it reaches the UART. */
static void incomplete_then_lifetime(void)
{
	boot();
	measured_arm_hz = 600000000u;
	for (unsigned i = 0; i < 4; i++)
		result(i);
	fire(&deadline_work);
	result(4);
	for (unsigned i = 5; i < 20; i++)
		result(i);
	CHECK(lifetime_work.scheduled && lifetime_work.due_ms == CONFIG_V3D_DEQP_LIFETIME_S * 1000,
	      "the lifetime's end is at LIFETIME_S");
	fire(&lifetime_work);
	CHECK(!atomic_get(&closing_taken), "the closing record waits for a line's end");
	result(20); /* its case line comes first, then the closing record */
	check_closing("lifetime", CLOSING_LIFETIME, 21);
	for (unsigned i = 21; i < 25; i++)
		result(i); /* after the closing record: not on the UART */
	finish_record(-1);
	fire(&closing_late_work);
	check_closing("lifetime, then later lines", CLOSING_LIFETIME, 21);
	CHECK(check_uart("incomplete then lifetime") == 21, "21 result lines, each with its case line");
}

/* The same with a silent run (a hung job): the work queue takes it. */
static void incomplete_then_lifetime_silent(void)
{
	boot();
	measured_arm_hz = 600000000u;
	for (unsigned i = 0; i < 3; i++)
		result(i);
	fire(&deadline_work);
	result(3);
	fire(&lifetime_work);
	CHECK(closing_late_work.scheduled && closing_late_work.due_ms == now_ms + DEADLINE_LINE_WAIT_MS,
	      "the fallback is DEADLINE_LINE_WAIT_MS after the lifetime's end");
	fire(&closing_late_work);
	check_closing("lifetime, silent", CLOSING_LIFETIME, 4);
	CHECK(check_uart("incomplete then lifetime, silent") == 4, "4 result lines");
}

static void run(const char *name, void (*scenario)(void))
{
	fflush(stdout);
	pid_t pid = fork();

	if (pid == 0) {
		scenario();
		fflush(stdout);
		_exit(0);
	}
	int st = 0;

	if (pid < 0 || waitpid(pid, &st, 0) != pid || !WIFEXITED(st) || WEXITSTATUS(st) != 0) {
		counts->checks++;
		counts->failures++;
		printf("FAIL %s: the scenario's process did not exit 0\n", name);
	}
}

int main(void)
{
	counts = mmap(NULL, sizeof(*counts), PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
	if (counts == MAP_FAILED)
		return 1;
	run("clocks at boot", clocks_at_boot);
	run("closing while the mailbox is busy", closing_while_mailbox_busy);
	run("deadline while running", deadline_while_running);
	run("deadline while silent", deadline_while_silent);
	run("done before deadline", done_before_deadline);
	run("incomplete, then dEQP ends", incomplete_then_deqp_ends);
	run("incomplete, then the lifetime", incomplete_then_lifetime);
	run("incomplete, then the lifetime, silent", incomplete_then_lifetime_silent);
	/* No count is pinned: a scenario that stops before its end fails by its
	 * process's exit (run()), and check_uart's checks are per line. */
	const int planned = counts->checks;

	printf("v3d_board_tap_mock: %d checks run (planned %d), %d failed\n", counts->checks, planned,
	       counts->failures);
	return counts->failures == 0 ? 0 : 1;
}
