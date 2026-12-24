// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//
// pf_decode: Mesa 26.2.1's pandecode over a frame the panfrost runner built
// on the host (`pf_tri --dump <file>`), so the frame can be compared with
// the trace Mesa's own driver leaves for the same program on the drm-shim
// (tri_ref.sh). Built and linked inside a drm_shim_ref.sh tree by
// tri_ref.sh; nothing of it ships.
//
//     PANDECODE_DUMP_FILE=stderr pf_decode <dump file> 2> <trace>
//
// pandecode writes where PANDECODE_DUMP_FILE says (Mesa 26.2.1
// src/panfrost/genxml/decode_common.c:236-247: "stderr", else a file
// named after it); tri_ref.sh takes stderr. pf_decode's own complaints
// start with "pf_decode:".
//
// The dump (src/frame.rs `dump`, all integers little-endian):
//   "PFDUMP01", u64 gpu_id, u32 region count, u32 chain count,
//   u64 head per chain, then per region: u64 GPU address, u64 size,
//   32 bytes of NUL-padded name, the region's bytes.
//
// What it calls, Mesa 26.2.1 src/panfrost/lib/wrap.h:33-49:
// pandecode_create_context, pandecode_inject_mmap per region and
// pandecode_jc per chain head, in the order the runner submits them; the
// shader callback is the Bifrost arm of pan_disassemble, the one the gallium
// driver sets (src/gallium/drivers/panfrost/pan_device.c:89).

#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "lib/wrap.h"

/* src/panfrost/compiler/bifrost/bifrost/disassemble.h:16. */
void disassemble_bifrost(FILE *fp, const void *code, size_t size, bool verbose);

/* pan_disassemble's arch 6-8 arm (src/panfrost/compiler/pan_compiler.c:
 * 343-352) without the compiler it links: this tool decodes arch 7 only. */
static void
disassemble(FILE *fp, const void *code, size_t size, uint64_t gpu_id,
            bool verbose)
{
   (void)gpu_id;
   disassemble_bifrost(fp, code, size, verbose);
}

static void
die(const char *what)
{
   fprintf(stderr, "pf_decode: %s\n", what);
   exit(2);
}

static uint64_t
le(const unsigned char *p, int n)
{
   uint64_t v = 0;
   for (int i = n - 1; i >= 0; i--)
      v = v << 8 | p[i];
   return v;
}

int
main(int argc, char **argv)
{
   if (argc != 2)
      die("usage: pf_decode <dump file>");
   FILE *f = fopen(argv[1], "rb");
   if (!f)
      die("cannot open the dump");
   if (fseek(f, 0, SEEK_END) || ftell(f) < 24)
      die("the dump is too short");
   long n = ftell(f);
   rewind(f);
   unsigned char *b = malloc(n);
   if (!b || fread(b, 1, n, f) != (size_t)n)
      die("cannot read the dump");
   fclose(f);
   if (memcmp(b, "PFDUMP01", 8))
      die("not a PFDUMP01 file");
   uint64_t gpu_id = le(b + 8, 8);
   uint32_t regions = le(b + 16, 4), chains = le(b + 20, 4);
   size_t at = 24;
   if (at + 8 * (size_t)chains > (size_t)n)
      die("truncated chain heads");
   uint64_t *heads = calloc(chains ? chains : 1, sizeof(uint64_t));
   for (uint32_t i = 0; i < chains; i++, at += 8)
      heads[i] = le(b + at, 8);

   struct pandecode_context *ctx = pandecode_create_context(false);
   pandecode_set_disassemble(ctx, disassemble);
   for (uint32_t r = 0; r < regions; r++) {
      if (at + 48 > (size_t)n)
         die("truncated region header");
      uint64_t va = le(b + at, 8), size = le(b + at + 8, 8);
      char name[33];
      memcpy(name, b + at + 16, 32);
      name[32] = 0;
      at += 48;
      if (size > (uint64_t)n - at || size > UINT32_MAX)
         die("truncated region");
      pandecode_inject_mmap(ctx, va, b + at, (unsigned)size, name);
      at += size;
   }
   for (uint32_t i = 0; i < chains; i++)
      pandecode_jc(ctx, heads[i], gpu_id);
   pandecode_destroy_context(ctx);
   return 0;
}
