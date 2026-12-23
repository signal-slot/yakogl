/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * vi95_record.h -- a probe's console lines, kept where the board's Linux can
 * read them after the PSCI reset (the verdict record;
 * imx95_lvds_ids/README.md, "Read-back without the console"). Plain C, no
 * Zephyr: vi95_probe.c maps the area and calls it on the board,
 * vi95_record_selftest.sh compiles it on the host and checks vi95_record.py
 * against what it writes.
 *
 * Where: the last 64 KiB of the M7's 16 MiB reserve at 0x80000000. Toradex's
 * Linux device tree (imx95-verdin.dtsi, m7_reserved) marks the reserve
 * no-map, so its Linux neither uses it nor counts it as System RAM, and
 * /dev/mem may map it under CONFIG_STRICT_DEVMEM; the M7 is not started by
 * the System Manager (LM1 skip=1) nor by Linux (no auto-boot), so nothing
 * else writes it. The System Manager's configuration gives the A55's
 * non-secure world DATA access to 0x80000000-0x87FFFFFF; U-Boot's DRAM
 * starts at 0x90000000. The end of the reserve, not its start: DDR
 * training on the next boot writes its patterns at the start of DRAM.
 *
 * Layout, 32-bit little-endian words at VI95_REC_PHYS:
 *   w0 magic VI95_REC_MAGIC ("VI95"), written last at the start
 *   w1 version (bits 15:0) | flags (bits 31:16): VI95_REC_ENDED,
 *      VI95_REC_DROPPED, VI95_REC_CUT
 *   w2 text length in bytes
 *   w3 lines in the text
 *   w4 stamp: the caller's counter when the record was started (tells this
 *      run's record from an earlier one with the same lines)
 *   w5 CRC-32 (IEEE 802.3, as zlib's crc32) of the text
 *   w6 CRC-32 of the bytes of w0..w5
 *   w7 0
 *   +32: the text, the lines as the console printed them, each with its
 *   '\n'; a line that does not fit whole is dropped (VI95_REC_DROPPED).
 * Every append writes the text first, then w2, w3, w5 and w6: a record cut
 * by a reset between two of those writes fails w6's check.
 */
#ifndef VI95_RECORD_H
#define VI95_RECORD_H

#include <stddef.h>
#include <stdint.h>

#define VI95_REC_PHYS    0x80ff0000u
#define VI95_REC_SIZE    0x10000u
#define VI95_REC_MAGIC   0x35394956u /* "VI95" */
#define VI95_REC_VERSION 1u
#define VI95_REC_HEADER  32u
/* flags (w1 bits 31:16) */
#define VI95_REC_ENDED   0x1u /* vi95_probe_end was reached: the PSCI reset followed */
#define VI95_REC_DROPPED 0x2u /* a line did not fit and is not in the text */
#define VI95_REC_CUT     0x4u /* a line was longer than the writer's buffer: its start is kept */

struct vi95_rec {
	volatile uint32_t *w; /* the area, VI95_REC_SIZE bytes */
	uint32_t len;         /* text bytes */
	uint32_t lines;
	uint32_t flags;
	uint32_t stamp;
	uint32_t crc;  /* CRC-32 state of the text (pre-inverted) */
	uint32_t tail; /* the text's last, partial word */
};

/* Start a record in `area` (VI95_REC_SIZE bytes, word aligned): an empty
 * text, `stamp` in w4. */
void vi95_rec_init(struct vi95_rec *r, volatile uint32_t *area, uint32_t stamp);

/* Append one line of `n` bytes (its '\n' included), or drop it whole when
 * it does not fit. */
void vi95_rec_append(struct vi95_rec *r, const char *line, size_t n);

/* Mark the record as ended (the probe reached its reset). */
void vi95_rec_end(struct vi95_rec *r);

#endif /* VI95_RECORD_H */
