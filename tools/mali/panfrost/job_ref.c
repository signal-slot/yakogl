/* SPDX-License-Identifier: Apache-2.0
 * SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
 *
 * job_ref: Mesa's own packer for the job-manager descriptors that
 * tools/mali/panfrost/src/job.rs hand-packs, as the reference its host test
 * compares with. It packs each case with v7_pack.h (Mesa 26.2.1's
 * gen_pack.py on its v7.xml) and prints one line per case:
 *
 *     case <id> <bytes in hex>
 *
 * The case values are the same as the Rust tests'. job_ref.sh builds and
 * runs it; nothing here is product code.
 */

#include <stdio.h>
#include <string.h>

#include "v7_pack.h"

static void print_case(const char *id, const void *packed, size_t n)
{
   const unsigned char *b = packed;

   printf("case %s ", id);
   for (size_t i = 0; i < n; i++)
      printf("%02x", b[i]);
   printf("\n");
}

static void write_value(const char *id, unsigned index, unsigned dep1, unsigned dep2, uint64_t next,
                        uint64_t address, uint64_t value)
{
   struct mali_write_value_job_packed job;

   memset(&job, 0, sizeof(job));
   pan_section_pack(&job, WRITE_VALUE_JOB, HEADER, h) {
      h.type = MALI_JOB_TYPE_WRITE_VALUE;
      h.index = index;
      h.dependency_1 = dep1;
      h.dependency_2 = dep2;
      h.next = next;
   }
   pan_section_pack(&job, WRITE_VALUE_JOB, PAYLOAD, p) {
      p.address = address;
      p.type = MALI_WRITE_VALUE_TYPE_IMMEDIATE_64;
      p.immediate_value = value;
   }
   print_case(id, &job, MALI_WRITE_VALUE_JOB_LENGTH);
}

int main(void)
{
   write_value("wv", 1, 0, 0, 0, 0x0000000102345640ull, 0x59414b4f474c0731ull);
   write_value("wv_chain", 2, 1, 0x1234, 0x000000abcdef0040ull, 0x00000000fedcba98ull, 0x0123456789abcdefull);

   struct mali_job_header_packed hdr;
   pan_pack(&hdr, JOB_HEADER, h) {
      h.type = MALI_JOB_TYPE_WRITE_VALUE;
      h.barrier = true;
      h.index = 0xbeef;
      h.dependency_1 = 3;
      h.dependency_2 = 4;
      h.next = 0x00007fff00001000ull;
   }
   print_case("hdr", &hdr, MALI_JOB_HEADER_LENGTH);
   return 0;
}
