<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# The tier probe: what a host test asks of the precompiled table

A host-test process with `YAKOGL_TIER_PROBE_DIR` set records every question
it puts to the precompiled table, in a build with a table and in a build
without one. The record tells which test targets a table could not have
changed. The code is `probe` in `src/shaderc/precompiled.rs`, the test
`tests/tier_probe.rs`.

## Why

The gate runs the whole suite in `host-test,gpu-<gpu>,shaderc-online` and
again with `precompiled-shaders` added (the tier rows). The second run of a
target can end differently only where the feature changes what the library
does at run time. With the compiler in the build those places are:

1. the look-ups `precompiled::find` and `precompiled::linked`
   (`sensitivity`, `wide128` and `view` answer only for a row `find` handed
   out);
2. the build identity in a program binary (`identity` in
   `src/gl/program_binary.rs`), which names the tier;
3. the line `mark_once` logs at the first look-up, a miss included;
4. what a test asks itself: the `shc_precompiled_*` entry points, and code
   behind `cfg(feature = "precompiled-shaders")`.

A look-up that misses goes on as in the build without a table. So a target
whose recorded questions no row and no link of the table answers, and which
records no `identity`, took the same path in both builds as far as 1 and 2
go. The probe does not see 3 and 4: a tool that decides from the record has
to find those in the target's text.

## The record

`<dir>/<executable's file name>/<pid>`, one distinct question per line:

| Line | Written |
| --- | --- |
| `find <key> <stage> <blend key>` | `find` is called: the record key in 64 hex digits, the two numbers in decimal, as in a row of the table |
| `link <vs key> <fs key> <blend key>` | `linked` is called, as in the table's list of links |
| `identity` | `glGetProgramBinary` copies a binary out, or `glProgramBinary` compares one |

- `find` and `link` are written only where a table would be consulted: it is
  not switched off (`shc_precompiled_set_enabled`) and the compiler's
  switches are at their boot values, which is `applies()` without its
  question whether there is a table.
- The questions agree between the two builds up to the first one a table
  answers. After an answer the build with a table may ask fewer (a recorded
  link spares the compiles behind it). So the build without a table is the
  one to read: when no line of it is answered, no question of the other
  build is.
- `identity` is not written where a link stores it in the kept binary. Every
  successful `glLinkProgram` does that, so the line would mark every target
  that links a program, and nothing reads the stored bytes before one of the
  two calls above. `GL_PROGRAM_BINARY_LENGTH` does not depend on it.
- The file is made at the first question. A process that asks nothing leaves
  none, which cannot be told from a process the probe never ran in: a reader
  treats a target without a file as unknown, not as clean.
- A process that cannot write its record prints why and aborts, as a record
  with a line missing would pass for a whole one. The file is opened for
  appending, so a pid used twice leaves the lines of both processes.

The variable is read once per process. The probe is compiled only with
`host-test` and `shaderc-online`; no image has it.
