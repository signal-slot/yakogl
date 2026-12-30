/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * What fb_pan measures, apart from the board: the grant, the holds, the reads
 * of the display block (HVS) around each pan, and the verdict. The board is
 * behind `struct pan_ops`: src/main.c gives the Pi's, test/pan_core_test.c a
 * model's. Nothing here writes a register.
 */
#ifndef PAN_CORE_H
#define PAN_CORE_H

#include <stdbool.h>
#include <stdint.h>

#define PAN_SCREENS 4u

struct pan_fb {
	uint32_t phys, pitch, size;
};

struct pan_ops {
	/* A framebuffer of w x h shown and w x virt_h in memory: 0, or a
	 * negative errno with the granted sizes in got (physical w, h, virtual
	 * w, h). */
	int (*alloc)(uint32_t w, uint32_t h, uint32_t virt_h, struct pan_fb *fb, uint32_t got[4]);
	/* `rows` rows from row y on in one colour */
	void (*fill)(uint32_t y, uint32_t rows, uint32_t w, uint32_t colour);
	int (*pan)(uint32_t y);     /* 0 when the firmware answered with row y */
	uint32_t (*rd)(uint32_t off); /* a 32-bit read of the HVS block */
	uint64_t (*now_us)(void);
	void (*wait_us)(uint32_t us);
};

/* How the scanned row can be read. */
enum pan_row {
	PAN_ROW_UNTESTED,  /* fewer than two screens, or a pan failed */
	PAN_ROW_NO,        /* no list word follows the pan */
	PAN_ROW_UNPROVED,  /* a list word follows it, but nothing says when it is scanned */
	PAN_ROW_LIST,      /* each pan makes another list the active one */
	PAN_ROW_FETCH,     /* a word the HVS writes moves through the scanned screen */
};

/* What a pan does to the one before it that no frame has shown yet. */
enum pan_later {
	PAN_LATER_UNTESTED, /* fewer than three screens, or no row to read */
	PAN_LATER_REPLACES,
	PAN_LATER_QUEUES,
	PAN_LATER_LOST,   /* the last pan is not on the screen six frames later */
	PAN_LATER_BLOCKS, /* no two pans fit in one frame: the call waits */
};

struct pan_result {
	uint32_t w, h;
	uint32_t screens; /* granted, 0: not even one */
	struct pan_fb fb;
	enum pan_row row;
	enum pan_later later;
	uint32_t channel, period_us;
	bool at_frame;         /* every pan was taken within 1/8 period of a counter step */
	uint32_t taken_max_us; /* from the call to the row being scanned */
	uint32_t call_max_us;  /* the firmware's answer */
	uint32_t failed;       /* pans the firmware did not answer with the row asked */
};

/* Run everything for one screen size, each colour held hold_ms. */
void pan_measure(const struct pan_ops *ops, uint32_t w, uint32_t h, uint32_t hold_ms, struct pan_result *r);

/* Both questions have an answer (which may be "no"). */
bool pan_answered(const struct pan_result *r);

/* The one verdict line, all sizes on it. */
void pan_verdict(const struct pan_result *r, uint32_t n);

#endif
