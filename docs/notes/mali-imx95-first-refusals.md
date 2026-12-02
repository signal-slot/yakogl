<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin iMX95 (Mali-G310) whole tree: first refusal per case

Plan #387 item `imx95-firstref`. Docs only; no board access, no compiler
change.

## Source run

- Board run: Verdin iMX95 dEQP-GLES2, the 76 rows of
  `tools/cts/mali-gles2-tree.txt`, image build **origin/main `eea792067`**
  (2026-11-28, "imx95 display: both failures of the X12 down log ..."), run
  2026-11-28 17:07 to 19:12 UTC, item `imx95-rerun-2`. RESULTS.md row
  "Verdin iMX95: dEQP-GLES2, the whole tree": of 17,165 must-pass cases 12,545
  pass, 4,172 fail, 445 not supported, 3 quality warnings.
- Record: `records/verdin-imx95/20261128-1710-deqp-gles2-eea79206`
  (`raw/<label>.raw` the 76 consoles, `sessions/*` six slices,
  `refusal-rank.md` the full table of 250 texts).

## What was available here (the gap)

`records/` is gitignored and **is not on this machine**; no copy of the 76
consoles, the slices' `refusals.tsv` or `refusal-rank.md` of this run is in
the tree or in `$CONNECTED_DEPS_DIR` (the committed `tools/cts/log/*imx95*`
directories are the earlier `e63ab28e` run). So this note has only what
RESULTS.md and STATUS.md quote: the **top 12 of the 250 texts** (4,571
first-refusal cases in all, by `tools/mali/refusal-rank.py`). The other 238
texts together block 888 cases (4,571 - 3,683); their order and names are not
known here. Re-deriving the full ranking needs the record:

    python3 -I tools/mali/refusal-rank.py records/verdin-imx95/20261128-1710-deqp-gles2-eea79206

(the per-text counts below are the tool's own, taken from RESULTS.md; nothing
was recomputed). A note that finishes the table should replace rows 13 onward.

## Comparison basis

`eea792067` contains train 3a (`9dd0be67` is an ancestor) but not train 3b/3c
(`f54ef3d5f`, the tip of `mali-deqp-families.md` section 21, is not). The
comparable NanoPC-T6 measure is therefore **section 20** of
`mali-deqp-families.md` (HOST-ONLY, `9dd0be67`, 10,597 cases of the T6 slices,
4,693 cases refused; by `MaliError` variant, not first-refusal text on a
board). Section 21 (after 3b/3c) is shown for what the later trains already
took. The T6 board's own ranking at `37305608` is older than train 3a and is
not used.

## Ranked table (the top 12, first refusal per must-pass case)

`Sec. 20` is the host count of the same variant (fs/vs split in brackets);
`Sec. 21` the count after trains 3b and 3c. "Train" is the schedule's step
(`mali-lowering-schedule.md` 5.6a/5.6b; `5g` = not ready).

| # | iMX95 cases | Refusal (stage) | Variant | Sec. 20 | Sec. 21 | Train and steps |
|--:|--:|---|---|--:|--:|---|
| 1 | 1,419 | arithmetic other than +, -, *, dot/matrix product (fs: +, -, *, abs) (both) | `Arithmetic` | 1,406 (663 fs / 743 vs) | 1,115 | 5a AR-AR1, AR-AR3, AR-AR4; 5b AR-AR5, AR-AR2; train 4 A5-A7 / pair trees (`mali-arithres-lowering.md`); AR-AR4 `dynamic_*`: 5g |
| 2 | 972 | `gl_FragColor` lane other than the varying's own lane or a constant (fs) | `ColourForm` | 955 | 1,075 | 5a FC-R1, FC-R2, FC-R3; **FC-F2C (428 cases) 5d, no step text yet** (`fcf2c-refs` ready); FC-R4 5g (57) |
| 3 | 256 | constant product Mesa's algebraic rules move or fold (vs) | `ArithConstant` vs | 249 | 256 | 5b VP-VC1, VC2, VC3 (`mali-vscprod-lowering.md`) |
| 4 | 198 | texture coordinate other than a vec2 varying read whole or two constants (fs) | `TexCoord` | 198 | 174 | 5c TC-TC2, TC1, TC4, TC3 (train 4 T1 first); TC-TC2b/TC5: 5g (`tc5-refs`) |
| 5 | 132 | fragment varying load or conversion no reference draws (fs) | `FsVaryingLoad` | 130 | 136 | 5e VR-VR3, VR1a-c, VR2 (`varyload-lower-1` of 3c landed part); VR1 inflow 5g |
| 6 | 117 | loop in a vertex shader (vs) | `LoopVertex` | 194 (169 NS) | 117 | 5b VL-V1a/V1b, V3-V7 and train 4 loop steps; VL-X 5g (26) |
| 7 | 116 | fused multiply-add other than a matrix product's (vs) | `FusedMultiplyAdd` | 116 | 116 | 5f FM-K6/K7 (h and m), after train 4 K4/K5 |
| 8 | 116 | mediump fragment uniform other than float/vec2-4/vec4 array/int (fs) | `FsUniform` | 117 | 122 | `mali-train-fsunires` FR1-FR3, FR5-FR7 (122 cases; 3a took FM1-FM3, 3c FM4-FM7) |
| 9 | 103 | constant product Mesa folds/moves (fs) | `ArithConstant` fs | 105 | 102 | `mali-constres-lowering.md` CF-B/C/D, N3, K8, A8; train 4 K2/K4/K5 (not in 5.6a/b: constres steps are train 4's or unplaced) |
| 10 | 103 | control flow (if, loop, return before the end) (both) | `ControlFlow` | 103 (70 fs / 33 vs) | 107 | cf-dead train 4 commit 1; 5e CT-2, CT-3, CT-CR1, CT-5 (fs); 5f CT-4 (vs) |
| 11 | 83 | fragment shader mixing highp and mediump/lowp float values (fs) | `MixedPrecision` | 92 | 57 | 3c M2-1..3 landed; M2-2, M2-4a/c, MX3, MX5 (`mali-mixres-lowering.md`) are **not in 5.6a/b**: `schedule-refresh-5` (5.6c) |
| 12 | 68 | an integer or boolean value (fs) | `IntValue` fs | 153 | 214 (193 vs) | 5c FS-FR1, FR3, FR2, FR5, FR6 (`mali-fsintres-lowering.md`); the 193 vertex cases are `mali-train-ivs` (IVS1-3), not 5.6a/b |
| | 3,683 | top 12 | | | | |
| | 888 | other 238 texts | | | | not known here (see the gap) |
| | **4,571** | all first refusals | | 4,693 | 4,339 | |

Ten texts block 100 or more cases (rows 1 to 10), as RESULTS.md says; row 11
(83) and row 12 (68) are below the line.

## Reading against the NanoPC-T6 host measure

- Rows 1, 2, 3, 4, 5, 7, 8, 9 and 10 agree with section 20 within 2 cases
  except where the host counts more by a few (row 1: 1,419 vs 1,406; row 2:
  972 vs 955; row 3 + 9: 256 and 103 vs 249 / 105). The G310 board and the T6
  host refuse the same shaders for the same reasons, as
  `docs/notes/mali-g310-vs-g610.md` predicts: one compiler, one set of words.
  A first-refusal ranking from the iMX95 therefore does not change the order
  of work, and rows 1 to 10 are the same families as the host's top 11.
- Row 6 `LoopVertex`: the board counts **117**, the host 194 (section 20),
  because 169 of the host's 194 are `NotSupported` cases and 115 of section
  21's 117 are too (RESULTS.md: 445 not supported on the board). The iMX95
  count equals section 21's after-train-3 figure, but `eea792067` has no
  train 3. I did not reconcile this without the record; likely the board's
  `refusal-rank.py` counts only cases whose first refusal precedes a
  not-supported result, or the later `d0df3bb2e` function_call_inout work
  (the log shows it near the tip) is already in the image. Check against
  `refusals.tsv` in the record.
- Row 12 `IntValue`: board **68** vs host fs-only 153 (section 20). The host
  counts cases refused by the compiler whatever the board status; the board
  counts the first refusal of must-pass cases and its refusal text may differ
  in wording for the cases the host merges into one variant. Unreconciled for
  the same reason; `fsintres` forecasts 69 cases after `lower-fsint`, which
  matches the board.
- Row 11 `MixedPrecision` 83 vs 92: close; 3c's M2 steps take it to 57 on the
  host.
- Total refused first-refusal cases 4,571 (board) vs 4,693 (host): the board
  count is lower by 122; both are upper bounds on cases a lowering can lift.
- 3,683 of 4,571 first refusals (81 %) sit in the 12 listed texts; of the 12
  the owners are train 5a (rows 1, 2 partly), 5b (3, 6), 5c (4, 12), 5e
  (5, 10), 5f (7, 10 vs), `mali-train-fsunires` (8), constres/train 4 (9) and
  the unplaced mixres residue (11).

## Differences from the board's earlier run

`92344e4d` (2026-11-28 morning): 12,393 pass; `eea792067`: 12,545 pass (+152);
the previous refusal ranking in RESULTS.md does not exist per text, so no
per-text change can be quoted.

## For the planner

- The full per-case ranking (rows 13 on, 238 texts, 888 cases) needs the
  record `20261128-1710-deqp-gles2-eea79206`; an item with access to the
  machine that holds `records/` runs the command above and can append the rest.
- Rows 6 and 12 differ from the host by more than 20 cases; the cause is
  unchecked and worth a look (either a counting rule or an image difference).
- Mixed-precision (row 11, 83 cases) and the constres texts (row 9, 103) have
  no step in 5.6a/5.6b; `schedule-refresh-5` should place them.
