/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * ramlog.h -- a console log in RAM that is read after a warm reset, for a
 * board without a serial console. Plain C over 32-bit volatile stores, so the
 * host test (tools/probes/orangepi_zero2w/noua/noua_selftest.py) compiles the
 * same file. The reader is noua_log.py beside that test.
 *
 * A zone is an array of 64-byte slots, 16 little-endian words each. Slot 0:
 *   0 RAMLOG_MAGIC, 1 RAMLOG_VERSION, 2 the run id, 3 the zone's slots, 4
 *   `head`, 5-14 zero, 15 the check word.
 * The other slots hold records, numbered from 1. Record n up to `head`, half
 * of them, is in slot n and stays; a later one is in the ring after them, slot
 * head + 1 + (n - 1 - head) % (slots - 1 - head). At the end of the zone a log
 * so loses its middle: how the run began and how it ended are kept.
 *   0 n, 1 the bytes of text held (1-52), 2-14 the text, 15 the check word.
 * The check word is the CRC-32 (IEEE) of the run id's four bytes followed by
 * the slot's first 60 bytes, so a record left by another run does not pass.
 *
 * Every character is stored when it is written, the check word last: a reset
 * at any time costs at most the character in flight. Two zones hold the same
 * records, so a record damaged in one is taken from the other.
 */
#ifndef YAKOGL_ORANGEPI_ZERO2W_RAMLOG_H
#define YAKOGL_ORANGEPI_ZERO2W_RAMLOG_H

#include <stdint.h>

#define RAMLOG_MAGIC      0x4c5a4b59u /* "YKZL" */
#define RAMLOG_VERSION    2u
#define RAMLOG_SLOT_WORDS 16u
#define RAMLOG_TEXT_WORDS 13u
#define RAMLOG_TEXT_BYTES (RAMLOG_TEXT_WORDS * 4u)
#define RAMLOG_ZONES      2u

struct ramlog {
	volatile uint32_t *zone[RAMLOG_ZONES];
	uint32_t slots;
	uint32_t head;
	uint32_t run;
	uint32_t rec[RAMLOG_SLOT_WORDS - 1u]; /* the record being filled */
};

/* Both zones emptied and their headers written. `bytes` is one zone's size. */
void ramlog_init(struct ramlog *l, volatile uint32_t *a, volatile uint32_t *b, uint32_t bytes,
		 uint32_t run);
void ramlog_putc(struct ramlog *l, uint8_t c);
/* How many more characters fit before the first record is overwritten. */
uint32_t ramlog_room(const struct ramlog *l);

#endif /* YAKOGL_ORANGEPI_ZERO2W_RAMLOG_H */
