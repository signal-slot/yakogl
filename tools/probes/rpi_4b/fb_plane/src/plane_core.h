/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * What fb_plane measures, apart from the board: the SET_PLANE message, the
 * holds, the reads of the display block (HVS) around each call, the plane's
 * removal and the verdict. The board is behind `struct plane_ops`: src/main.c
 * gives the Pi's, test/plane_core_test.c a model's. Nothing here writes a
 * register.
 */
#ifndef PLANE_CORE_H
#define PLANE_CORE_H

#include <stdbool.h>
#include <stdint.h>

#define PLANE_BUFS    4u /* buffers the plane is switched between */
#define PLANE_CONSOLE PLANE_BUFS /* fill()'s name for the firmware's framebuffer */
#define PLANE_WORDS   15u /* the SET_PLANE value: 60 bytes */

struct plane_ops {
	/* Buffer `which` in one colour; the columns past the window black. */
	void (*fill)(uint32_t which, uint32_t colour);
	/* One SET_PLANE call: 0, -EIO when the firmware answered with an error
	 * or not to this tag, another negative errno when it did not answer. */
	int (*set)(const uint32_t msg[PLANE_WORDS]);
	uint32_t (*rd)(uint32_t off); /* a 32-bit read of the HVS block */
	uint64_t (*now_us)(void);
	void (*wait_us)(uint32_t us);
};

struct plane_cfg {
	uint32_t display;       /* the firmware's display ID */
	uint32_t w, h, pitch;   /* the window; the pitch in bytes */
	uint32_t x, y;          /* its place on the screen */
	uint32_t phys;          /* buffer 0; the others follow, h * pitch bytes each */
	uint32_t console_phys;  /* the firmware's framebuffer */
	uint32_t hold_ms;       /* how long each colour is held for the captures */
};

enum plane_asked {
	PLANE_UNTESTED,
	PLANE_ACCEPTED,
	PLANE_REFUSED,   /* every format answered with an error, or the tag not answered */
	PLANE_NO_ANSWER, /* the mailbox did not answer: says nothing about the call */
};

/* Is the plane read from our memory? */
enum plane_scan {
	PLANE_SCAN_NOT_SEEN, /* no active list holds the buffers' addresses */
	PLANE_SCAN_LISTED,   /* the active list does; no word the HVS moves is seen */
	PLANE_SCAN_FETCHED,  /* the HVS's own fetch address moves through each buffer */
};

/* How software can read which buffer is scanned. */
enum plane_row {
	PLANE_ROW_UNTESTED,
	PLANE_ROW_NO,       /* the pointer does not follow the calls */
	PLANE_ROW_UNPROVED, /* it does, but nothing says when it is scanned */
	PLANE_ROW_LIST,     /* each call makes another list the active one */
	PLANE_ROW_FETCH,    /* the fetch address moves into the new buffer */
};

/* When a new address is taken, against the steps of the frame counter. */
enum plane_taken {
	PLANE_TAKEN_UNKNOWN,
	PLANE_TAKEN_AT_STEP, /* every one within 1/8 period of a step */
	PLANE_TAKEN_OFF_STEP,
};

/* What a call does to the one before it that no frame has shown yet. */
enum plane_later {
	PLANE_LATER_UNTESTED,
	PLANE_LATER_REPLACES,
	PLANE_LATER_QUEUES,
	PLANE_LATER_LOST,    /* the last one is not on the screen six frames later */
	PLANE_LATER_BLOCKS,  /* no two calls fit in one frame: the call waits */
	PLANE_LATER_AT_ONCE, /* each is on the screen before the next */
};

/* The firmware's framebuffer while the plane is shown. */
enum plane_around {
	PLANE_AROUND_UNKNOWN, /* its address was in no list before the plane either */
	PLANE_AROUND_KEPT,
	PLANE_AROUND_DROPPED,
};

/* The firmware's framebuffer after the plane's removal. */
enum plane_console {
	PLANE_CONSOLE_UNKNOWN,
	PLANE_CONSOLE_BACK,    /* the plane left the list, the framebuffer is in it */
	PLANE_CONSOLE_COVERED, /* the plane is still in the list */
	PLANE_CONSOLE_LOST,    /* the plane left, the framebuffer is not in the list */
};

struct plane_result {
	enum plane_asked asked;
	uint32_t format; /* index of the format used */
	enum plane_scan scan;
	bool placed;     /* the list's entry was read: the next line is valid */
	uint32_t pitch, x, y, w, h;
	bool as_asked;   /* all five are what was asked */
	enum plane_row row;
	enum plane_taken taken;
	enum plane_later later;
	enum plane_around around;
	enum plane_console console;
	bool removed;          /* the firmware answered the removal */
	uint32_t channel;      /* valid when scan is not NOT_SEEN */
	uint32_t period_us;    /* 0: not measured */
	uint32_t taken_max_us; /* from the call's start; 0: not known */
	uint32_t calls, call_max_us;
	uint64_t call_sum_us;
	uint32_t failed; /* calls that failed after the first one was accepted */
};

/* The message that shows buffer k in format f, and the one that removes the plane. */
void plane_message(const struct plane_cfg *c, uint32_t f, uint32_t k, uint32_t msg[PLANE_WORDS]);
void plane_message_remove(const struct plane_cfg *c, uint32_t msg[PLANE_WORDS]);

/* Run everything. The plane is removed on every way out. */
void plane_measure(const struct plane_ops *ops, const struct plane_cfg *cfg, struct plane_result *r);

/* Every question has an answer (which may be "no"). */
bool plane_answered(const struct plane_result *r);

void plane_verdict(const struct plane_result *r);

#endif
