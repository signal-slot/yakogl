/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * sdlog: the STM32MP257F-DK's console-free result channel, image side
 * (CONFIG_YAKOGL_STM32MP2_SDLOG, off by default; plan #548, issue #1281).
 *
 * The printk RAM ring (CONFIG_YAKOGL_RAMLOG, ../common/ramlog.c) does not
 * survive the DK's warm reset: BL2 brings the DDR up again
 * (tools/probes/stm32mp257f_dk/ramlog/README.md, "Limit"). So, just before
 * the PSCI reset, mp2_reset_to_linux() (stm32mp2.c) calls mp2_sdlog_flush(),
 * which copies the ring to raw sectors of the boot microSD:
 *   CONFIG_YAKOGL_RAMLOG_SIZE bytes from CONFIG_YAKOGL_RAMLOG_ADDR, rounded
 *   up to whole 512-byte sectors (the rest of a last, partial sector is
 *   zero), starting at sector CONFIG_YAKOGL_STM32MP2_SDLOG_SECTOR.
 * The bytes are the ring exactly as it lies in RAM, header included: the
 * host reads the range back under ST's Linux and gives it to
 * tools/probes/stm32mp257f_dk/ramlog/ramlog_decode.py unchanged.
 *
 * The lines (the last of the console, and of the ring the host reads):
 *   mp2: sdlog sdmmc1 power=0x.. clkcr=0x.. sta=0x..   the state found
 *   mp2: sdlog wrote <n> sectors at <s>      the ring is on the card
 *   mp2: sdlog refused: <why>                nothing was written
 *   mp2: sdlog failed: <why>                 a write began and did not end
 * "wrote" is printed after the whole ring was written and its first sector
 * read back; the sectors that line itself changed (and the header, last) are
 * then written again, so the line is in the ring on the card. Each pass
 * writes the ring's first sector, which holds the header and its magic,
 * last: a pass that breaks off leaves the header that was on the card.
 *
 * Safety. Nothing is written unless the card's primary GPT says the range
 * is free (mp2_sdlog_gpt_header, mp2_sdlog_gpt_range below, no Zephyr in
 * them; host/sdlog_gpt_test.sh runs them on the host): the signature, the
 * header's and the entry array's CRC32, the range inside the usable LBAs and
 * so before the backup GPT's entries, and overlapping no partition. The
 * controller is SDMMC1 at 0x48220000 and no other: in ST's device tree
 * (STMicroelectronics/linux v6.6-stm32mp, 548f960c, stm32mp251.dtsi:2220,
 * stm32mp257f-dk.dts:766-800) sdmmc1 is the microSD (4-bit, card detect,
 * UHS modes) and the eMMC is sdmmc2 at 0x48230000 (non-removable, no-sd,
 * 8-bit). No address of sdmmc2 is in this file: the eMMC is never touched.
 *
 * What is reused and what is set. U-Boot has just read the image from this
 * card (the runner's one-shot: ext4load mmc, dcache off, icache off, go;
 * tools/board-stm32mp2.sh), and nothing in the image touches SDMMC1. Reused
 * as U-Boot left it, never written here:
 *   - the RCC gate and kernel clock of SDMMC1, its pins, the card's supplies
 *     (vmmc, vqmmc) and signalling voltage;
 *   - SDMMC_POWER (PWRCTRL = on; anything else is a refusal) and
 *     SDMMC_CLKCR (divider, bus width, edge, hardware flow control) except
 *     that HWFC_EN is set if it is not, as U-Boot's set_ios always does;
 *   - the card's session: it stays selected in the transfer state at the
 *     speed and width U-Boot negotiated. The block commands used here
 *     (CMD17, CMD18, CMD25, CMD12) carry no RCA, so the card is not
 *     initialised again and the RCA U-Boot assigned is not needed. A card
 *     that is not in the transfer state is a refusal (the R1 of the first
 *     read), never a re-initialisation.
 * Set here, before each command, as U-Boot's stm32_sdmmc2.c (v2023.10)
 * does: SDMMC_MASK = 0 (no interrupt; the GIC line is not enabled either),
 * the flags (SDMMC_ICR), SDMMC_DTIMER, SDMMC_DLEN, SDMMC_DCTRL, the internal
 * DMA (IDMABASE0, IDMACTRL, off again after each transfer), SDMMC_ARG and
 * SDMMC_CMD. The data path is the internal DMA in single-buffer mode, the
 * one U-Boot and Linux use on this controller: the ring is read by the
 * controller straight from DDR (it is mapped Normal non-cacheable, so its
 * bytes are in DDR), the GPT sectors land in a buffer of the image whose
 * cache lines are cleaned and invalidated around the transfer. The card is
 * taken as block addressed (a card of this size is SDHC/SDXC): the read of
 * sector 1 must give a GPT header that says it is at LBA 1.
 *
 * Every wait is polled against the system counter and bounded: a command's
 * response SDLOG_CMD_MS, a transfer or the end of busy SDLOG_DATA_MS, and
 * the whole flush SDLOG_BUDGET_MS. Interrupts are locked for the flush (the
 * lifetime timer cannot start a second one; it runs once per boot), so the
 * OP-TEE watchdog, when the image armed it, is not fed meanwhile: the
 * budget is well inside its 32 s. A hang with the bus stalled is the
 * watchdog's.
 */
#include <stddef.h>
#include <stdint.h>
#include <string.h>

/* ---- the GPT range check: no Zephyr below, up to MP2_SDLOG_GPT_ONLY ---- */

#define MP2_SDLOG_SECTOR_SIZE 512u
/* The entry array this check reads: 128 entries of 128 bytes (what every
 * common tool writes; ST's cards too), 32 sectors. A larger or other array
 * is a refusal. */
#define MP2_SDLOG_GPT_MAX_ENTRIES 128u
#define MP2_SDLOG_GPT_ENTRY_SIZE  128u

/* What the header says, for the entries' read and the range check. */
struct mp2_sdlog_gpt {
	uint64_t alternate_lba;    /* the backup header: the disk's last LBA */
	uint64_t first_usable_lba;
	uint64_t last_usable_lba;  /* the backup's entries start after it */
	uint64_t entries_lba;      /* the primary's partition entry array */
	uint32_t num_entries;
	uint32_t entry_size;
	uint32_t entries_crc32;
};

const char *mp2_sdlog_gpt_header(const uint8_t *sector, struct mp2_sdlog_gpt *g);
const char *mp2_sdlog_gpt_range(const struct mp2_sdlog_gpt *g, const uint8_t *entries,
				uint64_t first, uint64_t count, uint32_t *partition);

static uint32_t gpt_le32(const uint8_t *p)
{
	return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) |
	       ((uint32_t)p[3] << 24);
}

static uint64_t gpt_le64(const uint8_t *p)
{
	return (uint64_t)gpt_le32(p) | ((uint64_t)gpt_le32(p + 4) << 32);
}

/* CRC-32 (IEEE 802.3, reflected, as UEFI's), continued over a second part;
 * `skip` names four bytes of the first part taken as zero (the header's own
 * CRC field), or is at or beyond the length. */
static uint32_t gpt_crc32(const uint8_t *p, size_t n, size_t skip)
{
	uint32_t crc = 0xffffffffu;

	for (size_t i = 0; i < n; i++) {
		uint8_t b = (i >= skip && i < skip + 4u) ? 0u : p[i];

		crc ^= b;
		for (int k = 0; k < 8; k++) {
			crc = (crc >> 1) ^ (0xedb88320u & (0u - (crc & 1u)));
		}
	}
	return ~crc;
}

/*
 * The primary GPT header, `sector` the 512 bytes read from LBA 1. Returns
 * NULL and fills *g when it is a header this check can judge, else why not
 * (a refusal's text). UEFI 2.10, 5.3.2.
 */
const char *mp2_sdlog_gpt_header(const uint8_t *sector, struct mp2_sdlog_gpt *g)
{
	static const uint8_t sig[8] = {'E', 'F', 'I', ' ', 'P', 'A', 'R', 'T'};
	uint32_t hdr_size, entry_sectors;

	if (memcmp(sector, sig, sizeof(sig)) != 0) {
		return "no GPT signature at LBA 1";
	}
	if (gpt_le32(sector + 8) != 0x00010000u) {
		return "GPT revision is not 1.0";
	}
	hdr_size = gpt_le32(sector + 12);
	if (hdr_size < 92u || hdr_size > MP2_SDLOG_SECTOR_SIZE) {
		return "GPT header size out of range";
	}
	if (gpt_crc32(sector, hdr_size, 16) != gpt_le32(sector + 16)) {
		return "GPT header CRC32 mismatch";
	}
	if (gpt_le64(sector + 24) != 1u) {
		return "GPT header is not the primary (MyLBA is not 1)";
	}
	g->alternate_lba = gpt_le64(sector + 32);
	g->first_usable_lba = gpt_le64(sector + 40);
	g->last_usable_lba = gpt_le64(sector + 48);
	g->entries_lba = gpt_le64(sector + 72);
	g->num_entries = gpt_le32(sector + 80);
	g->entry_size = gpt_le32(sector + 84);
	g->entries_crc32 = gpt_le32(sector + 88);

	if (g->entry_size != MP2_SDLOG_GPT_ENTRY_SIZE) {
		return "GPT entry size is not 128";
	}
	if (g->num_entries == 0u || g->num_entries > MP2_SDLOG_GPT_MAX_ENTRIES) {
		return "GPT entry count is not 1..128";
	}
	entry_sectors = (g->num_entries * g->entry_size + MP2_SDLOG_SECTOR_SIZE - 1u) /
			MP2_SDLOG_SECTOR_SIZE;
	/* The primary array lies after the header and before the usable
	 * LBAs; the backup array, as long, between the last usable LBA and
	 * the backup header. */
	if (g->entries_lba < 2u || g->entries_lba + entry_sectors > g->first_usable_lba) {
		return "GPT entry array is not between the header and the first usable LBA";
	}
	if (g->first_usable_lba > g->last_usable_lba) {
		return "GPT usable range is empty";
	}
	if (g->alternate_lba <= entry_sectors ||
	    g->last_usable_lba >= g->alternate_lba - entry_sectors) {
		return "GPT usable range reaches the backup GPT";
	}
	return NULL;
}

/*
 * May the sectors first .. first + count - 1 be written? `g` is what
 * mp2_sdlog_gpt_header gave, `entries` the g->num_entries * g->entry_size
 * bytes read from g->entries_lba. Returns NULL when the entry array's CRC32
 * checks, the range lies inside the usable LBAs (so it ends before the
 * backup GPT's entries and header) and it overlaps no partition; else why
 * not. For an overlap, *partition (when not NULL) is the entry's number,
 * from 1 as Linux numbers them.
 */
const char *mp2_sdlog_gpt_range(const struct mp2_sdlog_gpt *g, const uint8_t *entries,
				uint64_t first, uint64_t count, uint32_t *partition)
{
	uint64_t last;

	if (gpt_crc32(entries, (size_t)g->num_entries * g->entry_size, SIZE_MAX) !=
	    g->entries_crc32) {
		return "GPT entry array CRC32 mismatch";
	}
	if (count == 0u || first + count < first) {
		return "range is empty or wraps";
	}
	last = first + count - 1u;
	if (first < g->first_usable_lba) {
		return "range starts before the first usable LBA";
	}
	if (last > g->last_usable_lba) {
		return "range reaches the backup GPT (ends after the last usable LBA)";
	}
	for (uint32_t i = 0; i < g->num_entries; i++) {
		const uint8_t *e = entries + (size_t)i * g->entry_size;
		static const uint8_t unused[16];
		uint64_t start, end;

		if (memcmp(e, unused, sizeof(unused)) == 0) {
			continue; /* the unused entry's type GUID */
		}
		start = gpt_le64(e + 32);
		end = gpt_le64(e + 40);
		/* An entry whose end is before its start is not trusted to
		 * say where it lies. */
		if (end < start || (first <= end && last >= start)) {
			if (partition != NULL) {
				*partition = i + 1u;
			}
			return end < start ? "a partition entry ends before it starts"
					   : "range overlaps a partition";
		}
	}
	return NULL;
}

#ifndef MP2_SDLOG_GPT_ONLY
/* ---- the image side ---- */

#include <zephyr/kernel.h>
#include <zephyr/init.h>
#include <zephyr/cache.h>
#include <zephyr/sys/printk.h>
#include <zephyr/sys/util.h>
#include <zephyr/sys/device_mmio.h>
#include <zephyr/kernel/internal/mm.h>

void mp2_sdlog_flush(void);

/* SDMMC1: ST's stm32mp251.dtsi, sdmmc1: mmc@48220000 (the microSD on the
 * DK). Not from Zephyr's device tree: the board's has no SDMMC node. */
#define SDMMC1_PHYS 0x48220000u
#define SDMMC1_SIZE 0x400u

/* Register offsets and bits as U-Boot's driver of this controller has them
 * (v2023.10, drivers/mmc/stm32_sdmmc2.c), the names too. */
#define SDMMC_POWER     0x00u
#define SDMMC_CLKCR     0x04u
#define SDMMC_ARG       0x08u
#define SDMMC_CMD       0x0cu
#define SDMMC_RESP1     0x14u
#define SDMMC_DTIMER    0x24u
#define SDMMC_DLEN      0x28u
#define SDMMC_DCTRL     0x2cu
#define SDMMC_STA       0x34u
#define SDMMC_ICR       0x38u
#define SDMMC_MASK      0x3cu
#define SDMMC_IDMACTRL  0x50u
#define SDMMC_IDMABASE0 0x58u

#define POWER_PWRCTRL_MASK 0x3u
#define POWER_PWRCTRL_ON   0x3u
#define CLKCR_HWFC_EN      BIT(17)

#define CMD_CMDTRANS   BIT(6)
#define CMD_CMDSTOP    BIT(7)
#define CMD_WAITRESP_0 BIT(8) /* a short response, its CRC checked */
#define CMD_CPSMEN     BIT(12)

#define DCTRL_DTDIR        BIT(1) /* card to host */
#define DCTRL_BLOCK_512    (9u << 4)

#define STA_CCRCFAIL  BIT(0)
#define STA_DCRCFAIL  BIT(1)
#define STA_CTIMEOUT  BIT(2)
#define STA_DTIMEOUT  BIT(3)
#define STA_TXUNDERR  BIT(4)
#define STA_RXOVERR   BIT(5)
#define STA_CMDREND   BIT(6)
#define STA_DATAEND   BIT(8)
#define STA_DPSMACT   BIT(12)
#define STA_CPSMACT   BIT(13)
#define STA_BUSYD0    BIT(20)
#define STA_BUSYD0END BIT(21)
#define STA_IDMATE    BIT(27)
#define ICR_STATIC_FLAGS (GENMASK(28, 21) | GENMASK(11, 0))
#define IDMACTRL_IDMAEN  BIT(0)

/* SD commands (Physical Layer Simplified Specification 4.7.4), all R1 or
 * R1b, none with an RCA. */
#define SD_CMD12_STOP        12u
#define SD_CMD17_READ_ONE    17u
#define SD_CMD18_READ_MANY   18u
#define SD_CMD25_WRITE_MANY  25u
/* R1: the error bits (4.10.1: 31..26, 24..19, 16, 3) and the state. */
#define R1_ERRORS       0xfdf90008u
#define R1_STATE(r)     (((r) >> 9) & 0xfu)
#define R1_STATE_TRAN   4u

#define SDLOG_CMD_MS    100u
#define SDLOG_DATA_MS   3000u
#define SDLOG_BUDGET_MS 8000u
/* Sectors per CMD25: 1 MiB, far inside SDMMC_DLEN's 25 bits. */
#define SDLOG_CHUNK     2048u

#define RING_PHYS    ((uint64_t)CONFIG_YAKOGL_RAMLOG_ADDR)
#define RING_BYTES   ((uint32_t)CONFIG_YAKOGL_RAMLOG_SIZE)
#define RING_HDR     32u /* ../common/ramlog.c: eight u32, head at +12 */
#define RING_DATA    (RING_BYTES - RING_HDR)
#define RING_FULL    (RING_BYTES / MP2_SDLOG_SECTOR_SIZE)  /* whole sectors */
#define RING_TAIL    (RING_BYTES % MP2_SDLOG_SECTOR_SIZE)  /* bytes of a last, partial one */
#define RING_SECTORS (RING_FULL + (RING_TAIL != 0u ? 1u : 0u))
#define SDLOG_FIRST  ((uint64_t)CONFIG_YAKOGL_STM32MP2_SDLOG_SECTOR)

/* The controller's DMA address and the SD command's argument are 32 bits. */
BUILD_ASSERT(RING_PHYS + RING_BYTES <= 0x100000000ull, "the ring is below 4 GiB for the IDMA");
BUILD_ASSERT(SDLOG_FIRST + RING_SECTORS <= 0x100000000ull, "the range is a 32-bit block address");
BUILD_ASSERT((RING_PHYS % MP2_SDLOG_SECTOR_SIZE) == 0u, "the ring starts on a sector's alignment");
/* s_buf is in the image, whose RAM is mapped at its physical address. */
BUILD_ASSERT((uint64_t)CONFIG_SRAM_BASE_ADDRESS + (uint64_t)CONFIG_SRAM_SIZE * 1024u <=
		     0x100000000ull,
	     "the image's RAM is below 4 GiB for the IDMA");

/* The GPT header's sector, then the entry array (33 sectors); also the
 * read-back of the ring's first sector and the zero-padded last one. */
#define BUF_SECTORS (1u + MP2_SDLOG_GPT_MAX_ENTRIES * MP2_SDLOG_GPT_ENTRY_SIZE / MP2_SDLOG_SECTOR_SIZE)
static uint8_t s_buf[BUF_SECTORS * MP2_SDLOG_SECTOR_SIZE] __aligned(64);

static mm_reg_t s_regs;                 /* SDMMC1, 0 before the init */
static const volatile uint32_t *s_ring; /* the ring's first page (its header) */
#if (CONFIG_YAKOGL_RAMLOG_SIZE % 512) != 0
static const volatile uint8_t *s_tail;  /* the page of the ring's last, partial sector */
#endif
static uint64_t s_deadline;             /* the flush's budget, in system counter cycles */
static uint32_t s_sta;                  /* SDMMC_STA of the last error, for its line */

static inline uint32_t rd(uint32_t off)
{
	return sys_read32(s_regs + off);
}

static inline void wr(uint32_t off, uint32_t v)
{
	sys_write32(v, s_regs + off);
}

static uint64_t ms_to_cycles(uint32_t ms)
{
	return (uint64_t)sys_clock_hw_cycles_per_sec() * ms / 1000u;
}

/* Poll SDMMC_STA until a bit of `mask` is set, for `ms` at most and never
 * beyond the flush's budget. Returns the status, or 0 when the time is up. */
static uint32_t wait_sta(uint32_t mask, uint32_t ms)
{
	uint64_t end = k_cycle_get_64() + ms_to_cycles(ms);

	if (end > s_deadline) {
		end = s_deadline;
	}
	for (;;) {
		uint32_t sta = rd(SDMMC_STA);

		if ((sta & mask) != 0u) {
			return sta;
		}
		if (k_cycle_get_64() >= end) {
			s_sta = sta;
			return 0u;
		}
	}
}

/*
 * One command with an R1 response (U-Boot's stm32_sdmmc2_start_cmd and
 * _end_cmd). `flags` is CMD_CMDTRANS for a data command, whose data path
 * the caller has set, or CMD_CMDSTOP; `busy` waits for the end of the
 * card's busy after the response (R1b). NULL, or what failed.
 */
static const char *command(uint32_t idx, uint32_t arg, uint32_t flags, bool busy, uint32_t *r1)
{
	uint32_t sta;

	if ((rd(SDMMC_CMD) & CMD_CPSMEN) != 0u) {
		wr(SDMMC_CMD, 0u);
	}
	if ((flags & CMD_CMDTRANS) == 0u) {
		wr(SDMMC_DCTRL, 0u);
	}
	/* The data timer runs during a transfer and during busy; the bound
	 * is this file's, on the system counter. */
	wr(SDMMC_DTIMER, ((flags & CMD_CMDTRANS) != 0u || busy) ? 0xffffffffu : 0u);
	wr(SDMMC_ICR, ICR_STATIC_FLAGS);
	wr(SDMMC_ARG, arg);
	wr(SDMMC_CMD, idx | CMD_CPSMEN | CMD_WAITRESP_0 | flags);

	sta = wait_sta(STA_CTIMEOUT | STA_CMDREND | STA_CCRCFAIL, SDLOG_CMD_MS);
	if (sta == 0u) {
		return "no end of a command";
	}
	s_sta = sta;
	if ((sta & STA_CTIMEOUT) != 0u) {
		return "the card did not answer a command";
	}
	if ((sta & STA_CCRCFAIL) != 0u) {
		return "a response's CRC failed";
	}
	*r1 = rd(SDMMC_RESP1);
	if (busy) {
		/* BUSYD0 is sampled at the end of the response and again two
		 * card clocks later: give it that time, then wait for the end
		 * of busy if the card is busy. */
		k_busy_wait(100);
		sta = rd(SDMMC_STA);
		if ((sta & STA_BUSYD0) != 0u && (sta & STA_BUSYD0END) == 0u) {
			sta = wait_sta(STA_BUSYD0END | STA_DTIMEOUT, SDLOG_DATA_MS);
			if (sta == 0u || (sta & STA_DTIMEOUT) != 0u) {
				s_sta = sta != 0u ? sta : s_sta;
				return "the card stayed busy";
			}
		}
	}
	return NULL;
}

/* Stop the card's and the controller's data path after an error, as
 * U-Boot does (CMD12 with CMDSTOP); what it answers is not judged. */
static void abort_transfer(void)
{
	uint32_t r1, keep = s_sta;

	wr(SDMMC_IDMACTRL, 0u);
	(void)command(SD_CMD12_STOP, 0u, CMD_CMDSTOP, true, &r1);
	wr(SDMMC_ICR, ICR_STATIC_FLAGS);
	s_sta = keep;
}

/*
 * Read (`rd_dir`) or write `n` sectors at `lba` through the internal DMA,
 * to or from the physical address `phys`; `cached` is the image's mapping
 * of that memory when it is cacheable (s_buf), NULL for the ring. A read
 * of one sector is CMD17, of more CMD18 and then CMD12, as U-Boot's mmc
 * core sends them. A write is always CMD25 and then CMD12, one sector too:
 * the stop's response is R1b, so the end of the card's programming is
 * waited for on DAT0 (BUSYD0END) before the next command. U-Boot asks the
 * card with CMD13 as well, which needs the RCA. NULL, or what failed.
 */
static const char *transfer(bool rd_dir, uint32_t lba, uint32_t n, uint32_t phys, void *cached)
{
	uint32_t bytes = n * MP2_SDLOG_SECTOR_SIZE;
	uint32_t idx, r1 = 0, r1_stop = 0, sta;
	const char *why;

	if (rd_dir) {
		idx = n == 1u ? SD_CMD17_READ_ONE : SD_CMD18_READ_MANY;
	} else {
		idx = SD_CMD25_WRITE_MANY;
	}
	if (cached != NULL) {
		/* Clean and invalidate before the DMA (a write's bytes reach
		 * DDR; a read finds no line to write back over it). */
		(void)sys_cache_data_flush_and_invd_range(cached, bytes);
	}
	wr(SDMMC_DLEN, bytes);
	wr(SDMMC_DCTRL, DCTRL_BLOCK_512 | (rd_dir ? DCTRL_DTDIR : 0u));
	wr(SDMMC_IDMABASE0, phys);
	wr(SDMMC_IDMACTRL, IDMACTRL_IDMAEN);

	why = command(idx, lba, CMD_CMDTRANS, false, &r1);
	if (why == NULL && (r1 & R1_ERRORS) != 0u) {
		why = "the card refused a block command (R1 error bits)";
	}
	if (why == NULL && R1_STATE(r1) != R1_STATE_TRAN) {
		why = "the card is not in the transfer state";
	}
	if (why == NULL) {
		sta = wait_sta(STA_DCRCFAIL | STA_DTIMEOUT | STA_IDMATE | STA_DATAEND |
				       (rd_dir ? STA_RXOVERR : STA_TXUNDERR),
			       SDLOG_DATA_MS);
		if (sta == 0u) {
			why = "no end of a data transfer";
		} else if ((sta & STA_DATAEND) == 0u ||
			   (sta & (STA_DCRCFAIL | STA_DTIMEOUT | STA_IDMATE | STA_RXOVERR |
				   STA_TXUNDERR)) != 0u) {
			s_sta = sta;
			why = "a data transfer failed";
		}
	}
	if (why != NULL) {
		abort_transfer();
		return why;
	}
	wr(SDMMC_ICR, ICR_STATIC_FLAGS);
	wr(SDMMC_IDMACTRL, 0u);
	if (rd_dir && cached != NULL) {
		/* Again after the DMA: nothing refilled a line meanwhile. */
		(void)sys_cache_data_invd_range(cached, bytes);
	}
	if (idx != SD_CMD17_READ_ONE) {
		why = command(SD_CMD12_STOP, 0u, 0u, true, &r1_stop);
		wr(SDMMC_ICR, ICR_STATIC_FLAGS);
		if (why == NULL && (r1_stop & R1_ERRORS) != 0u) {
			why = "the card reported an error at the stop (R1 error bits)";
		}
	}
	return why;
}

/* Write the ring's sectors s .. s + n - 1 to the card. A whole sector goes
 * from the ring's DDR itself; the last, partial one through s_buf, padded
 * with zeros. */
static const char *write_ring(uint32_t s, uint32_t n)
{
	const char *why = NULL;

	while (n != 0u && why == NULL) {
		uint32_t lba = (uint32_t)SDLOG_FIRST + s;

		if (s < RING_FULL) {
			uint32_t now = MIN(MIN(n, RING_FULL - s), SDLOG_CHUNK);

			why = transfer(false, lba, now,
				       (uint32_t)RING_PHYS + s * MP2_SDLOG_SECTOR_SIZE, NULL);
			s += now;
			n -= now;
		} else {
#if (CONFIG_YAKOGL_RAMLOG_SIZE % 512) != 0
			memset(s_buf, 0, MP2_SDLOG_SECTOR_SIZE);
			for (uint32_t i = 0; i < RING_TAIL; i++) {
				s_buf[i] = s_tail[i];
			}
			why = transfer(false, lba, 1u, (uint32_t)K_MEM_PHYS_ADDR((uintptr_t)s_buf),
				       s_buf);
#endif
			s += 1u;
			n -= 1u;
		}
	}
	return why;
}

/* A whole pass: every sector after the first, then the first (the header). */
static const char *write_pass(void)
{
	const char *why = write_ring(1u, RING_SECTORS - 1u);

	return why != NULL ? why : write_ring(0u, 1u);
}

/* The sectors that hold the ring's stream bytes h0 .. h1 - 1 (what a line
 * printed since the first pass added), then the first sector. */
static const char *write_since(uint32_t h0, uint32_t h1)
{
	uint32_t last = 0u; /* the first sector is written below */
	const char *why = NULL;

	for (uint32_t h = h0; h != h1 && why == NULL; h++) {
		uint32_t s = (RING_HDR + h % RING_DATA) / MP2_SDLOG_SECTOR_SIZE;

		if (s != last && s != 0u) {
			why = write_ring(s, 1u);
			last = s;
		}
	}
	return why != NULL ? why : write_ring(0u, 1u);
}

static uint32_t ring_head(void)
{
	return s_ring[3];
}

/* NULL when the ring may be written at its range, else the refusal. */
static const char *check_card(uint32_t *partition)
{
	struct mp2_sdlog_gpt g;
	uint32_t buf_phys = (uint32_t)K_MEM_PHYS_ADDR((uintptr_t)s_buf);
	uint32_t entry_sectors;
	const char *why;

	why = transfer(true, 1u, 1u, buf_phys, s_buf);
	if (why != NULL) {
		return why;
	}
	why = mp2_sdlog_gpt_header(s_buf, &g);
	if (why != NULL) {
		return why;
	}
	if (g.entries_lba + BUF_SECTORS > 0x100000000ull) {
		return "GPT entry array is beyond a 32-bit block address";
	}
	entry_sectors = (g.num_entries * g.entry_size + MP2_SDLOG_SECTOR_SIZE - 1u) /
			MP2_SDLOG_SECTOR_SIZE;
	why = transfer(true, (uint32_t)g.entries_lba, entry_sectors,
		       buf_phys + MP2_SDLOG_SECTOR_SIZE, s_buf + MP2_SDLOG_SECTOR_SIZE);
	if (why != NULL) {
		return why;
	}
	return mp2_sdlog_gpt_range(&g, s_buf + MP2_SDLOG_SECTOR_SIZE, SDLOG_FIRST, RING_SECTORS,
				   partition);
}

/*
 * The ring to the card, once per boot: called by mp2_reset_to_linux()
 * (stm32mp2.c) after its "PSCI SYSTEM_RESET at" line and before the SMC,
 * from a thread, the lifetime timer's interrupt or the fatal error handler.
 * Returns in every case; the caller resets.
 */
void mp2_sdlog_flush(void)
{
	static bool s_entered;
	unsigned int key = arch_irq_lock();
	uint32_t partition = 0u, power, clkcr, h0, h1;
	bool same = true;
	const char *why;

	/* Once: a fault in here comes back through the fatal error handler,
	 * and must then go on to the reset. */
	if (s_entered) {
		arch_irq_unlock(key);
		return;
	}
	s_entered = true;

	if (s_regs == 0u) {
		printk("mp2: sdlog refused: the reset came before the sdlog's init\n");
		goto out;
	}
	s_deadline = k_cycle_get_64() + ms_to_cycles(SDLOG_BUDGET_MS);
	power = rd(SDMMC_POWER);
	clkcr = rd(SDMMC_CLKCR);
	printk("mp2: sdlog sdmmc1 power=0x%x clkcr=0x%x sta=0x%x\n", power, clkcr, rd(SDMMC_STA));
	if ((power & POWER_PWRCTRL_MASK) != POWER_PWRCTRL_ON) {
		printk("mp2: sdlog refused: SDMMC1 is not powered on (not as U-Boot leaves it)\n");
		goto out;
	}
	wr(SDMMC_MASK, 0u);
	wr(SDMMC_IDMACTRL, 0u);
	if ((rd(SDMMC_CMD) & CMD_CPSMEN) != 0u) {
		wr(SDMMC_CMD, 0u);
	}
	wr(SDMMC_DCTRL, 0u);
	wr(SDMMC_ICR, ICR_STATIC_FLAGS);
	if ((rd(SDMMC_STA) & (STA_CPSMACT | STA_DPSMACT)) != 0u) {
		printk("mp2: sdlog refused: SDMMC1 is in a command or a transfer (sta=0x%x)\n",
		       rd(SDMMC_STA));
		goto out;
	}
	if ((clkcr & CLKCR_HWFC_EN) == 0u) {
		wr(SDMMC_CLKCR, clkcr | CLKCR_HWFC_EN);
	}

	why = check_card(&partition);
	if (why != NULL) {
		if (partition != 0u) {
			printk("mp2: sdlog refused: %s (partition %u, sectors %llu+%u)\n", why,
			       partition, (unsigned long long)SDLOG_FIRST, RING_SECTORS);
		} else {
			printk("mp2: sdlog refused: %s (sta=0x%x)\n", why, s_sta);
		}
		goto out;
	}

	/* The first pass, then its first sector read back: the header's
	 * magic, version and size as they lie in RAM. */
	h0 = ring_head();
	why = write_pass();
	if (why == NULL) {
		why = transfer(true, (uint32_t)SDLOG_FIRST, 1u,
			       (uint32_t)K_MEM_PHYS_ADDR((uintptr_t)s_buf), s_buf);
	}
	if (why == NULL) {
		for (uint32_t i = 0; i < 12u; i++) {
			same = same && s_buf[i] == ((const volatile uint8_t *)s_ring)[i];
		}
		if (!same) {
			why = "the first sector reads back differently";
		}
	}
	if (why != NULL) {
		printk("mp2: sdlog failed: %s (sta=0x%x)\n", why, s_sta);
		goto out;
	}
	printk("mp2: sdlog wrote %u sectors at %llu\n", RING_SECTORS,
	       (unsigned long long)SDLOG_FIRST);
	/* That line into the ring on the card: the sectors it changed, or
	 * all of them if the head moved by more than a line. */
	h1 = ring_head();
	why = (h1 - h0) <= MP2_SDLOG_SECTOR_SIZE ? write_since(h0, h1) : write_pass();
	if (why != NULL) {
		printk("mp2: sdlog failed: %s after the first pass (sta=0x%x)\n", why, s_sta);
	}
out:
	arch_irq_unlock(key);
}

/* The mappings only (no register is read or written before the flush):
 * SDMMC1's registers, and the ring's first page (and the page of its last,
 * partial sector) beside ramlog.c's own mapping, with its attributes. */
static int mp2_sdlog_init(void)
{
	mm_reg_t ring;

	device_map(&ring, CONFIG_YAKOGL_RAMLOG_ADDR, 0x1000, K_MEM_ARM_NORMAL_NC);
	s_ring = (const volatile uint32_t *)ring;
#if (CONFIG_YAKOGL_RAMLOG_SIZE % 512) != 0
	device_map(&ring, CONFIG_YAKOGL_RAMLOG_ADDR + RING_FULL * MP2_SDLOG_SECTOR_SIZE,
		   MP2_SDLOG_SECTOR_SIZE, K_MEM_ARM_NORMAL_NC);
	s_tail = (const volatile uint8_t *)ring;
#endif
	device_map(&s_regs, SDMMC1_PHYS, SDMMC1_SIZE, K_MEM_CACHE_NONE);
	return 0;
}
/* After ramlog.c's own init (PRE_KERNEL_1 90). */
SYS_INIT(mp2_sdlog_init, PRE_KERNEL_1, 91);

#endif /* MP2_SDLOG_GPT_ONLY */
