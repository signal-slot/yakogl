<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# V3D 7.1: the no_std rule of the 7.1 modules

Design note of ROADMAP stage 5 (the Raspberry Pi 5, issue #7). It states the
rule the 7.1 code relies on. The inventory of `Vec`/`String` uses and the
option comparison it replaces described the tree at `d10fc6d7` and are gone;
`git log -- docs/notes/v3d71-nostd.md` has them. Code and tests still cite
this note by the item labels N1 to N8 below, so the labels stay.

## The rule

The product library (`gpu-v3d71` with `osal-zephyr`, `shaderc-online`,
`no-shader-table`, as zephyr/CMakeLists.txt builds it for the rpi_5 images) is
`no_std` and has no allocator (src/lib.rs:44). So every 7.1 module is
`core`-only: no `Vec`, `String`, `Box`, `vec!`, `format!`, `to_string`,
`to_vec`, `collect` or `std::` outside an item gated by
`#[cfg(feature = "host-test")]`. The rule covers all 7.1 modules, the texture
modules too; src/v3d/mod.rs's module doc says which of them are in a product
build at the moment, and that is the place to read it, not this note. A
`host-test` convenience (a `Vec` adapter over a core form) may sit beside the
core form; the product path never calls it.

What takes the place of allocation:

- **Bounded arrays.** State is a fixed array with a named capacity, never
  grown: the draw queue (`QUEUE_CAP`, src/v3d/table71.rs:216) and the uniform
  word, list and stream pools (`WORD_POOL`, `LIST_POOL`, `STREAM_POOL`,
  table71.rs:218-223). They are one static `Store` of zeroed storage
  (table71.rs:558), not stack values. A platform budget above a capacity is
  clamped to it at init and logged.
- **Caller-lent storage.** A function that needs scratch takes it as a slice
  or a view. The job assembly takes a `Lent71` (src/v3d/backend71.rs:949):
  the stream pool plus one plan and one layout slot per draw. `fill71`'s
  `Op` (src/v3d/fill71.rs:414) and `DrawIn` (fill71.rs:390) borrow the
  pools they are filled into.
- **Fixed-size output.** Packers return `[u8; N]` with a length, not a
  `Vec` (the 32-byte `pack_draw` of prim71 is the one with a `host-test`
  `Vec` form at src/v3d/prim71.rs:408).
- **Fixed-buffer refusal text.** A refusal reason is a `Reason71` in a
  192-byte buffer (`REASON_CAP`, src/v3d/admit71.rs:24), built by
  `admit71::reason(format_args!(..))` (admit71.rs:296 in the product build);
  text past the cap is cut and ends in `...`.
- **Refusal instead of growth.** Anything that does not fit is refused by
  name, never allocated for. A draw that does not fit beside the queue submits
  the queue first; one that does not fit an empty queue is refused
  (`REF_POOLS`, table71.rs:227; `REF_STREAM_POOL`, `REF_LENT_DRAWS` in
  `LENT_REFUSALS`, backend71.rs:432). The names are in
  docs/notes/v3d71-refusals.md.

## The items the code cites

| Item | What it fixed | Where it lives now |
|---|---|---|
| N1 | the scan test: files listed in `FILES` carry none of the tokens above outside `host-test` items | tests/v3d71_nostd_scan.rs:18 |
| N2 | `Reason71`, the fixed-buffer refusal text | src/v3d/admit71.rs |
| N3 | draw packets as fixed arrays | src/v3d/prim71.rs, draw71.rs |
| N4 | `glue71`'s attributes and ops as inline arrays | src/v3d/glue71.rs, fill71.rs |
| N5 | `FilledDraw` borrows its uniform lists and blocks | src/v3d/fill71.rs:666 |
| N6 | the lent job storage | src/v3d/backend71.rs:949 |
| N7 | the table's fixed queue and pools | src/v3d/table71.rs:216-223, 558 |
| N8 | the 7.1 modules opened under `gpu-v3d71` (the recording path is in the product library) | src/v3d/mod.rs |

## Checks

- tests/v3d71_nostd_scan.rs (N1): a new 7.1 file is added to its `FILES`.
- tests/v3d71_table_full.rs (N7), tests/v3d71_fill_each.rs (N5),
  tests/v3d71_backend71_lent.rs (N6), tests/v3d71_reason71.rs (N2): the
  capacities and the refusals at their edges.
- A change to a 7.1 file builds for the product shape (no `host-test`), on
  `aarch64-unknown-none` where the toolchain has it.
