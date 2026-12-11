<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Vertex array storage: sixteen records in the context, the rest on the heap

A context's vertex array objects are kept in two places. The first
`MAX_VAOS` records are `GlContext::vaos`, as the C view (`struct gl_vao
vaos[GL_MAX_VAOS]`) has them. The names past them, up to
`vao::MAX_VERTEX_ARRAYS`, have records in heap chunks owned by the context
slot. A client with a few vertex arrays uses no more memory than before. A
client that holds about a thousand at once, which is what a vector map
does (one per bucket segment and program), takes heap memory as its names
need it. Code: `src/gl/vao.rs`.

## The record

A record is the whole `GlVao`: the sixteen `GlVertexAttrib` entries and
the element array buffer binding, 656 bytes on a 64-bit target (pinned in
`src/abi_layout.rs`). Records in the context and on the heap have the same
type. glBindVertexArray therefore stays two copies of the attribute table
(save the live state into the outgoing record, load the incoming one),
whichever place holds the record. A record on the heap costs one more load,
the chunk pointer.

A compact record would keep only the attributes an array enables (a map's
arrays enable one to four). It was not chosen, because the draw path reads
the live `GlContext::attribs` table. A compact record would have to be
expanded on every bind, and that runs once a draw in such a client. A
variable-sized record would also have to grow at glVertexAttribPointer or
glEnableVertexAttribArray, and those calls have no good way to report a
failed allocation. With a fixed compact attribute entry of about 24 bytes,
a record is about 392 bytes, which saves about 40 % of the heap. That
saving can be taken later without changing the name scheme.

## Names and the heap

- Names `1 .. MAX_VAOS - 1` are `GlContext::vaos[name]`; `vaos[0]` holds
  the default vertex array while another one is bound.
- Name `MAX_VAOS + i` is record `i % CHUNK` of chunk `i / CHUNK`. A chunk
  is one `util::calloc` block of `CHUNK` records. All-zero is a free
  record.
- A bitmap per context slot mirrors `GlVao::used` for the heap names, so
  glGenVertexArrays finds the lowest free name without reading the
  records. `holds_buffer` and `orphan_moved` visit only the heap names in
  use.
- glGenVertexArrays hands out the lowest free name. Chunks are taken
  lowest first and kept until the context slot is reset (context creation
  and destruction, `vao::reset_context`). So the lowest free name is always
  in a chunk that exists, or it is the first name of the next chunk. Heap
  use is the context's peak, rounded up to a whole chunk, and never more.
- The directory (`CHUNKS` pointers) and the bitmap are the only memory
  every build pays for. They live in a static beside the context pool, one
  per context slot, as `names.rs` keeps far names. The `#[repr(C)]` context
  that the C suite reads does not change.

## The full pool

When every name below `MAX_VERTEX_ARRAYS` is in use, or the heap refuses
the next chunk, glGenVertexArrays writes 0 for each name it could not
make and raises GL_OUT_OF_MEMORY. A full buffer, texture, framebuffer or
renderbuffer pool does the same. The names it did make are valid.
`MAX_VERTEX_ARRAYS` is a table size, not a memory budget. The budget is the
platform heap (on Zephyr, `CONFIG_COMMON_LIBC_MALLOC_ARENA_SIZE`), which
the application already sizes for shader sources, program uniforms and
staging.

## Options not taken

- **A larger fixed table in the context (a build-time size, like
  `YAKOGL_MAX_CONTEXTS`).** 1200 records of 656 bytes are about 769 KiB in
  each context, in `.bss` and times `MAX_CONTEXTS`. Every build that sets
  the size would pay that, whether or not it ever makes the arrays. It
  would also be a guess, because a map's count grows with tiles and style
  layers. It would change the context's C view as well.
- **Every record on the heap.** The sixteen records that small clients use
  would move out of the context, so the C view would change. Every client
  that uses one vertex array would allocate from the heap, and the context
  tables are otherwise static.
