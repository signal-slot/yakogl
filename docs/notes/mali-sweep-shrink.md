<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali: the 21 SHRINK cases of the T6 sweep check, and gl_test case 128

`python3 tools/mali/sweep_passsets.py --delta tools/cts/log` (acceptance
check c4 of plan #367, #32, #33) exited 1 at main 2d61d609:

    SHRINK 2026-11-26-t6-sweep-d9efa418 has 21 PASS case(s) the newest
    (2026-11-t6-sweep-1a22bd38) lacks: 149 177 178 179 206 215 229 230 231
    232 233 234 235 236 237 238 239 240 243 248 249

This note classifies the 21 cases, says what was changed, and describes the
one compiler regression that the wrong order hid (case 128).

## 1. Cause: the records were out of order

`sweep_passsets.py` orders the records of `tools/cts/log` and requires the
newest record's PASS set to contain every earlier one. It ordered them by the
first ten characters of the directory name, a `YYYY-MM-DD` date. Two records
carry no day:

| Record | Commit | Run (its README.md) | First ten characters |
|---|---|---|---|
| `2026-11-t6-sweep336` | 0decb5f7 | 2026-11-12, 00:46 UTC | `2026-11-t6` |
| `2026-11-t6-sweep-1a22bd38` | 1a22bd38 | 2026-11-12, 03:52 UTC | `2026-11-t6` |
| `2026-11-26-t6-sweep-d9efa418` | d9efa418 | 2026-11-26, 00:02 UTC | `2026-11-26` |

`2026-11-t6` sorts after `2026-11-26` (`t` after `2`), so the record of
2026-11-12 was taken for the newest and the record of 2026-11-26 for an
earlier one. Until 2026-11-26 the two undated records were the last of
their month, so the order happened to be right. Every pass the d9efa418
sweep gained was then read as a pass the "newest" record lost.

## 2. The 21 cases

All 21 are one class: **mis-keyed record order, no regression**. Each is PASS
in both sweeps of the d9efa418 record and was not PASS in the 1a22bd38
record. The compiler and the back end need no change for any of them. The
table gives the verdict at 1a22bd38 and why the case passes at d9efa418
(`tools/cts/log/2026-11-26-t6-sweep-d9efa418/README.md`, sections 3 and 4).

| Case | Name | At 1a22bd38 | At d9efa418 | Class | Fix |
|---|---|---|---|---|---|
| 149 | vsunits | REFUSED draw (a vertex shader reading more than one texture) | PASS | mis-keyed order | record order |
| 177 | zonly | SKIP | PASS | mis-keyed order | record order |
| 178 | heldfree | SKIP | PASS | mis-keyed order | record order |
| 179 | retile | SKIP | PASS | mis-keyed order | record order |
| 206 | es3levels | FAIL (check 2) | PASS | mis-keyed order | record order |
| 215 | shadowmap | SKIP | PASS | mis-keyed order | record order |
| 229 | tf_deleted_output | FAIL | PASS | mis-keyed order | record order |
| 230 | flat_lines | NO-CASE (case added later) | PASS | mis-keyed order | record order |
| 231 | flat_lines_wide | NO-CASE | PASS | mis-keyed order | record order |
| 232 | flat_line_strip | NO-CASE | PASS | mis-keyed order | record order |
| 233 | flat_line_strip_wide | NO-CASE | PASS | mis-keyed order | record order |
| 234 | flat_line_loop | NO-CASE | PASS | mis-keyed order | record order |
| 235 | flat_line_loop_wide | NO-CASE | PASS | mis-keyed order | record order |
| 236 | flat_tri_strip | NO-CASE | PASS | mis-keyed order | record order |
| 237 | flat_tri_fan | NO-CASE | PASS | mis-keyed order | record order |
| 238 | drawrandom_packed | NO-CASE | PASS | mis-keyed order | record order |
| 239 | drawrandom_intfloat | NO-CASE | PASS | mis-keyed order | record order |
| 240 | drawrandom_intw | NO-CASE | PASS | mis-keyed order | record order |
| 243 | divmix | NO-CASE | PASS | mis-keyed order | record order |
| 248 | tearbars | NO-CASE | PASS | mis-keyed order | record order |
| 249 | linewidth | NO-CASE | PASS | mis-keyed order | record order |

`tools/mali/sweep-shrink-selftest.py`
(`test_the_21_shrink_cases_are_passes_the_newest_record_gained`) pins both
columns from the records' verdict files.

## 3. The order fix

`sweep_passsets.py` orders a record by the day in its name. A record whose
name carries no day takes its date and time from
`tools/mali/sweep-record-dates.txt` (`<record> <YYYY-MM-DD> [<HH:MM>]`, the
run's date in the record's README.md). A sweep record with neither is an
error (exit 2), so a new undated record cannot become the newest by its
name. The two records above have lines. The records themselves are not
renamed: `8d3471a12:tools/cts/RESULTS.md`, `8d3471a12:tools/cts/STATUS.md` and other notes cite them by
name.

With the order right, `--delta` compares 1a22bd38 with d9efa418 (28 cases
differ: the 21 above, 128, and six that changed between two non-PASS
verdicts).

## 4. Case 128, the regression the order hid

With d9efa418 as the newest record, one case is a real SHRINK of every
record since 2026-10-27: **128 uniidxj**, PASS until 1a22bd38, REFUSED
compile at d9efa418 (`FsVaryingLoad`). Class: **compiler regression**. Fix:
the compiler (below), not the prediction.

The fragment shader (`tools/shaders/es100/uniidx_j.frag`, with gl_test's
passthrough vertex shader):

    precision mediump float;
    uniform vec4 fcols[4];
    uniform int fidx;
    varying vec4 v_color;
    void main() { gl_FragColor = vec4(v_color.rg, fcols[fidx].ba); }

f4332514 (2026-11-12) made `colour_keeps_whole` (nir_fs.rs) a list of
measured forms. Two lanes of a varying beside a uniform's lanes was not
one of them, so it refused. The program 1a22bd38 compiled drew the right
pixel but was not Mesa's (it read the element with `LD_PKA.i64`).

### The reference

`tools/mali/testdata/sweep128_uniidxj.{vert,frag,expect.json,nir.sha}`:
Mesa 26.2.1 on the drm-shim (`tools/mali/drm_shim_ref.sh run`, no
`--uniform-values`; `pan_ref_diff.py extract --draw`). The fragment program:

    LD_VAR_BUF_IMM.f32.slot0.v4.src_f32.center.store.wait0 @r0:r1:r2:r3, r61^, index:0x0
    V2F32_TO_V2F16.discard r0, r0^, r1^
    MOV.i32 r1, 0x3020100
    LSHIFT_OR.i32 r1, u2.w0, r1^.b33, 0x0
    IADD_IMM.i32 r1, r1^, #0x4
    LD_PKA.i32.unsigned.slot1.wait0126 @r1, r1^, 0x0
    ATEST.wait @r60, r60^, r1.h1, atest_datum.w0
    BLEND.slot2.v4.f16.end @r0:r1, blend_descriptor_0.w0, r60, target:0x0

Two facts:

1. **The varying is loaded whole** (`.v4`, four stores in the vertex
   shader). `f2f32` reads a vector of the varying's `f2fmp` and the
   element's lanes, so the conversion is not cancelled at the link. It is
   the same answer as a lane beside a constant or another varying.
2. **Only the element's second word is loaded.** The element is two words
   of fp16 lanes (`index << 3`). Mesa loads the components read: the offset
   plus four bytes (`IADD_IMM #0x4`), then one word (`LD_PKA.i32`) into the
   register the colour's second pair is stored from. There is no
   `LD_PKA.i64` and no move.

### The change (src/shaderc/online/mali/nir_fs.rs)

- `ir_colour_lane` answers `ColourLane::UniformIdx(c)` for lane `c` of an
  indexed uniform element. `colour_keeps_whole` takes exactly the measured
  store: all four lanes written, lanes 0 and 1 this varying's, lanes 2 and 3
  the element's lanes 2 and 3. That store keeps the varying whole. An
  element's lane in any other place counts as before (a value of no
  measured kind: refused unless every lane of the varying is read).
- `ubo_load` takes `high`: the colour store reads the element's second
  word, whole, and nothing else of it. It then adds 4 to the offset and
  loads one word (`LdPka { words: 1 }`), which is the colour's second pair.
  Any other read of the element loads both words as before.

Not measured, and unchanged: the element's first word alone
(`fcols[fidx].rg`), its lanes swizzled or one lane alone beside part of a
varying. `tests/mali_sweep_shrink.rs` pins six such stores as refused.
`fcols[fidx].ba` beside two constants (no varying) now takes the one-word
load too; that is Mesa's narrowing of the load, which does not depend on
the varying, but that pair has no reference of its own (**inferred**).

Result: `sweep128_uniidxj` is byte-equal to Mesa 26.2.1 in every region
(words, work registers, preload, FAU words).
`tools/mali/corpus-verdicts.txt`: `es100/uniidx_j.frag` moves from
`FsVaryingLoad` to `ok` (265 to 266 ok); no other line moves.
`tests/fixtures/mali_glmark2_verdicts.txt` does not move (no glmark2
fragment shader reads a vec4 uniform array at a run-time index).

## 5. The board record and `sweep-host-fixed.txt`

The d9efa418 record is a board measurement and still says 128 is REFUSED;
a host fix does not change it. `tools/mali/sweep-host-fixed.txt` holds
`<record> <case> <host test>` lines for exactly this state: a case the
newest record lacks because the compiler had regressed at its commit,
fixed on the host since, with the test that pins the fix against Mesa.
`sweep_passsets.py` prints such a case as `HOST-FIXED case N: ...` and does
not count it as a SHRINK. The rules keep it from hiding anything:

- the line counts only while the record it names is the newest. The next
  sweep record must PASS the case itself, or the SHRINK is back;
- the test file must exist, and the case must not be PASS in that record
  (both exit 2);
- `--require` is not relaxed: a required case must PASS on the board.

The one line is `2026-11-26-t6-sweep-d9efa418 128
tests/mali_sweep_shrink.rs`. It is deleted when the next T6 sweep record
lands. Case 128 has not run on the board since the fix: the host shows the
program is Mesa's, and the board's own Mesa draws that program; the next
sweep is the measurement.

## 6. Tests

- `tests/mali_sweep_shrink.rs` (4 tests, features
  `host-test,gpu-mali,shaderc-online,no-shader-table`): case 128 against its
  reference, the corpus source is that program, the one-word load, and the
  six unmeasured stores refused. It reads no board record: when it was
  written `tools/cts/log` was not under the test rows' tree key, a hand-kept
  list then (the whole tree since 2027-01, docs/ci.md section 3.2).
- `tools/mali/sweep-shrink-selftest.py` (13 tests): the order by the date
  table, the error for an undated record, each rule of the host-fixed table,
  and on `tools/cts/log` itself: `--delta` exits 0 with no SHRINK and the
  records in run order, the 21 cases in the two records, and each host-fixed
  line names a record and a test. Its name makes it a self-test, so the gate
  gives it a row of its own (`tools/check_selftests.py`).
  `tools/mali/test_sweep_passsets.py` keeps its 25 tests.
