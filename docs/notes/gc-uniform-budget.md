<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GC7000: the two stages share one constant file at link

The GC7000UL has one constant file of 320 vec4 registers
(`vivante::regs::GC_NUM_CONSTANTS`) for both stages: the vertex stage's
registers come first, the fragment stage's follow (vivante/shader.rs
`emit_stage_uniforms`). The GL reports 384 default-uniform vectors per stage,
and ES 3.0 asks for at least 256 (vertex) and 224 (fragment), which together
are more than the file already. This note says how a program within those
limits still links, and what code relies on it.

## Three layers

1. **A stage alone** (select.rs `select_from`, gc-default-uniform-overflow):
   a stage whose uniforms, literals and driver slots need more registers than
   its budget is selected again with the end of its default block read with
   `load` from the per-draw copy of the stage array, through the
   `SHC_VIV_CONST_UBO_ADDR` slot (vivante/backend.rs `reads_ubo`,
   `ubo_copy`). The budget is `SelectOptions::const_regs`, which comes from
   `shaderc::compile_const_regs`. Every compile but a link's has
   `CONST_REGS_FILE`, which means the whole file.
2. **The fragment stage at link** (online/backend.rs `link_checked`): when
   the two compiled files do not fit together, the fragment shader is compiled
   again with the budget `320 - vertex registers`, with the link's zero list
   applied. Its default block then spills from the end as in layer 1.
3. **The vertex stage for the program** (online/backend.rs
   `vs_for_constant_file`, called from `online_compile_vs_linked`): the GL
   core asks the back end for the program's vertex shader before it calls
   the link (`compile_vs_linked`, both with and without an attribute map).
   If even a fully spilled fragment stage (its literals and driver slots,
   the floor) does not fit beside the vertex stage, the vertex shader is
   compiled again with the budget `320 - fragment floor`, and the link then
   fits the fragment stage into what is left (layer 2). Without this layer,
   a vertex stage at its reported limit spills only down to 320 registers
   and leaves the fragment stage none, so any fragment stage would be
   refused.

A pair that fits is not compiled again: its records, keys and code are the
same as before the budget existed.

## Records and keys

The budget is a compile input like the sampler-state or uniform-value keys:
`Facts::const_regs`, `Compiled::const_regs` and `Base::const_regs`. It is
chained into the record key only when it is not `CONST_REGS_FILE`, so every
other record (and every precompiled row) keeps its key. Every compile made
again from a record (a blend variant, a sampler-state, vertex-input or
uniform-value variant) inherits the budget through `Facts::of`. So a draw's
variant of a linked stage fits beside the program's other stage without
being compiled again at its relink. This matters for the 128-bit plane
variant: `gl::draw` refuses one whose link compiles it again.

A precompiled link verdict whose pair does not fit is decided again from the
sources (`link_online`), because only that path knows the zero list.

## What is left

- Only literals and driver slots must stay in the 320 registers. A program
  whose two stages' literals alone pass 320 is still refused at link, with
  the message naming both counts. No dEQP-GLES3 case reaches this.
- The values Mesa etnaviv reports (1024/1023 vectors) are not copied: Mesa
  serves only 256 registers per stage and never spills the default block, so
  its report cannot be met.
- Host only: that the GC7000UL reads the spilled registers the same way is a
  board measurement (issue #24). The host test is
  tests/es3_program_budget_gc.rs.
