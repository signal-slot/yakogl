/* SPDX-License-Identifier: Apache-2.0
 * SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
 *
 * The common-store DMA PDS programs of the real generator
 * (pvr_pds_render_dma_program, driver/src/pvr_pds_render_gen.c) for one
 * shape and two sets of addresses, over a sweep: 1..8 kicks, and at each
 * kick every dword count of the control word's 12-bit size field (what a
 * draw may ask: descriptors, uniform prefixes, control words, address
 * pairs). Built and run by the PowerVR back end's unit test
 * `a_patched_dma_program_equals_a_fresh_one` (src/pvr/backend_tests.rs),
 * as tests/pvr_vertex_pds_patch.c is by its own. One line a program:
 *
 *   count=<addr_count> dw=<d,..> dwords=<n,..> dest=<o,..> a=<addr,..>
 *   b=<addr,..> tmpl=<data words for a> fresh=<data words for b> same=<0|1>
 *
 * (on one line; numbers in hex but count and same). same=1: the two
 * programs have the same sizes, info and code: the addresses are in the
 * data words only.
 */
#include <inttypes.h>
#include <stdio.h>
#include <string.h>

#include "pvr_mesa.h"
#include "pvr_pds_render_gen.h"

#define MAX_DWORDS 0xfffu

struct prog {
   uint32_t data[3 * PVR_PDS_DMA_MAX_KICKS], code[PVR_PDS_DMA_MAX_KICKS + 1];
   struct pvr_pds_render_dma_info info;
};

static void words(const char *key, const uint32_t *w, uint32_t n)
{
   printf(" %s=", key);
   for (uint32_t i = 0; i < n; i++)
      printf(i ? ",%" PRIx32 : "%" PRIx32, w[i]);
}

int main(void)
{
   for (uint32_t n = 1; n <= PVR_PDS_DMA_MAX_KICKS; n++) {
      for (uint32_t d = 0; d < MAX_DWORDS; d++) {
         struct pvr_pds_dma_kick a[PVR_PDS_DMA_MAX_KICKS], b[PVR_PDS_DMA_MAX_KICKS];
         struct prog pa, pb;

         memset(a, 0, sizeof(a));
         memset(&pa, 0, sizeof(pa));
         memset(&pb, 0, sizeof(pb));
         for (uint32_t k = 0; k < n; k++) {
            a[k].address = 0x8000010000ull + k * 0x1230u;
            a[k].dwords = (d + k * 511u) % MAX_DWORDS + 1u;
            a[k].dest_offset = (d + k * 37u) % 512u;
         }
         memcpy(b, a, sizeof(b));
         for (uint32_t k = 0; k < n; k++)
            b[k].address = 0x9a12345000ull + k * 0x100004u + ((uint64_t)d << 8);
         if (pvr_pds_render_dma_program(a, n, 0, pa.data, pa.code, &pa.info) ||
             pvr_pds_render_dma_program(b, n, 0, pb.data, pb.code, &pb.info))
            return 1;
         printf("count=%" PRIu32 " dw=", pa.info.addr_count);
         for (uint32_t k = 0; k < n; k++)
            printf(k ? ",%x" : "%x", pa.info.addr_dw[k]);
         printf(" dwords=");
         for (uint32_t k = 0; k < n; k++)
            printf(k ? ",%" PRIx32 : "%" PRIx32, a[k].dwords);
         printf(" dest=");
         for (uint32_t k = 0; k < n; k++)
            printf(k ? ",%" PRIx32 : "%" PRIx32, a[k].dest_offset);
         printf(" a=");
         for (uint32_t k = 0; k < n; k++)
            printf(k ? ",%" PRIx64 : "%" PRIx64, a[k].address);
         printf(" b=");
         for (uint32_t k = 0; k < n; k++)
            printf(k ? ",%" PRIx64 : "%" PRIx64, b[k].address);
         words("tmpl", pa.data, pa.info.data_size_dw);
         words("fresh", pb.data, pb.info.data_size_dw);
         printf(" same=%d\n", !memcmp(&pa.info, &pb.info, sizeof(pa.info)) &&
                                 !memcmp(pa.code, pb.code, sizeof(pa.code)));
      }
   }
   return 0;
}
