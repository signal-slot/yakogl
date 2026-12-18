/* SPDX-License-Identifier: Apache-2.0
 * SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
 *
 * What the vertex PDS generator (pvr_pds_render_vertex_program_ids_base,
 * driver/src/pvr_pds_render_gen.c) zeroes before it runs Mesa's generator,
 * and that the words do not depend on what it leaves unzeroed. Built with
 * memset renamed to count_memset, and run, by tests/pvr_vertex_pds_zero.rs.
 * Prints "zeroed=<n1>,<n2> expect=<e1>,<e2> same=1": the bytes zeroed by a
 * one-stream and a two-stream program, the bytes the fields before the
 * streams, the streams used and the two segments take, and whether the
 * words are the same with the stack below the call filled with 0x00 and
 * with 0xA5 first.
 */
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "pvr_mesa.h"
#include "pvr_pds_render_gen.h"
#include "vulkan/pds/pvr_pds.h"

#define N 64u

static size_t zeroed;

/* every memset of the generator (the build renames memset to this) */
void *count_memset(void *dst, int c, size_t n)
{
   volatile unsigned char *p = dst;

   if (c == 0)
      zeroed += n;
   for (size_t i = 0; i < n; i++)
      p[i] = (unsigned char)c;
   return dst;
}

struct prog {
   uint32_t data[N], code[N];
   struct pvr_pds_render_vertex_info info;
};

/* Leaves the stack the generator will use filled with `fill`. */
__attribute__((noinline)) static void fill_stack(unsigned char fill)
{
   volatile unsigned char junk[32768];

   for (size_t i = 0; i < sizeof(junk); i++)
      junk[i] = fill;
}

__attribute__((noinline)) static int gen(const struct pvr_pds_render_stream *st, uint32_t n,
                                         struct prog *p)
{
   for (uint32_t i = 0; i < N; i++)
      p->data[i] = p->code[i] = 0;
   return pvr_pds_render_vertex_program_ids_base(0x400, 2, st, n, 0, 5, 6, 0, p->data, p->code,
                                                 &p->info);
}

static int same(const struct prog *a, const struct prog *b)
{
   for (uint32_t i = 0; i < N; i++)
      if (a->data[i] != b->data[i] || a->code[i] != b->code[i])
         return 0;
   return a->info.data_size_dw == b->info.data_size_dw &&
          a->info.code_size_dw == b->info.code_size_dw && a->info.temps_used == b->info.temps_used;
}

int main(void)
{
   const struct pvr_pds_render_stream st[2] = {
      { .address = 0x100000, .stride = 16, .dma_size = 16, .dst_reg = 0 },
      { .address = 0x200000, .stride = 8, .dma_size = 8, .dst_reg = 4, .per_instance = 1,
        .divisor = 3 },
   };
   const size_t head = offsetof(struct pvr_pds_vertex_shader_program, streams);
   const size_t stream = sizeof(((struct pvr_pds_vertex_shader_program *)0)->streams[0]);
   struct prog clean[2], dirty[2];
   size_t z[2], e[2];
   int ok = 1;

   for (uint32_t n = 1; n <= 2; n++) {
      fill_stack(0x00);
      zeroed = 0;
      ok &= !gen(st, n, &clean[n - 1]);
      z[n - 1] = zeroed;
      e[n - 1] = head + n * stream +
                 (clean[n - 1].info.data_size_dw + clean[n - 1].info.code_size_dw) * 4u;
      fill_stack(0xA5);
      ok &= !gen(st, n, &dirty[n - 1]);
   }
   if (!ok) {
      printf("generator failed\n");
      return 1;
   }
   printf("zeroed=%zu,%zu expect=%zu,%zu same=%d\n", z[0], z[1], e[0], e[1],
          same(&clean[0], &dirty[0]) && same(&clean[1], &dirty[1]));
   return 0;
}
