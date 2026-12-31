/* SPDX-License-Identifier: Apache-2.0
 * SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
 *
 * The three state blocks of the real builders (driver/src/pvr_vdm_ppp_gen.c)
 * that carry a PDS data segment offset, each built for one offset and for
 * another: the PPP block (with and without its viewport, its back-face pair
 * and its depth-bias/scissor word, which move the offset's word), the VDM's
 * PDS state and its VDM state. Built and run by the PowerVR back end's unit
 * test `a_patched_state_block_equals_a_fresh_one` (src/pvr/backend_tests.rs),
 * as tests/pvr_dma_pds_patch.c is by its own. One line a pair, in hex:
 *
 *   <ppp|pds|vdm> <dw> <mask> <offset> <words,..> <words for offset,..>
 */
#include <inttypes.h>
#include <stdio.h>
#include <string.h>

#include "pvr_vdm_ppp_gen.h"

#define FROM 0x5a5a5a50u /* the offset the kept words were built for */

static void words(const uint32_t *w, int32_t n)
{
   for (int32_t i = 0; i < n; i++)
      printf(i ? ",%" PRIx32 : " %" PRIx32, w[i]);
}

static int line(const char *block, const struct pvr_offset_word *at, uint32_t to,
                const uint32_t *a, int32_t na, const uint32_t *b, int32_t nb)
{
   if (na <= 0 || na != nb)
      return 1;
   printf("%s %" PRIx32 " %" PRIx32 " %" PRIx32, block, at->dw, at->mask, to);
   words(a, na);
   words(b, nb);
   printf("\n");
   return 0;
}

static int pair(uint32_t to)
{
   uint32_t a[PVR_PPP_BLOCK_MAX_DWORDS], b[PVR_PPP_BLOCK_MAX_DWORDS], n;
   struct pvr_offset_word at = { 0, 0 };
   int32_t na, nb;
   int bad = 0;

   for (unsigned form = 0; form < 8; form++) {
      struct pvr_ppp_frag_inputs in = {
         .pixel_program_code_offset = 0x2000,
         .texture_program_code_offset = 0x2040,
         .texture_program_data_offset = FROM,
         .texture_program_data_size_bytes = 48,
         .texture_program_temps = 1,
         .shared_reg_count = 20,
         .passtype = PVR_PPP_PASSTYPE_TRANSLUCENT,
         .varying_program_code_offset = 0x2080,
         .data_word = &at,
      };
      const struct pvr_ppp_state st = {
         .depth_cmp = PVR_TA_CMPMODE_LESS_OR_EQUAL,
         .stencil_cmp = PVR_TA_CMPMODE_ALWAYS,
         .viewport_enable = form & 1u,
         .viewport = { 1, 2, 3, 4, 5, 6 },
         .two_sided = (form >> 1) & 1u,
         .scissor_enable = (form >> 2) & 1u,
         .scissor_index = 7,
         .vtxsize = 8,
         .f32_npc = 4,
         .usc_varyingsize = 1,
         .pds_varyingsize = 1,
      };

      na = pvr_ppp_build_block(&in, &st, a, &n, NULL);
      in.texture_program_data_offset = to;
      in.data_word = NULL;
      nb = pvr_ppp_build_block(&in, &st, b, &n, NULL);
      bad |= line("ppp", &at, to, a, na, b, nb);
   }
   {
      struct pvr_vdm_pds_state ps = {
         .pds_data_offset = FROM,
         .pds_code_offset = 0x200,
         .pds_data_size_bytes = 48,
         .pds_temps = 1,
         .usc_common_size_bytes = 64,
         .data_word = &at,
      };

      na = pvr_vdm_emit_pds_state(a, &ps, NULL);
      ps.pds_data_offset = to;
      ps.data_word = NULL;
      nb = pvr_vdm_emit_pds_state(b, &ps, NULL);
      bad |= line("pds", &at, to, a, na, b, nb);
   }
   {
      struct pvr_vdm_vs_state vs = {
         .vs_pds_data_offset = FROM,
         .vs_pds_code_offset = 0x300,
         .vs_pds_data_size_bytes = 64,
         .vs_pds_temps = 2,
         .vs_output_size_bytes = 32,
         .vs_input_size_bytes = 16,
         .flatshade_control = 2,
         .data_word = &at,
      };

      na = pvr_vdm_emit_vdm_state(a, &vs, NULL);
      vs.vs_pds_data_offset = to;
      vs.data_word = NULL;
      nb = pvr_vdm_emit_vdm_state(b, &vs, NULL);
      bad |= line("vdm", &at, to, a, na, b, nb);
   }
   return bad;
}

int main(void)
{
   int bad = pair(0) | pair(0xfffffff0u);

   for (unsigned bit = 4; bit < 32; bit++)
      bad |= pair(1u << bit) | pair(0xfffffff0u ^ 1u << bit);
   return bad;
}
