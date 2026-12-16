/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * usc_prefetch_check.c - host check of the room a PowerVR OSAL leaves after
 * a USC program for the instruction prefetch (src/osal/osal_internal.h,
 * osal_pvr_usc_span). The USC reads up to 32 bytes past a program's last
 * instruction. On the AM62P a 4088-byte fragment program at the top of the
 * USC bump ended 8 bytes before an unmapped page, and every first fragment
 * job reset the GPU ("HWR dm=3 BIF read VA=0xe00003f000 USC", 2026-12-16).
 *
 * baremetal.c is linked in unchanged. Its bump allocator places blocks the
 * way zephyr.c's pool and linux.c's fake VA do: page-rounded, one after the
 * other. So a block's mapped size and the next block's address tell how
 * much mapped memory follows a program. The carveout is a host array and
 * mmu_map only records its arguments.
 *
 *   cc -std=c11 -O1 -Wall -Wextra -Werror -Iinclude -Isrc/osal \
 *      -DYAKOGL_OSAL_BAREMETAL tools/osal/usc_prefetch_check.c \
 *      src/osal/baremetal.c -o build/osal-check/usc_prefetch_check \
 *      && build/osal-check/usc_prefetch_check
 *
 * The shapes:
 * 1. osal_pvr_usc_span: the USC heap grows a request by 32 bytes; any other
 *    heap keeps it; a size within 32 bytes of SIZE_MAX is refused, not
 *    wrapped.
 * 2. Through gpu_alloc on the USC heap: the 4088-byte program of the AM62P
 *    fault gets two pages, and the next program starts after both, so the
 *    32 bytes after its end are its own and mapped. 4064 bytes (the last 32
 *    bytes of the page are the tail) stay one page; 4065 bytes take two.
 *    The recorded size is the mapped one, which is what gpu_free gives back.
 * 3. The general heap: 4088 bytes stay one page (no tail on data).
 * 4. A USC request of SIZE_MAX - 31 is refused.
 */
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "gles_osal_baremetal.h"
#include "osal_internal.h"

#define PLANNED 19

static int checks, failures;

static void check(bool ok, const char *what)
{
	checks++;
	if (!ok) {
		failures++;
		printf("usc_prefetch_check: FAIL %s\n", what);
	}
}

/* baremetal.c's osal_baremetal_register() calls this; nothing here uses it. */
void osal_set_ops(const struct osal_ops *ops)
{
	(void)ops;
}

/* ---- the fake board ---------------------------------------------------- */
static uint32_t regs[64];
static _Alignas(4096) uint8_t carveout[64 * 1024];
#define CARVEOUT_PHYS 0x80000000ull
#define GENERAL_HEAP  0x8000000000ull
#define PAGE          4096u

static size_t map_size;

static int fake_boot(uintptr_t r)
{
	(void)r;
	return 0;
}
static void fake_mmu_map(uint64_t va, uint64_t phys, size_t size, uint64_t l0flags)
{
	(void)va;
	(void)phys;
	(void)l0flags;
	map_size = size;
}
static void fake_cache(void *p, size_t n)
{
	(void)p;
	(void)n;
}

/* 1. the span itself (6 checks) */
static void span(void)
{
	size_t n = 4088;

	check(osal_pvr_usc_span(OSAL_PVR_USC_HEAP_BASE, &n) && n == 4088 + 32,
	      "the USC heap grows a request by OSAL_PVR_USC_PREFETCH_BYTES");
	check(OSAL_PVR_USC_PREFETCH_BYTES == 32, "the tail is Mesa's ROGUE_MAX_INSTR_BYTES (32)");
	n = 4088;
	check(osal_pvr_usc_span(GENERAL_HEAP, &n) && n == 4088, "the general heap keeps a request as it is");
	n = SIZE_MAX - 31;
	check(!osal_pvr_usc_span(OSAL_PVR_USC_HEAP_BASE, &n), "SIZE_MAX - 31 on the USC heap is refused");
	check(n == SIZE_MAX - 31, "a refused span leaves the size as it was");
	n = SIZE_MAX - 32;
	check(osal_pvr_usc_span(OSAL_PVR_USC_HEAP_BASE, &n) && n == SIZE_MAX,
	      "SIZE_MAX - 32 is the largest request that grows");
}

/* gpu_alloc `size` on `heap`; the block, and the size mmu_map was given */
static int alloc(uint64_t heap, size_t size, struct osal_gpu_mem *m, size_t *mapped)
{
	int rc;

	map_size = 0;
	memset(m, 0, sizeof(*m));
	rc = osal_baremetal_ops.gpu_alloc(heap, size, 0, m);
	*mapped = map_size;
	return rc;
}

int main(void)
{
	const struct osal_bm_board board = {
		.reg_base = (uintptr_t)regs,
		.carveout_phys = CARVEOUT_PHYS,
		.carveout_cpu = carveout,
		.carveout_size = sizeof(carveout),
		.render_pool_off = 0,
		.boot = fake_boot,
		.mmu_map = fake_mmu_map,
		.cache_clean = fake_cache,
		.cache_invalidate = fake_cache,
	};
	struct osal_gpu_mem a, b;
	size_t mapped, mapped_b;
	int rc;

	span();

	if (osal_bm_board_config(&board) != 0 || osal_baremetal_ops.init(NULL) != 0) {
		printf("usc_prefetch_check: FAIL the fake board does not come up\n");
		return 1;
	}

	/* 2. the USC heap (10 checks) */
	rc = alloc(OSAL_PVR_USC_HEAP_BASE, 4088, &a, &mapped);
	check(rc == 0, "a 4088-byte USC program is allocated");
	check(mapped == 2 * PAGE, "a 4088-byte USC program maps two pages (its code and the 32-byte tail)");
	check(a.size == 2 * PAGE, "the recorded size is the mapped one, so the free gives both pages back");
	rc = alloc(OSAL_PVR_USC_HEAP_BASE, 64, &b, &mapped_b);
	check(rc == 0, "the next USC program is allocated");
	check(b.gpu >= a.gpu + 4088 + 32, "the next program starts after the first one's 32-byte tail");
	rc = alloc(OSAL_PVR_USC_HEAP_BASE, PAGE - 32, &a, &mapped);
	check(rc == 0 && mapped == PAGE, "4064 bytes stay one page: the page's last 32 bytes are the tail");
	rc = alloc(OSAL_PVR_USC_HEAP_BASE, PAGE - 31, &a, &mapped);
	check(rc == 0 && mapped == 2 * PAGE, "4065 bytes take two pages");
	check(a.size >= (PAGE - 31) + 32, "the 4065-byte program's block covers its tail");
	rc = alloc(OSAL_PVR_USC_HEAP_BASE, PAGE, &a, &mapped);
	check(rc == 0 && mapped == 2 * PAGE, "a full page of code takes a second page for its tail");
	check(a.gpu % PAGE == 0, "a USC block still starts on a page");

	/* 3. data keeps its size (2 checks) */
	rc = alloc(GENERAL_HEAP, 4088, &a, &mapped);
	check(rc == 0 && mapped == PAGE, "4088 bytes on the general heap stay one page");
	check(a.size == PAGE, "and record one page");

	/* 4. no wrap (1 check) */
	rc = alloc(OSAL_PVR_USC_HEAP_BASE, SIZE_MAX - 31, &a, &mapped);
	check(rc != 0 && mapped == 0, "a USC request of SIZE_MAX - 31 is refused, nothing mapped");

	osal_baremetal_ops.shutdown();
	printf("usc_prefetch_check: %d checks run (planned %d), %d failed\n", checks, PLANNED, failures);
	return failures == 0 && checks == PLANNED ? 0 : 1;
}
