/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2027 Signal Slot, Inc. */
/*
 * Where the fields of a command-buffer commit, and of the calls that give a
 * buffer its addresses, are in the arguments of galcore's ioctl: numbers only, for a 64-bit process. README.md says which files they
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
#define GC_ARG_OUT 2
#define GC_ARG_OUT_SIZE 3
#define GC_ARG_WORDS 4

/* The interface block. */
#define GC_IFACE_SIZE 384
#define GC_IFACE_COMMAND 0
#define GC_IFACE_HARDWARE 4
#define GC_IFACE_DEVICE 8
#define GC_IFACE_STATUS 16
#define GC_IFACE_ENGINE 20
#define GC_IFACE_BODY 40
#define GC_COMMAND_VERSION 1
#define GC_COMMAND_COMMIT 18
#define GC_COMMAND_ALLOCATE 6
#define GC_COMMAND_WRAP 7
#define GC_COMMAND_RELEASE 8
#define GC_COMMAND_LOCK 9
#define GC_COMMAND_UNLOCK 10

/* Fields of the calls about a buffer, from the interface block's start. A
 * buffer is a 32-bit handle; its size comes back from the call that makes it. */
#define GC_ALLOCATE_BYTES 40
#define GC_ALLOCATE_NODE 76
#define GC_WRAP_NODE 84
#define GC_WRAP_BYTES 88
#define GC_RELEASE_NODE 40
/* A lock's two parts are asked for by bits, in one call or in two: the GPU
 * address (ADDRESS), the CPU mapping (MEMORY). An unlock has two bits too. */
#define GC_LOCK_NODE 40
#define GC_LOCK_ADDRESS 48
#define GC_LOCK_MEMORY 56
#define GC_LOCK_OP 80
#define GC_OP_LOCK 1
#define GC_OP_MAP 2
#define GC_UNLOCK_NODE 40
#define GC_UNLOCK_OP 68
#define GC_OP_UNLOCK 4
#define GC_OP_UNMAP 8

/* A version reply's body: four 32-bit words, major, minor, patch, build. */

/* A commit's body starts with its first sub-commit; the others are a linked
 * list of user addresses. */
#define GC_SUB_SIZE 128
#define GC_SUB_CORE 0
#define GC_SUB_CONTEXT 16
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
