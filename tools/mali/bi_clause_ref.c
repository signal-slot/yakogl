// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//
// Mesa 26.2.1's Bifrost disassembler on whole programs: the reference text
// of the clause packer's corpus (src/shaderc/online/mali/bifrost_isa/
// clause_tests.rs, layer 2). Built by tools/mali/bi_disasm_ref.sh --clauses
// with bifrost_gen_disasm.c, which Mesa's own gen_disasm.py generates from
// the vendored bifrost/ISA.xml, and Mesa's hand-written bifrost/disassemble.c
// (disassemble_bifrost, verbose: each quadword, its tag, the header, each
// tuple's register block, the constants).
//
// Input lines are "code <name> <bytes in hex>" or "#" comments. Each code
// line is written back, then Mesa's text for its bytes, each line with a tab
// in front; comments are copied.

#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "disassemble.h"

static int
hexval(char c)
{
   if (c >= '0' && c <= '9')
      return c - '0';
   if (c >= 'a' && c <= 'f')
      return c - 'a' + 10;
   return -1;
}

int
main(void)
{
   static char line[1 << 16];
   static uint8_t code[1 << 15];
   unsigned programs = 0;

   while (fgets(line, sizeof(line), stdin) != NULL) {
      size_t len = strlen(line);
      if (len == 0 || line[len - 1] != '\n') {
         fprintf(stderr, "bi_clause_ref: a line without a newline or too long\n");
         return 1;
      }
      if (line[0] == '#') {
         fputs(line, stdout);
         continue;
      }
      line[len - 1] = '\0';
      char *name = line + 5;
      char *hex = strchr(name, ' ');
      if (strncmp(line, "code ", 5) != 0 || hex == NULL) {
         fprintf(stderr, "bi_clause_ref: not a code line: %s\n", line);
         return 1;
      }
      hex++;
      size_t n = strlen(hex);
      if (n == 0 || n % 32 != 0 || n / 2 > sizeof(code)) {
         fprintf(stderr, "bi_clause_ref: not whole quadwords: %s\n", line);
         return 1;
      }
      for (size_t i = 0; i < n / 2; i++) {
         int hi = hexval(hex[2 * i]), lo = hexval(hex[2 * i + 1]);
         if (hi < 0 || lo < 0) {
            fprintf(stderr, "bi_clause_ref: not hex: %s\n", line);
            return 1;
         }
         code[i] = (uint8_t)(hi << 4 | lo);
      }
      printf("%s\n", line);
      fflush(stdout);

      char *text = NULL;
      size_t size = 0;
      FILE *fp = open_memstream(&text, &size);
      if (fp == NULL) {
         perror("bi_clause_ref: open_memstream");
         return 1;
      }
      disassemble_bifrost(fp, code, n / 2, true);
      fclose(fp);
      for (char *p = text, *e; *p != '\0'; p = e + 1) {
         e = strchr(p, '\n');
         if (e == NULL) {
            fprintf(stderr, "bi_clause_ref: text without a final newline\n");
            return 1;
         }
         printf("\t%.*s\n", (int)(e - p), p);
      }
      free(text);
      programs++;
   }
   if (programs == 0) {
      fprintf(stderr, "bi_clause_ref: no program\n");
      return 1;
   }
   return 0;
}
