/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* The RAM log's writer (ramlog.h has the format). */
#include "ramlog.h"

static uint32_t crc_word(uint32_t crc, uint32_t w)
{
	crc ^= w;
	for (int i = 0; i < 32; i++) {
		crc = (crc >> 1) ^ (0xedb88320u & (0u - (crc & 1u)));
	}
	return crc;
}

static uint32_t check_word(uint32_t run, const uint32_t *rec)
{
	uint32_t crc = crc_word(0xffffffffu, run);

	for (uint32_t i = 0; i < RAMLOG_SLOT_WORDS - 1u; i++) {
		crc = crc_word(crc, rec[i]);
	}
	return ~crc;
}

void ramlog_init(struct ramlog *l, volatile uint32_t *a, volatile uint32_t *b, uint32_t bytes,
		 uint32_t run)
{
	l->zone[0] = a;
	l->zone[1] = b;
	l->slots = bytes / (RAMLOG_SLOT_WORDS * 4u);
	l->head = (l->slots - 1u) / 2u;
	l->run = run;
	for (uint32_t i = 0; i < RAMLOG_SLOT_WORDS - 1u; i++) {
		l->rec[i] = 0u;
	}
	l->rec[0] = RAMLOG_MAGIC;
	l->rec[1] = RAMLOG_VERSION;
	l->rec[2] = run;
	l->rec[3] = l->slots;
	l->rec[4] = l->head;
	for (uint32_t z = 0; z < RAMLOG_ZONES; z++) {
		for (uint32_t i = 0; i < l->slots * RAMLOG_SLOT_WORDS; i++) {
			l->zone[z][i] = 0u;
		}
		for (uint32_t i = 0; i < RAMLOG_SLOT_WORDS - 1u; i++) {
			l->zone[z][i] = l->rec[i];
		}
		l->zone[z][RAMLOG_SLOT_WORDS - 1u] = check_word(run, l->rec);
	}
	for (uint32_t i = 0; i < RAMLOG_SLOT_WORDS - 1u; i++) {
		l->rec[i] = 0u;
	}
}

void ramlog_putc(struct ramlog *l, uint8_t c)
{
	uint32_t slot, len, crc;

	if (l->rec[0] == 0u || l->rec[1] == RAMLOG_TEXT_BYTES) {
		l->rec[0]++;
		l->rec[1] = 0u;
		for (uint32_t i = 0; i < RAMLOG_TEXT_WORDS; i++) {
			l->rec[2u + i] = 0u;
		}
	}
	len = l->rec[1]++;
	l->rec[2u + len / 4u] |= (uint32_t)c << (8u * (len % 4u));
	crc = check_word(l->run, l->rec);
	slot = l->rec[0];
	if (slot > l->head) {
		slot = l->head + 1u + (slot - 1u - l->head) % (l->slots - 1u - l->head);
	}
	for (uint32_t z = 0; z < RAMLOG_ZONES; z++) {
		volatile uint32_t *s = l->zone[z] + slot * RAMLOG_SLOT_WORDS;

		if (len == 0u) {
			for (uint32_t i = 0; i < RAMLOG_SLOT_WORDS - 1u; i++) {
				s[i] = l->rec[i];
			}
		} else {
			s[2u + len / 4u] = l->rec[2u + len / 4u];
			s[1] = l->rec[1];
		}
		s[RAMLOG_SLOT_WORDS - 1u] = crc;
	}
}

uint32_t ramlog_room(const struct ramlog *l)
{
	const uint32_t records = l->slots - 1u;

	if (l->rec[0] == 0u) {
		return records * RAMLOG_TEXT_BYTES;
	}
	return l->rec[0] > records
		       ? 0u
		       : (records - l->rec[0] + 1u) * RAMLOG_TEXT_BYTES - l->rec[1];
}
