/* SPDX-License-Identifier: Apache-2.0
 * SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
 *
 * The vertex-fetch PDS programs of the real generator
 * (pvr_pds_render_vertex_program_ids_base, driver/src/pvr_pds_render_gen.c)
 * for one layout and two sets of stream addresses, over a sweep: 0..16
 * streams, per-vertex and per-instance, divisors 1, 4 and 3, with and
 * without the id registers and a base instance, both SLC settings. Built
 * and run by the PowerVR back end's unit test
 * `a_patched_vertex_program_equals_a_fresh_one` (src/pvr/backend_tests.rs),
 * which patches the first program's data to the second addresses with the
 * back end's own patch and compares. One line a program:
 *
 *   n=<streams> count=<stream_addr_count> dw=<d,..> a=<addr,..> b=<addr,..>
 *   tmpl=<data words for a> fresh=<data words for b> same=<0|1>
 *
 * (on one line; numbers in hex but n, count and same). same=1: the two
 * programs have the same sizes, info and code: the addresses are in the
 * data words only.
 */
#include <inttypes.h>
#include <stdio.h>
#include <string.h>

#include "pvr_mesa.h"
#include "pvr_pds_render_gen.h"

#define DATA_DW PVR_PDS_VERTEX_MAX_DATA_DW
#define CODE_DW (PVR_PDS_VERTEX_MAX_CODE_DW + PVR_PDS_VERTEX_DIVIDE_CODE_DW * PVR_PDS_VERTEX_MAX_STREAMS)

struct prog {
   uint32_t data[DATA_DW], code[CODE_DW];
   struct pvr_pds_render_vertex_info info;
};

static int gen(const struct pvr_pds_render_stream *st, uint32_t n, uint32_t ids, int slc,
               struct prog *p)
{
   memset(p, 0, sizeof(*p));
   return pvr_pds_render_vertex_program_ids_base(
      0x1240, 8, st, n, slc, (ids & 1u) ? 64u : PVR_PDS_NO_ID_REG,
      ((ids & 1u) ? 65u : PVR_PDS_NO_ID_REG) | ((ids & 2u) ? PVR_PDS_ID_BASE_TO_STREAMS : 0u),
      (ids & 2u) ? 5u : 0u, p->data, p->code, &p->info);
}

static void words(const char *key, const uint32_t *w, uint32_t n)
{
   printf(" %s=", key);
   for (uint32_t i = 0; i < n; i++)
      printf(i ? ",%" PRIx32 : "%" PRIx32, w[i]);
}

int main(void)
{
   const uint32_t divisors[] = { 0, 1, 4, 3 };
   static struct prog pa, pb;

   for (uint32_t n = 0; n <= PVR_PDS_VERTEX_MAX_STREAMS; n++) {
      for (uint32_t form = 0; form < 4; form++) {
         for (uint32_t ids = 0; ids < 4; ids++) {
            for (int slc = 0; slc < 2; slc++) {
               struct pvr_pds_render_stream sa[PVR_PDS_VERTEX_MAX_STREAMS];
               struct pvr_pds_render_stream sb[PVR_PDS_VERTEX_MAX_STREAMS];

               memset(sa, 0, sizeof(sa));
               for (uint32_t i = 0; i < n; i++) {
                  sa[i].address = 0x8000010000ull + i * 0x1230u;
                  sa[i].stride = 4u + 4u * (i % 5u);
                  sa[i].dma_size = 4u + 4u * (i % 4u);
                  sa[i].dst_reg = i * 4u;
                  sa[i].per_instance = form != 0 && (i & 1u);
                  sa[i].divisor = divisors[form];
               }
               memcpy(sb, sa, sizeof(sb));
               for (uint32_t i = 0; i < n; i++)
                  sb[i].address = 0x9a12345000ull + i * 0x100004u + (form << 20);
               if (gen(sa, n, ids, slc, &pa) || gen(sb, n, ids, slc, &pb))
                  continue;
               printf("n=%" PRIu32 " count=%" PRIu32, n, pa.info.stream_addr_count);
               printf(" dw=");
               for (uint32_t i = 0; i < n; i++)
                  printf(i ? ",%x" : "%x", pa.info.stream_addr_dw[i]);
               printf(" a=");
               for (uint32_t i = 0; i < n; i++)
                  printf(i ? ",%" PRIx64 : "%" PRIx64, sa[i].address);
               printf(" b=");
               for (uint32_t i = 0; i < n; i++)
                  printf(i ? ",%" PRIx64 : "%" PRIx64, sb[i].address);
               words("tmpl", pa.data, pa.info.data_size_dw);
               words("fresh", pb.data, pb.info.data_size_dw);
               printf(" same=%d\n",
                      !memcmp(&pa.info, &pb.info, sizeof(pa.info)) &&
                         !memcmp(pa.code, pb.code, pa.info.code_size_dw * 4u));
            }
         }
      }
   }
   return 0;
}
