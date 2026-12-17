<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Buffer storage: 512 records in the share group, the rest on the heap

A share group's buffer records are kept in two places. The first
`MAX_BUFFERS` (512) are `GlObjects::buffers`, as the C view (`struct
gl_objects`, `buffers[GL_MAX_BUFFERS]`) has them. The slots past them, up to
`buffer_table::MAX_BUFFER_NAMES` (16384), have records in heap chunks owned
by the share group. A client with a few hundred buffers uses no more memory
than before. A vector map that keeps thousands of small buffers takes heap
memory as its names need it. Code: `src/gl/buffer_table.rs`. It is the
scheme of the vertex arrays (`docs/notes/vertex-array-storage.md`), moved
from the context to the share group, because buffers are shared objects
(ES 3.0 2.6.1).

## Why

Mapbox Streets v12 (issue #29184, 1024x600, Tokyo) holds 1252 buffers after
its first load and 6457 after four more camera positions: a vertex and an
index buffer per bucket per tile, most under 1 KiB, and the tile cache keeps
the buffers of tiles that left the screen. With a fixed table of 512,
glGenBuffers answered GL_OUT_OF_MEMORY on the first load and tiles went
missing.

## The name limit

16384, the power of two above twice the measured 6457. The count was still
growing when it was measured, so the margin follows the vertex arrays'
(4096 for the 1255 of the same session). The limit is a table size, not a
memory budget: it sizes only the chunk directory and the used bitmap, about
4 KiB per share group in `.bss`. The budget is the platform heap.

## Names and the heap

- Slots `1 .. 511` are `GlObjects::buffers[slot]`; slot 0 is never a buffer.
- Slot `512 + i` is record `i % 64` of chunk `i / 64`. A chunk is one
  `util::calloc` block of 64 records (6.5 KiB). All-zero is a free record.
- A bitmap per group mirrors `GlBuffer::used` for the heap slots, so
  glGenBuffers finds the lowest free name, and the group's teardown finds the
  live buffers, without reading every record. Only `buffer_table::create`,
  `free` and `move_record` change `used`, so the mirror holds.
- Every read or write of a record goes through `buffer_table::record` (used
  or free) or `buffer_table::live` (in use); `GlContext::buffer`,
  `buffer_ref` and `buffer_record` call them. The draw path keys them by
  the group, as it does `context::objects(group)`.
- Chunks are kept until the group is reset: its last holder goes
  (`group_release_with` frees the storage of every live buffer, then the
  chunks), or the slot is taken by a new group (`gl_group_alloc`).
- 6457 buffers take 93 chunks, about 605 KiB of heap for their records
  (104 bytes each on a 64-bit target).
- A far name (`gl/names.rs`) and a moved orphan (`buffer::move_orphan`)
  borrow only a free slot whose record exists (`free_at_hand`): the top of
  `GlObjects::buffers` while no chunk is taken. They never take a chunk of
  their own.
- The transform feedback orphans (`tf.rs`) are a bitmap over all 16384
  slots, 2 KiB per context.

## The full pool

When every slot below `MAX_BUFFER_NAMES` is in use, or the heap refuses the
next chunk, glGenBuffers writes 0 for each name it could not make and raises
GL_OUT_OF_MEMORY. The names it did make are valid. glBindBuffer of a name
whose chunk the heap refuses raises GL_OUT_OF_MEMORY too.

## The GPU memory of a small buffer

Each buffer's storage is its own `osal::gpu_alloc`; nothing in the GL core
packs small buffers together. The granularity is the platform's:

| Path | Granularity | 6457 buffers of 512 bytes |
|---|---|---|
| PowerVR render pool (`driver/rust/src/gpu/pvr/pool.rs`) | 4 KiB page, its own MMU mapping | 25.2 MiB of the carveout |
| Mali (`nanopc_t6_osal.rs`) | 4 KiB page | 25.2 MiB |
| V3D (`zephyr_v3d.c`, 256-byte granules) | 256 bytes | 3.2 MiB |
| Vivante (`zephyr_gc.c`, 64-byte aligned bump) | 64 bytes | 3.2 MiB |

The PowerVR number is measured by
`gpu::pvr::pool::tests::a_small_buffer_takes_a_whole_page`; the others are
read from the code. On the PowerVR
and the Mali a map's small buffers cost eight times their bytes. Packing
them into larger GPU blocks is issue #29185.

## Options not taken

- **A larger fixed table (a build-time size).** 6457 records of 104 bytes
  are 656 KiB in each share group's `.bss`, paid by every build that sets
  it, and the C view's `struct gl_objects` would change.
- **Every record on the heap.** Every client would allocate from the heap
  for its first buffer, and the C view would change.
- **A bitmap over the whole name space.** The 511 records of the table are
  scanned as before (the lookup tests write their `used` directly), and only the heap slots have a mirror, as the vertex arrays do.
