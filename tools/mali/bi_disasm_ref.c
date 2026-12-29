// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//
// Mesa 26.2.1's Bifrost disassembler on single instruction words: the
// reference text for src/shaderc/online/mali/bifrost_isa/tests.rs. Built by
// tools/mali/bi_disasm_ref.sh with bifrost_gen_disasm.c, which Mesa's own
// gen_disasm.py generates from the vendored bifrost/ISA.xml, and Mesa's
// hand-written bifrost/disassemble.c (dump_src, the destinations).
//
// Input lines are "fma xxxxxx" or "add xxxxx" (the unit and the
// instruction word in hex) or "#" comments. Each instruction line is written
// back followed by a tab and Mesa's text for it (bi_disasm_fma or
// bi_disasm_add, without its leading four spaces); comments are copied.
//
// Mesa prints sources and destinations from the tuple's register block, not
// from the word; one fixed block stands for every word here, so that each
// 3-bit source selector prints a text of its own:
//   0 r1, 1 r2, 2 r3, 3 #0 (FMA) or t (ADD), 4 u5.w0, 5 u5.w1, 6 t0, 7 t1;
// the next tuple's block writes no register, so the destination is t0
// (FMA) or t1 (ADD); the staging register is r10.

#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "bi_disasm.h"
#include "bifrost.h"

int
main(void)
{
   char line[256];
   char text[1024];
   unsigned words = 0;

   struct bifrost_regs srcs = {0};
   srcs.reg0 = 1;
   srcs.reg1 = 2;
   srcs.reg2 = 3;
   srcs.reg3 = 4;
   srcs.ctrl = 1;
   srcs.fau_idx = 0x80 | 5;

   /* ctrl 11 with reg2 == reg3 reads as BIFROST_IDLE (27): no write. */
   struct bifrost_regs next = {0};
   next.ctrl = 11;
   next.reg0 = 0;
   next.reg1 = 0;
   next.reg2 = 7;
   next.reg3 = 7;

   struct bi_constants consts;
   memset(&consts, 0, sizeof(consts));

   while (fgets(line, sizeof(line), stdin) != NULL) {
      size_t len = strlen(line);
      if (len == 0 || line[len - 1] != '\n') {
         fprintf(stderr, "bi_disasm_ref: a line without a newline or too long\n");
         return 1;
      }
      if (line[0] == '#') {
         fputs(line, stdout);
         continue;
      }
      line[len - 1] = '\0';
      bool fma;
      if (strncmp(line, "fma ", 4) == 0)
         fma = true;
      else if (strncmp(line, "add ", 4) == 0)
         fma = false;
      else {
         fprintf(stderr, "bi_disasm_ref: not an instruction line: %s\n", line);
         return 1;
      }
      char *end;
      unsigned long w = strtoul(line + 4, &end, 16);
      if (end == line + 4 || *end != '\0' || w >= (fma ? (1ul << 23) : (1ul << 20))) {
         fprintf(stderr, "bi_disasm_ref: not a %s word: %s\n", fma ? "23-bit" : "20-bit", line);
         return 1;
      }

      FILE *fp = fmemopen(text, sizeof(text), "w");
      if (fp == NULL) {
         perror("bi_disasm_ref: fmemopen");
         return 1;
      }
      if (fma)
         bi_disasm_fma(fp, (unsigned)w, &srcs, &next, 10, 0, &consts, false);
      else
         bi_disasm_add(fp, (unsigned)w, &srcs, &next, 10, 0, &consts, false);
      if (fclose(fp) != 0) {
         fprintf(stderr, "bi_disasm_ref: the text of %s does not fit\n", line);
         return 1;
      }
      size_t tl = strlen(text);
      if (tl < 5 || strncmp(text, "    ", 4) != 0 || text[tl - 1] != '\n') {
         fprintf(stderr, "bi_disasm_ref: unexpected text for %s: %s\n", line, text);
         return 1;
      }
      text[tl - 1] = '\0';
      printf("%s\t%s\n", line, text + 4);
      words++;
   }
   if (words == 0) {
      fprintf(stderr, "bi_disasm_ref: no word\n");
      return 1;
   }
   return 0;
}
