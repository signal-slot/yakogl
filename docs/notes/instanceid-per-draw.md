<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# gl_InstanceID per draw on the PowerVR and the GC7000UL (design note)

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `6730b25`, `93bca01`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

**Status (2026-10-14): investigation only, host-checked on 2026-10-14 (before the 2026-10-27 history restart; that commit is not on main). No
source was changed.** Plan #144 item `instanceid-design`, a follow-up to
`es3-instanced` (`6730b25` and its hand-over note,
`tests/es3_instanced.rs`).

**Update (2026-10-27): V0 has landed in `7897e809`** -- the GC7000UL online compiler now
records a program that reads `gl_InstanceID` (`select.rs` names the read
apart from `gl_VertexID`, `abi.rs` writes `vs_instance_id_reg1`, and
`src/vivante/backend_tests.rs` keeps the scratch check of section 4 as a
permanent test, `the_real_compiler_refuses_a_split_instanced_draw_that_reads_gl_instance_id`: instances 1..3 of the mixed shader are refused and
counted). P1 and P3 remain open. **V1 has landed in `6c4759ea`**
(`vivante: hardware per-stream instance divisor (V1), max_instance_divisor
0xffff`): `GcStream` carries `GlesAttrib::divisor` in the 0x14680
vertex-stream state, and the GL core splits a GC draw only for a divisor above
0xffff. The host tests are in sections 3 and 4. The X2 board check (section 5)
is not measured: the board run did not happen (no person declared at the X2),
so no result of a V1 image is recorded in the tree.

**Update (2026-11-16): P1 and P1b are wired in the PowerVR back end.** The
generator's entry `pvr_pds_render_vertex_program_ids_base` (instance_id_modifier)
builds the vertex fetch with `GlesDraw::instance_id` as the base, so
`pvr_backend_draw` no longer refuses instances 1.. of a program that reads
`gl_InstanceID`, and `draw_sized` splits such a draw with each chunk's first
instance as the base (its per-instance streams are not advanced: the PDS adds
the base before the per-instance DMAs). Host tests:
`tests/es3_pvr_instanceid.rs`, `tests/es3_pvr_chunk_fetch.rs` and the two rig
tests in `src/pvr/backend_tests.rs`. The AM62P picture of the six cases is not
measured yet. Sections 1 and 4 below describe the code before this change.

**Update (2026-11-19): P3 has landed as `4f4310a6`, opt-in behind the cargo
feature `pvr-instance-divisor`.** With the feature the PowerVR back end
reports `max_instance_divisor` 0xffff; without it, 1 as before. Per stream it
uses Mesa's multiplier and shift (`pvr_pipeline_pds.c:846-864`): one SFTLP32
for a power of two, otherwise a multiply and shift. The `divisor` field is in
`struct pvr_pds_render_stream` and `PvrPdsVertexStream` (offset 24, layout
asserts in `src/pvr/ffi.rs` and `ffi_layout_check.c`). `add_stream` coalesces
only streams of equal divisor. A chunk of a split draw starts at its first
instance through P1's modifier (`PVR_PDS_ID_BASE_TO_STREAMS` = 0x100, set
when a stream is per instance), never a base move. A divisor above 0xffff
still takes the GL core's per-instance split. Pieces: the generator and its C
test `0fbc924d`, the feature declaration `3ef0bbef`, gl_test case 243
`divmix` (`driver/tools/pvrlab/gl_test_es3_divmix.inc`, wired in `8b6b05ff`,
built not run). Host results, HOST-ONLY, in sections 3 and 5. Not measured on
a board.

**Update (2026-11-27): the P3 vertex PDS program is bounded (`a34b6647`).**
Under the feature, many divided streams overran it two ways. Mesa's instance
divide grew the code segment past the buffer (8 divided streams made 41
(mixed) / 53 (odd) code dwords against the 21 of `VCODE_DWORDS`, copied
unchecked), and Mesa's temp allocator only asserts its 32-temp block
(`PVR_PDS_TEMPS_BLOCK_SIZE`, `pvr_pds.c:305`), which the driver's `NDEBUG`
let overrun. `driver/src/pvr_pds_render_gen.h` now names the limits every
vertex program is checked against before a word is written:
`PVR_PDS_VERTEX_MAX_DATA_DW` 138 (the multiplier sits in its stream's data
block, word `8s+3`, so the data side does not move),
`PVR_PDS_VERTEX_MAX_CODE_DW` 21 plus `PVR_PDS_VERTEX_DIVIDE_CODE_DW` 5 for
every stream with divisor > 1 (101 for all 16), and
`PVR_PDS_VERTEX_MAX_TEMPS` 32, counted the way Mesa's `pvr_pds_get_temps()`
allocates them before Mesa runs. A program above them is refused (-1). The
back end bounds its stream sets the same way (`pds_vertex_temps`,
`instance_divides_overrun_temps`): a draw above the temps — possible only
when all 16 attributes are per instance with a divisor > 1 (16 mixed take 33
temps, 16 odd 34; 15 fit whatever their divisors) — is drawn instance by
instance with its per-instance attributes as constants
(`draw_instances_flattened`), the GL core's own split for divisors above
`max_instance_divisor`. A program without divisors never exceeded 138 / 21,
so no feature-off program is refused. Host dEQP recheck after the fix at
`fee1b6ef`: unchanged (section 5). Not measured on a board.

## Summary

The six dEQP-GLES3 cases
`functional.instanced.{draw_arrays_instanced,draw_elements_instanced}.mixed.{2,4,20}_instances`
use arrays with divisor 0, 1 and 2, and the vertex shader reads
`gl_InstanceID`. Both back ends set `max_instance_divisor` to 1. So
`draw_instanced` (`src/gl/draw.rs:5811`) draws one instance per draw. It feeds
each divisor array as a constant and sets `GlesDraw::instance_id` to the
instance number (`src/gl/draw.rs:5881-5882`).

- **PowerVR: refused.** The draw entry refuses an instance > 0 when the
  program reads `gl_InstanceID`. The host shows `-EINVAL` for instances 1..3.
- **GC7000UL: not refused, drawn wrong.** This is new: the es3-instanced note
  said the GC7000UL refuses too. The refusal in `src/vivante/backend.rs`
  tests `ShcShader::vs_instance_id_reg1`, and only the PowerVR compiler
  sets that field. The GC7000UL online compiler leaves it at 0. Every
  instance is drawn, and `gl_InstanceID` reads 0 in each one (the FE counts
  from 0 in every DRAW_INSTANCED). The image is wrong, and
  `gc_refused_draws` stays 0. (This bullet describes the pre-V0 world: V0
  made the refusal fire for programs our online compiler makes -- the Update
  and section 1.)
- **Fix, PowerVR:** first use the PDS's own `instance_id_modifier` (Mesa
  `pvr_pds.c`). It adds a constant to the instance number before the
  `gl_InstanceID` write. That costs one PDS instruction and one constant per
  draw, and it fits the per-instance loop as it is. After that, real divisors
  through the PDS stream `multiplier`/`shift`.
- **Fix, GC7000UL:** use the hardware divisor register that the back end
  already writes (`NFE_VERTEX_STREAMS_VERTEX_DIVISOR`, 0x14680, as Mesa
  etnaviv does on HALTI2+). With divisors up to 0xffff on the GPU, the draw is
  one DRAW_INSTANCED and the FE gives the right `gl_InstanceID`. Also make
  the GC7000UL compiler set `vs_instance_id_reg1`, so the refusal works for
  any draw that is still split into instances.

## 1. Where each back end refuses

### PowerVR (`src/pvr/**`)

`src/pvr/backend.rs:6067`, the draw entry (`pvr_backend_draw`), before
any frame work:

```rust
    /* One instance of an instanced draw the GL core draws instance by
     * instance (a divisor past max_instance_divisor): the PDS starts the
     * instance number at 0 for every draw, so a program that reads
     * gl_InstanceID would read 0 for instance_id. Refused by name, not drawn
     * wrong. */
    if d.instance_id != 0 && !d.vs.is_null() && unsafe { (*d.vs).vs_instance_id_reg1 } != 0 {
        ...
            glog!(
                "yakogl/pvr: draw refused: an instance drawn on its own (a divisor past 1) whose program reads \
                 gl_InstanceID"
            );
        ...
        return -EINVAL;
    }
```

Related sites:

- `src/pvr/backend.rs:9763-9764`: `/* the PDS fetches a per-instance array by
  the instance number: divisor 1 */ max_instance_divisor: 1,`
- `src/pvr/backend.rs:6759-6765`: an instanced draw that is too large for one
  kick is split into chunks of instances. A program that reads
  `gl_InstanceID` is never split, because `gl_InstanceID` would restart at 0
  in each chunk (`reads_instance_id`).
- `src/pvr/backend.rs:7637-7650`: the vertex-fetch PDS program is built by
  `pvr_pds_render_vertex_program_ids(..., id_reg_of(vs.vs_vertex_id_reg1),
  id_reg_of(vs.vs_instance_id_reg1), ...)`. There is no way to pass a
  base instance.
- `driver/src/pvr_pds_render_gen.c:110-125`: the generator sets only
  `iterate_instance_id` and `instance_id_register` of Mesa's
  `pvr_pds_vertex_shader_program`. It never sets `instance_id_modifier`.
- The online compiler's PowerVR back end does not refuse. It sets the
  field that the back end tests: `src/shaderc/online/powervr/chain.rs:296-297`
  (`sh.vs_vertex_id_reg1 = reg1(vid)?; sh.vs_instance_id_reg1 = reg1(iid)?;`),
  with the register order from `src/shaderc/online/powervr/abi.rs:266-292`.

### GC7000UL (`src/vivante/**`, `src/shaderc/online/vivante/**`)

`src/vivante/backend.rs`, `draw_one` (called by `gc_draw`):

```rust
    /* one instance of an instanced draw the GL core draws instance by
     * instance: the FE starts the instance ID at 0 for every draw, so a
     * program that reads gl_InstanceID is refused (counted by gc_draw). The
     * online compiler names such programs in vs_instance_id_reg1
     * (src/shaderc/online/abi.rs, docs/notes/instanceid-per-draw.md V0); before
     * that it left the field 0 and these draws went through with
     * gl_InstanceID reading 0 in every instance. */
    if gl.instance_id != 0 && !gl.vs.is_null() && unsafe { (*gl.vs).vs_instance_id_reg1 } != 0 {
        glog_once!("yakogl/vivante: draw refused: an instance drawn on its own (a divisor past 0xffff) whose program reads gl_InstanceID");
        return -crate::util::EINVAL;
    }
```

DRAW_INSTANCED carries 24-bit counts: the instance count is split over the
header (low 16 bits, `src/vivante/regs.rs:33-35`) and the top byte of the count
word, and the vertex count is the low 24 bits of that word
(`src/vivante/regs.rs:37-39`, `& 0x00ff_ffff`). Counts above `0xffffff` used to
be encoded modulo 2^24, an empty draw, silently. Since `ef5ce720`, `draw_parts`
(`src/vivante/backend.rs`) decides before any state is emitted: instances above
`0xffffff` are split by instance when no stream has a divisor and the program
does not read `gl_InstanceID` (both restart at 0 in every part), else refused;
vertices above `0xffffff` of one non-indexed instance are split on primitive
boundaries (fans and loops refused); an indexed draw above `0xffffff` is
refused. A refusal returns `-EINVAL` and is counted in `gc_refused_draws`.
Tests: `tests/gc_instance_count_wide.rs`, `tests/gc_vertex_count_wide.rs`.

Until V0 landed this check never fired for a GC7000UL program (section 4 is
that world's scratch record):

- `vs_instance_id_reg1` was set only by the PowerVR compiler
  (`src/shaderc/online/powervr/chain.rs`, `record_vs_ids`). The GC7000UL
  compiler recorded `ShcViv::vs_id_in_reg` alone: one scan was true for a
  `gl_VertexID` **or** a `gl_InstanceID` read and named nothing
  (`gl_VertexID` is `.x` of that register, `gl_InstanceID` its `.y`). The
  unit test
  `an_instance_drawn_on_its_own_that_reads_gl_instance_id_is_refused`
  (`src/vivante/backend_tests.rs`) set the field by hand, so it passed even
  though real programs never set it.

Since V0 it fires for programs our own compiler made: `select_keyed`
(`src/shaderc/online/select.rs`) scans the two id reads apart,
`Selected::vs_reads_instance_id` carries which one made the register through
`codegen`, and `assemble` (`src/shaderc/online/abi.rs`) writes that register,
one-based, into `vs_instance_id_reg1`. A program that reads only
`gl_VertexID` keeps 0 and its split draws stay drawn. The boundary: a row
built by Mesa's own compiler keeps both fields 0 (etna_shc never writes them;
`tools/vivante/gen_shader_table.py` writes the Mesa-built rows of
`tests/reference/vivante_blobs.rs`), and such a row reaches only the host
tests and the `mesa-reference-table` measurement images — `build.rs`
(`mesa_reference`): "no other product build can link a Mesa-built row".
`src/vivante/internal.rs` and the tier tables are made by our own compiler,
so they carry the field. The online-vs-table differential
(`tests/online_oracle.rs`) leaves both reg1 fields out of its comparison, so
one source deliberately gets different values in our record and in Mesa's
row.

Related sites:

- `src/vivante/backend.rs:4021`: `max_instance_divisor: 0xffff,` (V1; it was
  1 until `6c4759ea`, and whether the FE takes more than 1 is unmeasured)
- `src/vivante/backend.rs:3190-3191`: `divisor` is `u32::from(a.divisor.max(1))`
  for a per-instance array, else 0, and goes into `GcStream` (V1; before
  `6c4759ea` it was `u32::from(a.per_instance != 0)` and ignored
  `GlesAttrib::divisor`).
- `src/vivante/backend.rs:1548`: `emit_streams` already writes
  `nfe_vertex_streams_vertex_divisor(i)` (0x14680 + 4i, `src/vivante/regs.rs:161`)
  for every stream on every draw.
- `src/vivante/shader.rs:299-307`: `GC_FE_HALTI5_ID_CONFIG` puts the vertex
  ID in `vs_id_in_reg*4` and the instance ID in `vs_id_in_reg*4+1`.

## 2. How the hardware and Mesa supply gl_InstanceID and divisors

### PowerVR (Mesa pvr, vendored `third_party/mesa-26.2.1/src/imagination/`, compiled into our PDS generator through `driver/compat/pvr_mesa_pds.c`)

- The VDM sends one index list with an instance count
  (`pvr_vdm_emit_index_list_instanced`, `INDEX_LIST3 = count - 1`,
  `src/pvr/backend.rs:8753`). The PDS vertex program gets the vertex index in
  IR0 and the instance number in IR1. With `iterate_instance_id` it writes IR1
  into the vtxin register with a DOUTW (`vulkan/pds/pvr_pds.c:1636-1660`,
  `SRC0 = input_register1`).
- **`instance_id_modifier`** (`vulkan/pds/pvr_pds.h:414-445`;
  `vulkan/pds/pvr_pds.c:956-975`). One `ADD32` of a data-segment constant
  into IR1, emitted before the stream DMAs and before the DOUTW. Mesa's
  comment says what it is for: *"This instanceID modifier is used when a draw
  array instanced call sourcing from client data cannot fit into vertex
  buffer and needs to be broken down into several draw calls."* That is our
  per-instance loop, and also our chunking in `draw_sized`. Because IR1 is
  changed before the DMAs, per-instance streams are fetched with the changed
  number as well.
- **Divisors** (`struct pvr_pds_vertex_stream`, `vulkan/pds/pvr_pds.h:384-398`:
  `multiplier`, `shift`). `pvr_pds.c:1085-1155` turns them into
  `Iout = (Iin * multiplier) >> (shift + 31)` (a MAD and one or two
  SFTLP64). It uses only `shift` (one SFTLP32) when the divisor is a power of
  two. The Vulkan driver computes the values in
  `vulkan/pds/pvr_pipeline_pds.c:771-875`:
  `shift = (31 - clz(divisor - 1)) + 1`,
  `multiplier = (2^(shift+31) + divisor - 1) / divisor`.
- `base_instance` (`pvr_pds.c:939-990`) adds the base to the per-instance DMA
  index only, not to `gl_InstanceID`. This is Vulkan's firstInstance. It is
  not what we need.

### GC7000UL (Mesa etnaviv, `$CONNECTED_DEPS_DIR/mesa`, Mesa 26.3.0-devel)

- Per-stream divisor in hardware on HALTI2+:
  `src/gallium/drivers/etnaviv/etnaviv_screen.c:310`
  (`caps->vertex_element_instance_divisor = VIV_FEATURE(screen, ETNA_FEATURE_HALTI2)`),
  `etnaviv_state.c:812-816` (`NFE_VERTEX_STREAMS_VERTEX_DIVISOR[buffer_idx] = elements[idx].instance_divisor`,
  the raw GL divisor), `etnaviv_emit.c:398-401` (state 0x14680).
- `gl_InstanceID` comes from the FE through `FE_HALTI5_ID_CONFIG`
  (`etnaviv_shader.c:491-493`, `INSTANCE_ID_REG(vs->vs_id_in_reg * 4 + 1)`),
  with one `DRAW_INSTANCED` per draw (`etnaviv_context.c:633-634`).
- There is no base-instance state. `src/etnaviv/hw/state.xml.h:228-234` has
  only the ID_CONFIG enables and registers, and the `DRAW_INSTANCED` command
  (`src/etnaviv/hw/cmdstream.xml.h:248-273`) has an instance count and a
  start *vertex* index. Etnaviv never splits an instanced draw, so it needs
  none. A per-draw `gl_InstanceID` offset on the GC7000UL can only come from
  the shader (a uniform). It cannot come from a register.
- etnaviv does not feed the instance ID through a uniform. Only its
  transform-feedback lowering reads `load_instance_id` in NIR
  (`etnaviv_nir_lower_xfb.c:13`), and that still comes from the FE.

## 3. Options, cheapest first

The GL core needs no change for any option below. `draw_instanced`
already compares each divisor with `max_instance_divisor`
(`src/gl/draw.rs:5836-5843`, `draw_instanced` at `:5811`). It hands `GlesAttrib::divisor` (u16) to a back
end that takes it (`tests/es3_instanced.rs`
`any_divisor_backend_gets_one_draw_with_the_divisors`). It also sets
`GlesDraw::instance_id` per instance (`src/gl/draw.rs:5881-5882`; `divisor_1_backend_draws_each_instance_with_its_id_and_values`).
So plan #19 (`src/gl/draw.rs`) is not needed for any option.

### PowerVR

| Rank | Option | What changes | Size | Files | Owner |
|---|---|---|---|---|---|
| **P1** (do first) | PDS `instance_id_modifier` = `GlesDraw::instance_id` | Add a parameter `instance_id_base` to `pvr_pds_render_vertex_program_ids` and set `program.instance_id_modifier` from it. Pass `d.instance_id` at the call site. Remove the refusal. Make `VDATA_DWORDS`/`VCODE_DWORDS` larger (one more constant, maybe padded to an even pair, and one more instruction; today the slice at `backend.rs:7659` is `min(VDATA_DWORDS)` after the generator has written `data_size_dw`, so the buffer must grow before the program does). Test: the PDS data holds the modifier constant, and instance 2 is drawn, not refused. | ~30 C + ~30 Rust + ~60 test lines | `driver/src/pvr_pds_render_gen.{c,h}`, `src/pvr/ffi.rs` (548-558), `src/pvr/ffi_layout_check.c` (275-277), `src/pvr/backend.rs` (7637-7650, 2364-2365, 7659-7660), `src/pvr/backend_tests.rs` (mock at 350-387) | plan #18 (PowerVR back end; the `driver/src` generator goes with it) |
| P1b (with P1, optional) | Correct chunking for programs that read `gl_InstanceID` | In `draw_sized`, set the modifier to `first` for each chunk. Drop `attribs_advance_instances` for the streams, because the modifier already moves the per-instance DMA index. Drop the `reads_instance_id` exception. | ~20 lines + test | `src/pvr/backend.rs` (`draw_sized`, 6478-6545) | #18 |
| P2 | Per-draw uniform: the compiler reads `gl_InstanceID` from a shared register that the driver writes, like `fs_front_face_off1` | A new `ShcShader` field (ABI change), PowerVR selection of `IoSlot::InstanceId` as a shared-register load, and a per-draw shared-register write in the back end. | ~200 lines | `src/shaderc/online/powervr/{select,chain,abi}.rs`, `src/shaderc/mod.rs`, `src/abi_layout.rs`, `src/abi_layout_check.c`, `src/pvr/backend.rs` | #19 (compiler) + #18. **Not recommended**: the PDS does the same in one instruction (P1). |
| **P3** (full path) | Hardware divisors: stream `multiplier`/`shift` | Add a `divisor` field to `struct pvr_pds_render_stream` and `PvrPdsVertexStream` (layout asserts at `ffi.rs:711-717`, `ffi_layout_check.c:177-183`). Compute multiplier/shift as in `pvr_pipeline_pds.c:846-864`. `add_stream` (`backend.rs:9780-9801`) must also compare the divisor before it coalesces. Chunking must use P1's modifier, not a base move (a base move is wrong unless `first % divisor == 0`). Set `max_instance_divisor: 0xffff` (`backend.rs:9764`). Then the mixed cases are one draw, and the emulation is used only for divisors > 0xffff. Tests: the PDS data words for divisors 2, 3 and 4, and a coalescing test. | ~60 C + ~60 Rust + ~100 test lines | `driver/src/pvr_pds_render_gen.{c,h}`, `src/pvr/ffi.rs`, `src/pvr/ffi_layout_check.c`, `src/pvr/backend.rs`, `src/pvr/backend_tests.rs` | #18 |

**P3, as built (`4f4310a6`, 2026-11-19; the row above is the design).**
Landed, opt-in: the cargo feature `pvr-instance-divisor` (Zephyr
`CONFIG_YAKOGL_PVR_INSTANCE_DIVISOR`, CMake `YAKOGL_PVR_INSTANCE_DIVISOR`).
Everything in the row is done as written, with these details: the generator's
`divisor` field and its C test of the PDS data words for divisors 2, 3, 4 and
0xffff (`0fbc924d`); `max_instance_divisor` 0xffff only with the feature; the
chunk base rides in P1's modifier, and the modifier is applied also without a
`gl_InstanceID` register when a stream is per instance
(`PVR_PDS_ID_BASE_TO_STREAMS`), so no per-instance stream is advanced twice
(`tests/es3_pvr_chunk_fetch.rs`). Tests with the feature
(`host-test,gpu-powervr,shaderc-online,pvr-instance-divisor`):
`tests/es3_pvr_divisor.rs` 5 of 5 pass (one instanced draw for divisors 2, 3
and 4, the 0xffff table, no coalescing across divisors, a divisor above 0xffff
still splits, a chunked draw moves the instance base and not the stream base);
without the feature the same file has 3 tests, 3 pass (table 1, per-instance
split, every stream divisor 0). The split-pin tests of
`tests/es3_pvr_divisor_split.rs` that pin divisor 2 and above as N draws are
compiled out under the feature by design; `es3_pvr_divisor.rs` is their
replacement.

The size bounds landed after P3 itself (`a34b6647`, 2026-11-27). Mesa's
instance divide costs one SFTLP32 for a power of two and two LIMM, the MAD
and two SFTLP64 for any other divisor (the shift is `shift + 31 > 31`, so
always two): at most 5 code dwords per divided stream, and the multiplier
sits in its stream's data block (word `8s+3`), so the data side never grew.
The generator refuses (-1), before writing a word, a program above
`PVR_PDS_VERTEX_MAX_DATA_DW` (138), above `PVR_PDS_VERTEX_MAX_CODE_DW` (21)
plus `PVR_PDS_VERTEX_DIVIDE_CODE_DW` (5) per divided stream, or needing more
than `PVR_PDS_VERTEX_MAX_TEMPS` (32) temps — counted the way Mesa's
`pvr_pds_get_temps()` allocates them, because Mesa only asserts the block
and the driver builds with `NDEBUG`. `VCODE_DWORDS` in `src/pvr/backend.rs`
carries the worst case (101 with the feature; without it no stream has a
divisor and it stays 21, as before). `src/pvr/backend.rs` bounds the streams
before the generator runs: `pds_vertex_temps` counts divisors the way Mesa
allocates them, and `instance_divides_overrun_temps` counts the draw's
attributes as streams in vi register order — coalescing only removes
streams, and removing one never raises the count, so it is an upper bound.
A draw above 32 temps (16 mixed streams take 33, 16 odd 34; 15 fit whatever
their divisors, so it needs all 16 attributes per instance with divisor > 1)
goes to `draw_instances_flattened`: each instance drawn alone, its
per-instance arrays as constants (per vertex, stride 0) at element
instance / divisor, `gl_InstanceID` base + instance through P1's modifier,
the clear with the first instance only — the GL core's own split for
divisors above `max_instance_divisor`, done in the back end because the core
decides that split from the table's static `max_instance_divisor`, not per
draw. `record_draw` refuses (`-EINVAL`, never generates) a stream set above
the temps should one reach it. `tests/es3_pvr_divisor_pds_many.rs` (11 cases
with the feature, 7 without) pins the four limits, the 8-divided-stream
programs at 41 / 53 code dwords, the 16-stream refusals (exit 1, not an
assert), and the per-instance fallback.

Two lib tests in `src/pvr/backend_tests.rs` encode the **feature-off**
chunking and fail under `test-knobs,pvr-instance-divisor` by design:
`a_draw_that_reads_gl_instance_id_is_split_with_each_chunk_as_the_base`
(expects `instance_id_reg` 2; with the feature it is 2 | 0x100 = 258 when a
per-instance stream exists) and
`an_instanced_draw_past_the_budget_is_split_by_instances` (expects the second
chunk's per-instance stream at element 2; with the feature each chunk's first
instance is in the base and the stream stays at element 0). Both are
`test-knobs` tests, so the usual `--lib` rows, which run without the feature,
are unaffected (213 of 213 pass without it). Do not add a
`test-knobs,pvr-instance-divisor` lib row before they have feature arms.

P1 alone fixes the six cases: instance i gets `gl_InstanceID = i`, and the
divisor values are already constants. P3 removes the 2/4/20 separate draws
(and the 20 frame objects) for divisor > 1. It also moves the
`attrib_divisor` cases (divisor 3) to the GPU path, so those 39 passing cases
must be re-run on the board.

### GC7000UL

| Rank | Option | What changes | Size | Files | Owner |
|---|---|---|---|---|---|
| **V0** (done, `7897e809`) | Make the refusal work: give GC7000UL programs `vs_instance_id_reg1` | In selection, record `InstanceId` reads apart from `VertexId` reads (`src/shaderc/online/select.rs:4917-4919` and `:4937`, `abi.rs:633-636`). Set `ShcShader::vs_instance_id_reg1 = vs_id_in_reg + 1` (or any non-zero value) when `gl_InstanceID` is read. Test with real compiler output in `src/vivante/backend_tests.rs`: instance 2 is refused and counted. **Landed in `7897e809`** (test `the_real_compiler_refuses_a_split_instanced_draw_that_reads_gl_instance_id`, `src/vivante/backend_tests.rs`: it compiles a real program, checks `vs_instance_id_reg1 == viv.vs_id_in_reg + 1` and counts 3 refused draws). Without V0, a draw that is still split into instances (divisor > `max_instance_divisor`) is drawn wrong without any message. | ~20 lines + test | `src/shaderc/online/select.rs`, `src/shaderc/online/abi.rs` (and the `ShcShader` fill for the GC7000UL output), `src/vivante/backend_tests.rs` | compiler: plan #19 (the online compiler; `select.rs`/`abi.rs` are not in the files #19 marks as held, so the owner must confirm) + #18 for the test |
| V0' (not needed: V0 landed) | Back-end-only refusal on `viv.vs_id_in_reg != SHC_VIV_NO_REG` | One line in `draw_one` (`backend.rs:3307`). It also refuses programs that read only `gl_VertexID`, which are drawn correctly today. That is a regression, so this is a stop-gap only. | 1 line + test | `src/vivante/backend.rs` | #18 |
| **V1** (done, `6c4759ea`) | Hardware divisor | `src/vivante/backend.rs:3190`: `let divisor = if a.per_instance != 0 { u32::from(a.divisor.max(1)) } else { 0 };`, into `GcStream` (`:3191`); `:4021`: `max_instance_divisor: 0xffff`. `emit_streams` (`:1548`; the write is `:1558`) writes the word into 0x14680 + 4i. The GL core hands the mixed draw over as one DRAW_INSTANCED of n instances, and the FE gives `gl_InstanceID` 0..n-1. **Landed in `6c4759ea`**; the third-stream (0x14688) assertions followed in `256ec05b`. Host tests: see section 4 (`tests/gc_stream_divisor.rs`). **Not measured on the board**: no one knows if the GC7000UL FE takes a divisor > 1. etnaviv relies on it on every HALTI2+ part, and this GPU is HALTI5 (it uses `FE_HALTI5_ID_CONFIG`). The X2 check is section 5. | ~5 lines + ~40 test lines | `src/vivante/backend.rs`, `src/vivante/backend_tests.rs`, `tests/gc_stream_divisor.rs` | #18 |
| V2 (fallback, not needed unless the board shows the FE ignores divisors above 1; otherwise only for divisor > 0xffff) | Per-draw uniform for split draws | The compiler loads `gl_InstanceID` from a constant register (a new `ShcViv` field, ABI change) instead of the FE's `.y`, and the back end writes `instance_id` there for each draw. There is no FE base-instance state (section 2), so there is no register-only way. | ~150-200 lines | `src/shaderc/online/select.rs`, `src/shaderc/mod.rs`, `src/abi_layout.rs`, `src/abi_layout_check.c`, `src/vivante/{backend,shader}.rs` | #19 + #18. Not needed now: with V1 it matters only for divisors > 65535, or if the board shows the FE ignores a divisor above 1 (then `max_instance_divisor` goes back to 1). |

## 4. Host check (both refusal sites, with the real compiler)

The real back ends need a GPU, so this check uses each back end's in-crate
mock rig (`Rig` in `src/pvr/backend_tests.rs` and
`src/vivante/backend_tests.rs`). A scratch test is added at the end of
each file and removed afterwards (it is not committed). It compiles the dEQP
mixed vertex shader with the online compiler. The source is from
`es3fInstancedRenderingTests.cpp:205-314`, TYPE_FLOAT, 4 instances. The test
copies the compiler's id fields into the rig's shader and calls the real
draw entry for `instance_id` 0..3.

The PowerVR version (put it at the end of `src/pvr/backend_tests.rs`):

```rust
const SCRATCH_MIXED_VS: &str = "#version 300 es\nin highp vec4 a_position;\nin mediump float a_instanceG;\nin mediump float a_instanceB;\nout mediump vec4 v_color;\n\nvoid main()\n{\n    gl_Position = a_position + vec4(float(gl_InstanceID) * 2.0 / 4.0, 0.0, 0.0, 0.0);\n    v_color.r = float(gl_InstanceID)/4.0;\n    v_color.g = a_instanceG;\n    v_color.b = a_instanceB;\n    v_color.a = 1.0;\n}\n\0";

#[test]
fn scratch_instanceid_mixed() {
    let rig = Rig::new();
    let mut real = ShcShader::ZERO;
    let mut log = [0 as core::ffi::c_char; 1024];
    let compile = crate::shaderc::online::SHC_ONLINE.compile.expect("online compiler");
    // SAFETY: NUL-terminated source, real output, log of the size given.
    let rc = unsafe {
        compile(crate::shaderc::SHC_STAGE_VERTEX, SCRATCH_MIXED_VS.as_ptr() as *const core::ffi::c_char, &mut real, log.as_mut_ptr(), log.len())
    };
    assert_eq!(rc, 0, "compile");
    std::println!("SCRATCH pvr: mixed VS vs_vertex_id_reg1={} vs_instance_id_reg1={}", real.vs_vertex_id_reg1, real.vs_instance_id_reg1);
    let mut fvs = *rig.fvs;
    fvs.vs_instance_id_reg1 = real.vs_instance_id_reg1;
    for id in 0..4u32 {
        let mut d = rig.draw(3);
        d.vs = &fvs;
        d.instance_id = id;
        std::println!("SCRATCH pvr: instance_id={id} -> rc={}", draw(&d));
    }
    assert_eq!(pvr_backend_flush(), 0);
    std::println!("SCRATCH pvr: logs {:?}", rig.logs().iter().filter(|l| l.contains("gl_InstanceID")).collect::<Vec<_>>());
}
```

The GC7000UL version (at the end of `src/vivante/backend_tests.rs`) is the
same up to the compile. Then:

```rust
    std::println!("SCRATCH viv: mixed VS viv.vs_id_in_reg={} vs_instance_id_reg1={}", real.viv.vs_id_in_reg, real.vs_instance_id_reg1);
    let mut vs = *rig.vs;
    vs.viv.vs_id_in_reg = real.viv.vs_id_in_reg;
    vs.vs_instance_id_reg1 = real.vs_instance_id_reg1;
    let base = gc_refused_draws();
    for id in 0..4u32 {
        let mut d = rig.draw(3);
        d.vs = &vs;
        d.instance_id = id;
        // SAFETY: a live draw.
        std::println!("SCRATCH viv: instance_id={id} -> rc={}", unsafe { gc_draw(&d) });
    }
    std::println!("SCRATCH viv: refused draws {}", gc_refused_draws().wrapping_sub(base));
```

Commands and output on 2026-10-14 (x86_64 host, nightly toolchain):

```text
$ cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --lib scratch_instanceid_mixed -- --nocapture
running 1 test
SCRATCH pvr: mixed VS vs_vertex_id_reg1=0 vs_instance_id_reg1=13
SCRATCH pvr: instance_id=0 -> rc=0
SCRATCH pvr: instance_id=1 -> rc=-22
SCRATCH pvr: instance_id=2 -> rc=-22
SCRATCH pvr: instance_id=3 -> rc=-22
SCRATCH pvr: logs ["yakogl/pvr: draw refused: an instance drawn on its own (a divisor past 1) whose program reads gl_InstanceID"]
test pvr::backend::rig_tests::scratch_instanceid_mixed ... ok

$ cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --lib scratch_instanceid_mixed -- --nocapture
running 1 test
SCRATCH viv: mixed VS viv.vs_id_in_reg=3 vs_instance_id_reg1=0
SCRATCH viv: instance_id=0 -> rc=0
SCRATCH viv: instance_id=1 -> rc=0
SCRATCH viv: instance_id=2 -> rc=0
SCRATCH viv: instance_id=3 -> rc=0
SCRATCH viv: refused draws 0
test vivante::backend::backend_tests::scratch_instanceid_mixed ... ok
```

What this shows:

- PowerVR: the compiler gives `vs_instance_id_reg1` 13. Instance 0 is drawn,
  instances 1..3 return `-EINVAL` (-22), and the log line is printed once. So
  on the AM62P only instance 0 is in the image.
- GC7000UL: the compiler gives `vs_id_in_reg` 3 (`a_position`,
  `a_instanceG` and `a_instanceB` in t0..t2, ids in t3) and
  `vs_instance_id_reg1` 0. No draw is refused. Every instance is drawn with
  the FE's `gl_InstanceID` = 0, so all instances land on top of each
  other at offset 0 with red 0.

The GL-core side is unchanged and green on both builds:

```text
$ cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_instanced
test any_divisor_backend_gets_one_draw_with_the_divisors ... ok
test instanced_draw_leaves_the_arrays_and_the_next_draw_alone ... ok
test divisor_1_backend_draws_each_instance_with_its_id_and_values ... ok
test result: ok. 3 passed; 0 failed
$ cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_instanced
(the same three lines) test result: ok. 3 passed; 0 failed
```

After a fix, the scratch test is a good permanent test. With P1 on the
PowerVR, all four draws return 0 and the PDS data holds the modifier. With V0
on the GC7000UL, instances 1..3 return non-zero and `refused draws` is 3. With
V1 the GL core no longer splits the draw (`max_instance_divisor` 0xffff), so
the V1 tests are on `GlesAttrib::divisor` and the 0x14680 state words. They
are in `tests/gc_stream_divisor.rs` (real GL calls through the Vivante back
end, the kick's state words decoded):

- `per_vertex_streams_have_divisor_zero`: no instancing, the words are 0
  (`308dcf69`).
- `divisor_one_stream_has_word_one_in_one_instanced_draw`: divisor 1, word 1,
  one instanced draw (`308dcf69`).
- `divisor_three_stream_has_word_three_in_one_instanced_draw`: divisor 3,
  word 3 (`6c4759ea`).
- `a_mixed_draw_reading_gl_instance_id_is_one_instanced_draw`: the dEQP mixed
  shader, divisor 2, 4 instances: words `[0, 2]`, one draw of 4 instances, and
  `gc_refused_draws` unchanged (`6c4759ea`).
- `mixed_divisors_0_1_3_have_words_0_1_3_in_one_instanced_draw`: three
  arrays at divisors 0, 1 and 3: the words 0, 1 and 3 at 0x14680, 0x14684 and
  0x14688 in one DRAW_INSTANCED. The third stream (0x14688) assertions came in
  `256ec05b` (`tests: gc_stream_divisor checks the third stream (0x14688) of a
  mixed-divisor draw`).

V0's refusal stays for a draw the core still splits (a divisor above 0xffff):
`the_real_compiler_refuses_a_split_instanced_draw_that_reads_gl_instance_id`
(`src/vivante/backend_tests.rs:740`, the real compiler, 3 refused draws) and
`an_instance_drawn_on_its_own_that_reads_gl_instance_id_is_refused`
(`:705`, the field set by hand).

## 5. Board re-check (after a fix lands)

The six cases, and the 39 other `instanced` cases, which must stay passing.
Use one image with the filter `dEQP-GLES3.functional.instanced.*` (45 cases)
on each board. Build it as each board's recipe says (ES 3.0 context: both
`CONFIG_DEQP_REPORT_ES2=n` and `CONFIG_YAKOGL_REPORT_ES2=n`).

AM62P (`tools/cts/README.md`'s AM62P recipe has the same shape):

```sh
HEAD8=$(git rev-parse --short=8 HEAD)
printf 'dEQP-GLES3.functional.instanced.*\n' > <img>/instanced.txt
DEQP_MODULE=gles3 DEQP_WORK=<gles3 stage 1> \
  tools/cts/am62p-deqp-images.sh <img>/instanced.txt <img> $HEAD8 > <img>/build.out
TREE_IMAGE_DIR=<img> TREE_TAG=$HEAD8 \
  tools/board.sh am62p tree <img>/instanced.txt records/am62p/instanced-$HEAD8
tools/cts/deqp-uart-tally.py --mustpass tools/cts/gles3-mustpass.txt \
  --statuses records/am62p/instanced-$HEAD8/*/console.txt | grep instanced
```

i.MX8MP (`docs/es3/board-recipe-imx8mp.md` sections 2-3; the table has one
row for this group, `dEQP-GLES3.functional.instanced.*` at line 27 of
`tools/cts/imx8mp-gles3-tree.txt`):

```sh
printf 'dEQP-GLES3.functional.instanced.*\n' > <img>/instanced.txt
tools/cts/imx8mp-deqp-build.sh --gles3 inst-$HEAD8 'dEQP-GLES3.info.*' --table <img>/instanced.txt
export BOARD_HOST=<user@host> BOARD_BOOT=uboot-mmc
TREE_IMAGE=$IMX8MP_OUT/inst-$HEAD8/zephyr/zephyr.bin \
  tools/board.sh imx8mp tree <img>/instanced.txt records/imx8mp/instanced-$HEAD8
tools/cts/deqp-uart-tally.py --mustpass tools/cts/gles3-mustpass.txt \
  --statuses records/imx8mp/instanced-$HEAD8/*/console.txt | grep instanced
```

(Failing GLES3 names on the i.MX8MP print as case names: the tally maps
each CRC through the image's table and both mustpass lists, as #1274 says.)

Expected verdicts:

| Build | AM62P, 6 mixed.{2,4,20} | i.MX8MP, 6 mixed.{2,4,20} | the 39 others (both) |
|---|---|---|---|
| today (2026-10-14 state) | Fail. Each case logs `yakogl/pvr: draw refused: an instance drawn on its own ...` once per boot. | Fail (predicted; no GLES3 board run of this group yet). The image is wrong, with no refusal and `gc_refused_draws` unchanged. | Pass (AM62P measured, `docs/es3-cts-failures.md` Appendix A). i.MX8MP not measured. |
| PowerVR P1 | **Pass** | (unchanged) | Pass |
| PowerVR P1 + P3 (`4f4310a6`, build with `pvr-instance-divisor`; without it the P1 row applies) | **Pass**, one draw per case (expected, unmeasured: no AM62P run yet) | (unchanged) | Pass. The `attrib_divisor` cases (divisor 3/2/1) now use the PDS divide: a failure there points at P3's multiplier/shift. |
| GC7000UL V0 only | (unchanged) | Fail, now refused and counted (`gc_refused_draws` > 0) | Pass |
| GC7000UL V0 + V1 | (unchanged) | **Pass** if the FE takes divisors > 1. If the six still fail **and** some `attrib_divisor` cases also fail, the FE ignores divisor > 1: go back to `max_instance_divisor: 1` and use V2. | Pass |

#### P3 host results (`4f4310a6`, HOST-ONLY, `GPU=powervr`)

`tools/cts/host-deqp-run.sh` with the feature built in through
`--lib-cmake-arg=-DYAKOGL_PVR_INSTANCE_DIVISOR=ON` (`capi/Cargo.toml` forwards
`pvr-instance-divisor`; before that was added the run had to pass
`-DYAKOGL_EXTRA_FEATURES=yakogl/pvr-instance-divisor`), the patched VK-GL-CTS at `93bca01`:

- Before P3 (`03a923ed`): 111 cases, 0 Pass / 111 Fail / 0 NotSupported. The
  111 are the two instanced groups together: `dEQP-GLES3.functional.instanced.*`
  (45 cases) plus `dEQP-GLES3.functional.draw.draw_{arrays,elements}_instanced.*`
  (66 cases), counted in the pinned VK-GL-CTS `93bca01` mustpass union
  (`android/cts/main/gles3-main-*.txt`). Neither glob alone is 111:
  `draw.*instanced*` is 97 cases, because it also matches 21 `draw_arrays.*`/
  `draw_elements.*`/`draw_range_elements.*` cases and the 10
  `draw.instancing.*` cases. Every picture verdict is Fail on the
  host, because the host back end renders no real picture (the same on v3d
  and Vivante). The one `draw refused` line of the P1-less tip is gone since
  P1's wiring (`db633936`): state "0 refusals" only against tips from
  `db633936` on.
- At `4f4310a6` with and without the feature: `host-deqp-run.sh --compare`
  shows 0 case changes in the instanced groups, reproduced twice. The 1,100
  non-instanced stream cases are
  case-for-case identical with and without the feature.
- After the bounds (`a34b6647`), re-measured at `fee1b6ef` in both arms
  (`GPU=powervr`, with and without the feature): unchanged against the
  numbers above. Per set: `dEQP-GLES3.functional.instanced.*` 45 cases,
  `dEQP-GLES3.functional.draw.draw_{arrays,elements}_instanced.*` 66 cases,
  111 together — the same 0 Pass / 111 Fail / 0 NotSupported in both arms,
  0 case changes, no crash and no `draw refused` line. The refusals and the
  per-instance fallback of `a34b6647` are host-test facts
  (`tests/es3_pvr_divisor_pds_many.rs`); what they protect is not
  host-visible: the six cases' expected Fail to Pass and the
  `attrib_divisor` cases staying Pass on the PDS divide are picture
  verdicts on the AM62P, still unmeasured (#313 holds the board).
- PowerVR host-test sweep at `4f4310a6`: 213 of 213 rows pass without the
  feature. With it the only failures are the two `test-knobs` lib tests named
  under the P3 row of section 3, which encode the feature-off chunking.
- `tests/es3_pvr_divisor.rs`: 3 of 3 without the feature, 5 of 5 with it;
  `es3_pvr_divisor_split`, `es3_pvr_chunk_fetch`, `es3_pvr_instanceid` and
  `es3_pvr_instanceid_pds` pass with it.

What the host can show: the draw count (one instanced draw per case, not one
per instance), no crash, no `draw refused` line, the PDS data words and the
chunk/base arithmetic in the tests above. What it cannot show: any pixel. A
wrong multiplier or shift, or a wrong element fetched, is invisible to the
host dEQP (0 changes is the expected, uninformative result). The six cases
going Fail to Pass, and the `attrib_divisor` cases staying Pass on the PDS
divide, are unmeasured until an AM62P run (#313 holds the board).

AM62P check of P3: build the image with the feature (the env arm
`DEQP_PVR_INSTANCE_DIVISOR` of `tools/cts`, when it has landed; at
`4f4310a6` only `CONFIG_YAKOGL_PVR_INSTANCE_DIVISOR` / CMake
`YAKOGL_PVR_INSTANCE_DIVISOR` exist), run **gl_test case 243 `divmix`**
(`gl_test_es3_divmix.inc`; opt-in, by number, e.g.
`tools/cts/common-images.sh --cases 141,221,243 am62p ...`): 12 instances,
divisors 2, 3 and 4, 24 checks, expected `divmix: 24 of 24 instances ok`.
Without the feature the case fails all 24 checks (every instance in cell 0):
that is the control. Then run `dEQP-GLES3.functional.instanced.*` with and
without the arm. Built, not run.

The `mixed.1_instances` cases pass on every build: one instance takes the
GPU path (`draw_instanced`, `instancecount == 1`). The Pi 4 (V3D,
`max_instance_divisor` 0xffff) is predicted to pass already.

### X2 (gl_test case 221, GC7000UL stream divisor)

Whether the GC7000UL front end takes a stream divisor above 1 is not measured.
The GL-core dEQP cases above cannot tell it apart from a wrong image, so the X2
runs two `gl_test` cases of the same GPU (`driver/tools/pvrlab/gl_test.c`):

- **Case 221 (`instmix`)**, code and shader in `gl_test_instmix.inc` (included
  by `gl_test.c`; `driver/tools/pvrlab/README.md`, "Case 221"). One
  mixed-divisor instanced draw, a divisor-1 and a divisor-3 attribute, 4
  instances, with `glDrawArraysInstanced` and `glDrawElementsInstanced`, each
  instance's colour read back.
- **Case 141 (`es3instdiv`)**, the control (it fails before V1, see the record below): case 47's program with
  `glVertexAttribDivisor` 2, 4 instances. It passes only where the back end
  takes the divisor.

Expected output of case 221 (copied from the README): one pixel per instance of
the 64x64 target, tolerance 3,

| draw | pixel (top-down) | R G B A |
| --- | --- | --- |
| instance 0 | (16,48) | 255 64 0 255 |
| instance 1 | (48,48) | 128 64 64 255 |
| instance 2 | (16,16) | 64 64 128 255 |
| instance 3 | (48,16) | 191 255 191 255 |

and, for each of `arrays` and `elements`, four lines
`gl_test:   <kind>: instance N  (x,y) = 0x........  want 0x........  ok  [check C]`,
the case ending without a `MISMATCH`.

Build and run on the X2 (`tools/cts/imx8mp-gltest-build.sh` header,
`driver/tools/kexec-zephyr/README.md`). `HEAD8` is the 8-character commit the
image is built from. The first case of an image is its `<first case>` argument,
and `SEL` is the case number minus it, so an image started at the case is
`SEL=0`:

```sh
HEAD8=$(git rev-parse --short=8 HEAD)
IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh instmix-$HEAD8 221
BOARD_HOST=root@<x2> SEL=0 tools/board.sh x2 run \
  "$IMX8MP_OUT/x2/instmix-$HEAD8/zephyr/zephyr.bin" <logdir>
IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh instdiv-$HEAD8 141
BOARD_HOST=root@<x2> SEL=0 tools/board.sh x2 run \
  "$IMX8MP_OUT/x2/instdiv-$HEAD8/zephyr/zephyr.bin" <logdir>
```

Reading it: with V1 on and the FE taking divisors above 1, both cases pass.
If case 221 shows every instance with the same colour, or the divisor-1 and
divisor-3 arrays wrong (`r`, `g`) while case 141 also fails, the FE ignores
divisors above 1: go back to `max_instance_divisor: 1` and take V2, the
per-draw uniform of section 3.

Board results (development runs on the X2, not conformance):

- **Pre-V1 control, measured.** Case 141 (`es3instdiv`, divisor 2) on a pre-V1
  `origin/main` image built from `aeaf00de` FAILs at check 2, `arrays: instance
  3 half green`: the pixel read `0xff000000`, the clear colour. The SNVS
  record words are LPGPR1..3 = `594b010e 008d0202 ff000000`. This is the
  expected pre-V1 behaviour (`max_instance_divisor` 1, the core draws instance
  by instance, V0 refuses the draws that read `gl_InstanceID`). It is not
  evidence about whether the FE takes divisors above 1.
- **V1 images (case 221 `instmix`, case 141): not measured.** The board
  session `x2-instmix-v1` built both images but did not run them: it needs the
  owner to declare a person at the X2 in the `target:x2` description, and that
  declaration was not made. There is no image commit, verdict line or record
  word to cite, so whether the GC7000UL FE honours divisors above 1 is still
  unknown. Nothing is claimed here: V1 is host-tested only, the run stays
  open, and V2 stays undecided (needed only if a run shows the FE ignores
  divisors above 1). Rebuild the images (the earlier ones were removed with
  their task), run `SEL=0 tools/board.sh x2 run <img> <logdir>` for case 221,
  and run case 141 only if case 221 returns a verdict line.
  2026-11-23 (`x2-instmix-dry`): still not measured. Both images were rebuilt
  from `origin/main` `9f5f6e76` (each holds the `gc_wdog_arm: armed` marker,
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`) and passed `tools/board.sh --dry-run x2
  run`, but no jump was made: the `target:x2` description still names only
  the 2026-11-06 person-at-the-board declaration of the first jump, not one
  for this session.
