<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali: the sweep_passsets SHRINK cases of c4, classified and fixed

Plan #367, items sweep-shrink-diagnose (the classification) and
sweep-shrink-fix (this fix). Acceptance check c4 runs

    python3 tools/mali/sweep_passsets.py --delta tools/cts/log

which asks that the PASS set of the newest NanoPC-T6 `panthor-gltest --sweep`
record (tools/cts/log/<record>/sweep-N.verdicts.txt) contain the PASS set of
every earlier record. At f3c96af4 it exited 1:

    SHRINK 2026-11-26-t6-sweep-d9efa418 has 21 PASS case(s) the newest
    (2026-11-t6-sweep-1a22bd38) lacks: 149 177 178 179 206 215 229 230 231 232
    233 234 235 236 237 238 239 240 243 248 249

## 1. The 21 cases: mis-keyed records

The tool ordered the records by the first ten characters of their names (then
by the commit that added them). Two records have a month and no day:
`2026-11-t6-sweep336` (main 0decb5f7) and `2026-11-t6-sweep-1a22bd38` (main
1a22bd38e). Both were run and committed on 2026-11-12. As text, `2026-11-t6`
sorts after every `2026-11-DD`, so 1a22bd38 was taken for the newest record
and the real newest, `2026-11-26-t6-sweep-d9efa418` (main d9efa418,
2026-11-26), for an earlier one. Each of the 21 cases PASSes in both runs of
d9efa418 and not in 1a22bd38. That is progress shown the wrong way round, not
a regression:

| Case | 1a22bd38 | d9efa418 | Class |
|---|---|---|---|
| 149 vsunits | REFUSED draw (more than one vertex texture) | PASS | mis-keyed |
| 177 zonly, 178 heldfree, 179 retile, 215 shadowmap | SKIP | PASS | mis-keyed |
| 206 es3levels | FAIL (check 2) | PASS | mis-keyed |
| 229 tf_deleted_output | FAIL | PASS | mis-keyed |
| 230 to 240 (flat_lines .. drawrandom_intw), 243 divmix, 248 tearbars, 249 linewidth | NO-CASE (gl_test had no such case yet) | PASS | mis-keyed |

The predictions (`predictions.txt` of sweep336, `tools/mali/sweep_predict.py`)
were not involved: the tool compares board records only.

Fix: `record_key` in `tools/mali/sweep_passsets.py`. A record whose name starts
with a full `YYYY-MM-DD` keeps that date. A name with a month alone is dated by
the commit that added it (its committer date in UTC). Outside git, in a shallow
clone (whose boundary commit adds every file, at its own date) or for a
directory no commit added yet, it gets its month alone (`YYYY-MM`), which
sorts before every dated record of that month. The order is now 1a22bd38 and
sweep336 (both 2026-11-12, sweep336 first by its commit) before d9efa418.
Self-tests: `test_month_only_record_is_dated_by_its_commit` and
`test_month_only_record_outside_git_sorts_first_in_its_month` in
`tools/mali/test_sweep_passsets.py` (now 28 tests; the gate's
`sweep_passsets_selftest` row pins the count and is item sweep-shrink-rows').

## 2. Case 128 uniidxj: the regression behind them

With the order right, one case shrank against all eight earlier records:
128 uniidxj, PASS from 2026-10-27-frameboard to 1a22bd38, `REFUSED compile` at
d9efa418:

    Valhall: a fragment varying load or conversion of a form no reference draws
    (...) is not lowered yet        (MaliError::FsVaryingLoad)

The case's fragment shader (`tools/shaders/es100/uniidx_j.frag`, with the
passthrough vertex shader) is

    gl_FragColor = vec4(v_color.rg, fcols[fidx].ba);

f4332514 (2026-11-12) made `colour_keeps_whole` (src/shaderc/online/mali/nir_fs.rs)
accept only measured forms. A colour that writes lanes of a mediump varying
beside the lanes of a uniform array read at a run-time index was not one of
them, so the program was refused. Before f4332514 it compiled and drew the
right pixel on the board, but with words that were not Mesa's (the element
read as `LD_PKA.i64` where Mesa reads one word). Class: a real compiler
regression (a board PASS lost), fixed in the compiler.

### The reference

`tools/mali/testdata/sweep_uniidx_j.{vert,frag,expect.json}`: the case's pair
(the sources verbatim, comments apart), drawn on Mesa 26.2.1's gallium
panfrost on drm-shim (G610) with

    MESA_SHIM_WORK=$CONNECTED_DEPS_DIR/mesa-drmshim tools/mali/deqp_ref.sh \
      tools/mali/testdata/sweep_uniidx_j.vert tools/mali/testdata/sweep_uniidx_j.frag \
      tools/mali/testdata/sweep_uniidx_j --instrument shim

(the shim was built with `tools/mali/drm_shim_ref.sh build` from the tarball
of `third_party/mesa-26.2.1/UPSTREAM`). Its fragment program:

    LD_VAR_BUF_IMM.f32.slot0.v4.src_f32.center.store.wait0 @r0:r1:r2:r3, r61^, index:0x0
    V2F32_TO_V2F16.discard r0, r0^, r1^
    MOV.i32 r1, 0x3020100
    LSHIFT_OR.i32 r1, u2.w0, r1^.b33, 0x0
    IADD_IMM.i32 r1, r1^, #0x4
    LD_PKA.i32.unsigned.slot1.wait0126 @r1, r1^, 0x0
    ATEST.wait @r60, r60^, r1.h1, atest_datum.w0
    BLEND.slot2.v4.f16.end @r0:r1, blend_descriptor_0.w0, r60, target:0x0

Two facts:

1. The varying is loaded whole (`.v4`): an indexed uniform's lanes beside the
   varying's keep its `f2fmp` through the link, as a constant's or another
   varying's do (fsload_ctor3-5).
2. Only the element's second word (`.ba` in the fp16 block) is loaded: the
   offset `fidx << 3` plus 4 (`IADD_IMM.i32 #0x4`), then `LD_PKA.i32`. This is
   Mesa's `nir_opt_shrink_vectors` narrowing the `load_ubo` to the lanes read.

### The fix

In `src/shaderc/online/mali/nir_fs.rs`:

- `ColourLane::UniformIdx`: `ir_colour_lane` names a `LoadUniformIdx` lane,
  and `colour_keeps_whole` counts it beside the varying (whole), as the
  reference loads `.v4`. A uniform read at a constant offset, an operation or
  a texel beside the varying are still refused: no reference.
- `ubo_load` takes the element's words the live pair nodes read
  (`Leaf::Ubo(h)`, `Leaf::UboLane(c)`). When only the second word is read, it
  adds 4 to the offset (`Iadd` with the constant, which `va_fuse_add_imm`
  makes `IADD_IMM`) and loads that word alone (`LD_PKA.i32`). The first word
  alone has no reference and keeps the whole `LD_PKA.i64`, as before; a read
  of both (uniidx_i, case 122) is unchanged.

The program is now byte-equal to the reference in both stages (every word,
work register count, preload, FAU word, secondary offset and padding).

What moved, and what did not:

- `tools/mali/corpus-verdicts.txt`: `es100/uniidx_j.frag` FsVaryingLoad -> ok
  (forward; `tools/mali/corpus-verdicts.sh --check`: 0 regressions).
- `tests/fixtures/mali_glmark2_verdicts.txt`: unchanged (glmark2 22c527cb, 69
  shaders, 57 compile, 24 of 33 scenes compile-clean, as before).
- `tests/mali_corpus_diff.rs` over every reference of tools/mali/testdata with
  a pair and an expect.json (2445): one line moved, `sweep_uniidx_j` REFUSED ->
  EQUAL. No other program's words moved.
- `cargo test --lib mali::` (664 tests, the in-tree byte references): pass.

### The board record

The board's newest record (d9efa418) predates the fix, and only a new board
sweep can show 128 PASS again. Until one lands, `tools/mali/sweep-fixed.txt`
names the case for that record:

    2026-11-26-t6-sweep-d9efa418 128 tests/mali_sweep_shrink.rs <reason>

`sweep_passsets.py` does not count a SHRINK case the file names for the
newest record. It prints it as `FIXED <record> case N: <test>: <reason>` and
fails (exit 2) when the named test does not exist. A line names one record,
so it stops counting when a newer sweep record lands. That record must then
PASS 128 on the board itself. Self-test:
`test_fixed_case_counts_only_for_its_newest_record`.

## 3. Pins

`tests/mali_sweep_shrink.rs` (features `host-test,gpu-mali,shaderc-online,
no-shader-table`):

- `uniidx_j_is_byte_equal_to_mesa_26_2_1`: the reference pair, byte-equal.
- `gl_test_case_128_compiles_as_its_reference`: the sweep's own sources
  (`tools/shaders/gl_test_es100/passthrough.vert`,
  `tools/shaders/es100/uniidx_j.frag`), compared against the same reference.
- `the_board_records_pass_sets_only_grow`: c4 itself on the committed records
  (exit 0, no SHRINK line, the month-only records ordered before d9efa418).
