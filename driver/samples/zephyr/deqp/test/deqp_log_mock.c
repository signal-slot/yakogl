/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * deqp_log_mock: the dEQP image's QPA handling (../src/deqp_log.c, included
 * unchanged) on the host. It writes a test log in the form dEQP's XML writer
 * gives it into the stream the image hands dEQP, and prints on stdout what
 * the image would printk: the console a run without dEQP's own stdout has
 * (the STM32MP257F-DK's SD card runs). tools/cts/deqp-log-message-selftest.sh
 * builds it, checks that console and reads it into a record.
 */
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

static int (*log_put)(char, FILE *);

static FILE *mock_fdevopen(int (*put)(char, FILE *))
{
	log_put = put;
	return stdout;
}
#define fdevopen(put, get, flush) ((void)(flush), mock_fdevopen(put))

#include "../src/deqp_log.c"

void printk(const char *fmt, ...)
{
	va_list ap;

	va_start(ap, fmt);
	vprintf(fmt, ap);
	va_end(ap);
}

FILE *__real_fopen(const char *path, const char *mode)
{
	return fopen(path, mode);
}

static void log_text(const char *s)
{
	while (*s) {
		log_put(*s++, NULL);
	}
}

/* one case; result is what follows '<Result StatusCode="' */
static void log_case(const char *name, const char *result)
{
	log_text("\n#beginTestCaseResult dEQP-GLES2.mock.");
	log_text(name);
	log_text("\n<TestCaseResult Version=\"0.3.4\" CasePath=\"mock\">\n");
	log_text(" <Text>text of the log, not of the result</Text>\n");
	log_text(" <Result StatusCode=\"");
	log_text(result);
	log_text("\n</TestCaseResult>\n#endTestCaseResult\n");
}

int main(void)
{
	static char longer[1400];

	__wrap_fopen("deqp.qpa", "w");
	log_case("pass", "Pass\">Pass</Result>");
	log_case("warning", "QualityWarning\">Low-quality result</Result>");
	log_case("fail", "Fail\">a &lt; b &amp;&amp; &quot;c&quot; isn&apos;t &gt; 0</Result>");
	log_case("empty", "NotSupported\"></Result>");
	log_case("none", "NotSupported\" />");
	log_case("lines", "InternalError\">first line\nsecond line\n</Result>");
	/* past the line buffer, and past the message's room */
	strcpy(longer, "Fail\">");
	memset(longer + 6, 'x', 1200);
	strcpy(longer + 1206, "</Result>");
	log_case("long", longer);
	log_case("after", "Pass\">Pass</Result>");
	deqp_log_summary();
	return 0;
}
