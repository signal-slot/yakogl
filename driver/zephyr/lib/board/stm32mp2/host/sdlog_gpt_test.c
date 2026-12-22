/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * sdlog_gpt_test: the GPT range check of ../sdlog_mp2.c
 * (mp2_sdlog_gpt_header, mp2_sdlog_gpt_range), compiled from that file with
 * MP2_SDLOG_GPT_ONLY (nothing of Zephyr), on synthetic primary GPTs.
 *
 * The model card is laid out as the DK's boot card was measured (plan #548,
 * item dk-blind-facts): partitions up to sector 10065886, unpartitioned
 * sectors 10065887 to 124735454, then the backup GPT's entries and header.
 * The CRC32 the model writes is this file's own table-free implementation
 * and is first checked against the known value of "123456789".
 *
 * Checked:
 *   - the default range (CONFIG_YAKOGL_STM32MP2_SDLOG_SECTOR 10485760, a
 *     64 KiB and a 1 MiB ring) is accepted, and so are the first and the
 *     last free sectors;
 *   - an overlap with a partition is refused, with the partition's number:
 *     the range's start in it, its end in it, a range around it, one sector
 *     on its last or first sector; a partition added over the range later;
 *   - the backup GPT: a range that ends one sector after the last usable
 *     LBA, one on the backup header, one beyond the disk; a header whose
 *     usable range reaches the backup's entries;
 *   - a bad CRC: a header byte changed, the header CRC field changed, an
 *     entry byte changed (an unused entry's too), the entry CRC field
 *     changed without the header's CRC being made again and with it;
 *   - the other refusals: no signature, another revision, a header size out
 *     of range, the backup header given as the primary (MyLBA), an entry
 *     size or count this check does not read, an entry array that is not
 *     before the usable sectors, a range before the first usable LBA, an
 *     empty and a wrapping range, an entry that ends before it starts.
 *
 * Build and run: sdlog_gpt_test.sh beside this file (its header declares the
 * gate row). Prints "stm32mp2_sdlog_gpt: N checks, 0 failed" and exits 0
 * when no check failed.
 */
#include <stdio.h>
#include <stdlib.h>

#define MP2_SDLOG_GPT_ONLY 1
#include "../sdlog_mp2.c"

#define DISK_SECTORS 124735488ull
#define ENTRIES      128u
#define ENTRY_SIZE   128u
#define ENTRY_BYTES  (ENTRIES * ENTRY_SIZE)
#define FIRST_USABLE 34ull
#define LAST_USABLE  (DISK_SECTORS - 34ull)
#define FREE_FIRST   10065887ull
#define SDLOG_SECTOR 10485760ull

static int s_checks, s_failed;

static void check(int ok, const char *what)
{
	s_checks++;
	if (!ok) {
		s_failed++;
		printf("FAIL: %s\n", what);
	}
}

static void put32(uint8_t *p, uint32_t v)
{
	for (int i = 0; i < 4; i++) {
		p[i] = (uint8_t)(v >> (8 * i));
	}
}

static void put64(uint8_t *p, uint64_t v)
{
	for (int i = 0; i < 8; i++) {
		p[i] = (uint8_t)(v >> (8 * i));
	}
}

/* The test's own CRC-32, bit by bit from the polynomial's unreflected form. */
static uint32_t crc32_ref(const uint8_t *p, size_t n)
{
	uint32_t crc = 0xffffffffu;

	for (size_t i = 0; i < n; i++) {
		for (int k = 0; k < 8; k++) {
			uint32_t bit = ((p[i] >> k) ^ crc) & 1u;

			crc >>= 1;
			if (bit) {
				crc ^= 0xedb88320u;
			}
		}
	}
	return crc ^ 0xffffffffu;
}

struct card {
	uint8_t hdr[512];
	uint8_t ent[ENTRY_BYTES];
};

static void set_part(struct card *c, unsigned int n, uint64_t start, uint64_t end)
{
	uint8_t *e = c->ent + (size_t)(n - 1u) * ENTRY_SIZE;

	memset(e, 0, ENTRY_SIZE);
	memset(e, 0xa0 + (int)n, 16);      /* a type GUID, not the unused one */
	memset(e + 16, 0x10 + (int)n, 16); /* its own GUID */
	put64(e + 32, start);
	put64(e + 40, end);
}

/* The header's CRC of the entries and its own, made again. */
static void seal(struct card *c)
{
	uint32_t hdr_size = gpt_le32(c->hdr + 12);

	put32(c->hdr + 88, crc32_ref(c->ent, gpt_le32(c->hdr + 80) * (size_t)gpt_le32(c->hdr + 84)));
	put32(c->hdr + 16, 0);
	put32(c->hdr + 16, crc32_ref(c->hdr, hdr_size));
}

static void seal_header_only(struct card *c)
{
	put32(c->hdr + 16, 0);
	put32(c->hdr + 16, crc32_ref(c->hdr, gpt_le32(c->hdr + 12)));
}

/* The DK's card: eleven partitions (fsbla1 .. userfs), contiguous from
 * sector 34 to 10065886; the sizes are the model's, the end is measured. */
static void make_card(struct card *c)
{
	static const uint64_t ends[] = {545, 1057, 2081, 3105, 11297, 19489, 20513,
					151585, 184353, 8572961, FREE_FIRST - 1u};
	uint64_t start = FIRST_USABLE;

	memset(c, 0, sizeof(*c));
	memcpy(c->hdr, "EFI PART", 8);
	put32(c->hdr + 8, 0x00010000u);
	put32(c->hdr + 12, 92);
	put64(c->hdr + 24, 1);
	put64(c->hdr + 32, DISK_SECTORS - 1u);
	put64(c->hdr + 40, FIRST_USABLE);
	put64(c->hdr + 48, LAST_USABLE);
	memset(c->hdr + 56, 0x5a, 16); /* the disk's GUID */
	put64(c->hdr + 72, 2);
	put32(c->hdr + 80, ENTRIES);
	put32(c->hdr + 84, ENTRY_SIZE);
	for (unsigned int i = 0; i < sizeof(ends) / sizeof(ends[0]); i++) {
		set_part(c, i + 1u, start, ends[i]);
		start = ends[i] + 1u;
	}
	seal(c);
}

/* Both steps, as the image runs them: the refusal's text, or NULL. */
static const char *judge(const struct card *c, uint64_t first, uint64_t count, uint32_t *part)
{
	struct mp2_sdlog_gpt g;
	const char *why = mp2_sdlog_gpt_header(c->hdr, &g);

	if (part != NULL) {
		*part = 0;
	}
	return why != NULL ? why : mp2_sdlog_gpt_range(&g, c->ent, first, count, part);
}

static int refused(const struct card *c, uint64_t first, uint64_t count, const char *with)
{
	const char *why = judge(c, first, count, NULL);

	if (why == NULL || strstr(why, with) == NULL) {
		printf("  wanted a refusal with \"%s\", got %s\n", with, why ? why : "acceptance");
		return 0;
	}
	return 1;
}

static int overlaps(const struct card *c, uint64_t first, uint64_t count, uint32_t want)
{
	uint32_t part;
	const char *why = judge(c, first, count, &part);

	if (why == NULL || strstr(why, "overlaps a partition") == NULL || part != want) {
		printf("  wanted an overlap with partition %u, got %s (partition %u)\n", want,
		       why ? why : "acceptance", part);
		return 0;
	}
	return 1;
}

int main(void)
{
	struct card good, c;
	struct mp2_sdlog_gpt g;

	check(crc32_ref((const uint8_t *)"123456789", 9) == 0xcbf43926u,
	      "the test's CRC-32 of \"123456789\" is cbf43926");
	check(gpt_crc32((const uint8_t *)"123456789", 9, SIZE_MAX) == 0xcbf43926u,
	      "the check's CRC-32 of \"123456789\" is cbf43926");

	make_card(&good);
	check(mp2_sdlog_gpt_header(good.hdr, &g) == NULL && g.alternate_lba == DISK_SECTORS - 1u &&
		      g.first_usable_lba == FIRST_USABLE && g.last_usable_lba == LAST_USABLE &&
		      g.entries_lba == 2 && g.num_entries == ENTRIES && g.entry_size == ENTRY_SIZE,
	      "the header's fields are read");

	/* Accepted. */
	check(judge(&good, SDLOG_SECTOR, 128, NULL) == NULL, "the default range, a 64 KiB ring");
	check(judge(&good, SDLOG_SECTOR, 2048, NULL) == NULL, "the default range, a 1 MiB ring");
	check(judge(&good, FREE_FIRST, 1, NULL) == NULL, "the first free sector");
	check(judge(&good, LAST_USABLE, 1, NULL) == NULL, "the last usable sector");
	check(judge(&good, FREE_FIRST, LAST_USABLE - FREE_FIRST + 1u, NULL) == NULL,
	      "the whole free range");

	/* Overlap with a partition. */
	check(overlaps(&good, FREE_FIRST - 1u, 128, 11), "the range starts on userfs's last sector");
	check(overlaps(&good, FREE_FIRST - 1u, 1, 11), "one sector, userfs's last");
	check(overlaps(&good, 8572962, 1, 11), "one sector, userfs's first");
	check(overlaps(&good, 151586, 128, 9), "the range inside vendorfs");
	check(overlaps(&good, 151500, 128, 8), "the range's end in a partition, its start in the one before");
	c = good;
	set_part(&c, 12, SDLOG_SECTOR + 127u, SDLOG_SECTOR + 4095u);
	seal(&c);
	check(overlaps(&c, SDLOG_SECTOR, 128, 12), "a partition that starts on the range's last sector");
	check(judge(&c, SDLOG_SECTOR, 127, NULL) == NULL, "the range ends one sector before it");
	c = good;
	set_part(&c, 40, SDLOG_SECTOR + 16u, SDLOG_SECTOR + 31u);
	seal(&c);
	check(overlaps(&c, SDLOG_SECTOR, 128, 40), "a partition inside the range, a late entry");
	c = good;
	set_part(&c, 12, SDLOG_SECTOR - 4096u, SDLOG_SECTOR);
	seal(&c);
	check(overlaps(&c, SDLOG_SECTOR, 128, 12), "a partition that ends on the range's first sector");
	check(judge(&c, SDLOG_SECTOR + 1u, 128, NULL) == NULL, "the range starts one sector after it");
	c = good;
	set_part(&c, 12, SDLOG_SECTOR + 8u, SDLOG_SECTOR + 7u);
	seal(&c);
	check(refused(&c, SDLOG_SECTOR, 128, "ends before it starts"), "an entry that ends before it starts");

	/* The backup GPT. */
	check(refused(&good, LAST_USABLE, 2, "backup GPT"), "the range ends on the backup's first entry sector");
	check(refused(&good, LAST_USABLE + 1u, 1, "backup GPT"), "one sector of the backup's entries");
	check(refused(&good, DISK_SECTORS - 1u, 1, "backup GPT"), "the backup header's sector");
	check(refused(&good, LAST_USABLE - 127u, 129, "backup GPT"), "a ring whose last sector is the backup's");
	check(judge(&good, LAST_USABLE - 127u, 128, NULL) == NULL, "a ring that ends on the last usable sector");
	check(refused(&good, DISK_SECTORS, 128, "backup GPT"), "a range beyond the disk");
	c = good;
	put64(c.hdr + 48, DISK_SECTORS - 33u); /* last usable = the backup's first entry sector */
	seal(&c);
	check(refused(&c, SDLOG_SECTOR, 128, "usable range reaches the backup GPT"),
	      "a header whose usable range reaches the backup's entries");
	c = good;
	put64(c.hdr + 32, 16); /* a backup header inside the entries' sectors */
	seal(&c);
	check(refused(&c, SDLOG_SECTOR, 128, "backup GPT"), "a header whose backup is before its usable range");

	/* A bad CRC. */
	c = good;
	c.hdr[56] ^= 1; /* the disk GUID */
	check(refused(&c, SDLOG_SECTOR, 128, "header CRC32"), "a header byte changed");
	c = good;
	c.hdr[48] ^= 0x10; /* last usable LBA, not sealed again */
	check(refused(&c, SDLOG_SECTOR, 128, "header CRC32"), "the last usable LBA changed");
	c = good;
	c.hdr[16] ^= 0x80;
	check(refused(&c, SDLOG_SECTOR, 128, "header CRC32"), "the header's CRC field changed");
	c = good;
	c.ent[10 * ENTRY_SIZE + 40] ^= 1; /* userfs's end */
	check(refused(&c, SDLOG_SECTOR, 128, "entry array CRC32"), "an entry byte changed");
	c = good;
	c.ent[100 * ENTRY_SIZE + 70] ^= 0x40; /* an unused entry's name */
	check(refused(&c, SDLOG_SECTOR, 128, "entry array CRC32"), "an unused entry's byte changed");
	c = good;
	c.hdr[88] ^= 1;
	check(refused(&c, SDLOG_SECTOR, 128, "header CRC32"), "the entry CRC field changed");
	seal_header_only(&c);
	check(refused(&c, SDLOG_SECTOR, 128, "entry array CRC32"),
	      "the entry CRC field changed and the header's CRC made again");
	c = good;
	set_part(&c, 12, SDLOG_SECTOR, SDLOG_SECTOR + 127u); /* not sealed: the CRC says so first */
	check(refused(&c, SDLOG_SECTOR, 128, "entry array CRC32"), "a partition added without the CRCs");

	/* The other refusals. */
	c = good;
	c.hdr[0] = 'X';
	check(refused(&c, SDLOG_SECTOR, 128, "no GPT signature"), "no signature");
	memset(&c, 0, sizeof(c));
	check(refused(&c, SDLOG_SECTOR, 128, "no GPT signature"), "a zeroed sector");
	memset(&c, 0xff, sizeof(c));
	check(refused(&c, SDLOG_SECTOR, 128, "no GPT signature"), "an erased sector");
	c = good;
	put32(c.hdr + 8, 0x00020000u);
	seal(&c);
	check(refused(&c, SDLOG_SECTOR, 128, "revision"), "another revision");
	c = good;
	put32(c.hdr + 12, 91);
	check(refused(&c, SDLOG_SECTOR, 128, "header size"), "a header size below 92");
	put32(c.hdr + 12, 513);
	check(refused(&c, SDLOG_SECTOR, 128, "header size"), "a header size above the sector");
	put32(c.hdr + 12, 0xffffffffu);
	check(refused(&c, SDLOG_SECTOR, 128, "header size"), "a header size of 4 GiB");
	c = good;
	put32(c.hdr + 12, 512);
	seal(&c);
	check(judge(&c, SDLOG_SECTOR, 128, NULL) == NULL, "a header size of the whole sector");
	c = good;
	put64(c.hdr + 24, DISK_SECTORS - 1u); /* the backup header's MyLBA */
	put64(c.hdr + 32, 1);
	seal(&c);
	check(refused(&c, SDLOG_SECTOR, 128, "not the primary"), "the backup header given as the primary");
	c = good;
	put32(c.hdr + 84, 256);
	seal_header_only(&c);
	check(refused(&c, SDLOG_SECTOR, 128, "entry size"), "an entry size of 256");
	c = good;
	put32(c.hdr + 80, 0);
	seal_header_only(&c);
	check(refused(&c, SDLOG_SECTOR, 128, "entry count"), "no entries");
	put32(c.hdr + 80, 129);
	seal_header_only(&c);
	check(refused(&c, SDLOG_SECTOR, 128, "entry count"), "more entries than the check reads");
	put32(c.hdr + 80, 0xffffffffu);
	seal_header_only(&c);
	check(refused(&c, SDLOG_SECTOR, 128, "entry count"), "an entry count of 4 G");
	c = good;
	put64(c.hdr + 72, 1);
	seal(&c);
	check(refused(&c, SDLOG_SECTOR, 128, "entry array is not between"), "an entry array on the header");
	c = good;
	put64(c.hdr + 72, 3);
	seal(&c);
	check(refused(&c, SDLOG_SECTOR, 128, "entry array is not between"),
	      "an entry array that runs into the usable sectors");
	c = good;
	put64(c.hdr + 40, LAST_USABLE + 1u);
	seal(&c);
	check(refused(&c, SDLOG_SECTOR, 128, "usable range is empty"), "first usable after last usable");
	check(refused(&good, FIRST_USABLE - 1u, 1, "before the first usable"), "a range on the primary's entries");
	check(refused(&good, 0, 128, "before the first usable"), "a range at sector 0");
	check(refused(&good, 1, 1, "before the first usable"), "the primary header's sector");
	check(refused(&good, SDLOG_SECTOR, 0, "empty or wraps"), "an empty range");
	check(refused(&good, UINT64_MAX - 3u, 128, "empty or wraps"), "a range that wraps");
	check(refused(&good, SDLOG_SECTOR, UINT64_MAX, "empty or wraps"), "a range of 2^64 - 1 sectors");
	check(refused(&good, SDLOG_SECTOR, UINT64_MAX - SDLOG_SECTOR, "backup GPT"),
	      "a range up to sector 2^64 - 2");

	/* A card with 4 entries only (one sector of entries). */
	c = good;
	put32(c.hdr + 80, 4);
	seal(&c);
	check(judge(&c, SDLOG_SECTOR, 128, NULL) == NULL, "four entries: the free range");
	check(overlaps(&c, 2000, 128, 3), "four entries: an overlap");

	printf("stm32mp2_sdlog_gpt: %d checks, %d failed\n", s_checks, s_failed);
	return s_failed == 0 ? EXIT_SUCCESS : EXIT_FAILURE;
}
