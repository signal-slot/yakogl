/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2027 Signal Slot, Inc. */
/*
 * ms_wide_line -- wide lines in a 4x renderbuffer, printed as text. The
 * drawing uses the OpenGL ES 3.0 API only, so the same source runs on YakoGL
 * (main.c) and on a Linux driver (../linux/main.c). ../README.md has the
 * format of the lines and how to compare them.
 */
#ifndef MS_WIDE_LINE_H
#define MS_WIDE_LINE_H

/* What stands before every line of the probe; compare.py reads only these. */
#define MS_WIDE_LINE_TAG "mswl: "

/*
 * Draw every picture and print it. An OpenGL ES 3.0 context must be current;
 * its default framebuffer is not used. `print` gets one line at a time,
 * with MS_WIDE_LINE_TAG and without a newline. `alive`, which may be NULL, is
 * called before each picture (a watchdog). Returns the number of errors, each
 * of which was printed: 0 when every picture was drawn and read back.
 */
int ms_wide_line_run(void (*print)(const char *line), void (*alive)(void));

#endif
