/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2027 Signal Slot, Inc. */
/*
 * Where a command-buffer commit's fields are in the arguments of galcore's
 * ioctl: numbers only, for a 64-bit process. README.md says which files they
 * were read from and how to read them again for another version.
 */
#ifndef GALCORE_LAYOUT_H
#define GALCORE_LAYOUT_H

/* The galcore version the numbers hold for. */
#define GC_MAJOR 6
#define GC_MINOR 4
#define GC_PATCH 11
#define GC_BUILD 1190909

/* The one ioctl request that carries an interface block. Its argument is four
 * 64-bit words: input address, input size, output address, output size. */
#define GC_REQUEST 30000ul
#define GC_ARG_IN 0
#define GC_ARG_IN_SIZE 1
#define GC_ARG_WORDS 4

/* The interface block. */
#define GC_IFACE_SIZE 384
#define GC_IFACE_COMMAND 0
#define GC_IFACE_DEVICE 8
#define GC_IFACE_STATUS 16
#define GC_IFACE_ENGINE 20
#define GC_IFACE_BODY 40
#define GC_COMMAND_VERSION 1
#define GC_COMMAND_COMMIT 18

/* A version reply's body: four 32-bit words, major, minor, patch, build. */

/* A commit's body starts with its first sub-commit; the others are a linked
 * list of user addresses. */
#define GC_SUB_SIZE 128
#define GC_SUB_CORE 0
#define GC_SUB_PIECE 32
#define GC_SUB_NEXT 112

/* A sub-commit holds its first piece of command buffer; the others are a
 * linked list of user addresses too. */
#define GC_PIECE_SIZE 80
#define GC_PIECE_GPU 16
#define GC_PIECE_CPU 24
#define GC_PIECE_START 32
#define GC_PIECE_BYTES 36
#define GC_PIECE_HEAD 40
#define GC_PIECE_TAIL 44
#define GC_PIECE_PATCHES 48
#define GC_PIECE_ENTRY_PIPE 60
#define GC_PIECE_EXIT_PIPE 64
#define GC_PIECE_NEXT 72

#endif
