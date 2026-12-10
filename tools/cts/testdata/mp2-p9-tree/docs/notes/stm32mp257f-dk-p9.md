<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK P9: the gl_test and dEQP-GLES2 procedure, and the Q11 line-width decision

Excerpt for tools/cts/mp2_p9_c3_check_selftest.sh and mp2_p9_notes_check_selftest.sh: the lines of
docs/notes/stm32mp257f-dk-p9.md (2026-12-10) that mp2-p9-c3-check.sh and mp2-p9-notes-check.py match, verbatim. The last line is not from the note: it quotes what
the trimmed shard log of this tree gives, so that the acceptance verdict of the tree is ok.

i.MX8MP's failures, and the line-width decision Q11 (`:890`). The DK's first
2026-11-23). **Status: both suites and the Q11 board test have run on the board
| The case list | `tools/cts/gles2-mustpass.txt` (17,165 lines); the DK's groups in `tools/cts/mp2-deqp-gles2.txt` (83 groups, the i.MX8MP's split and order, header `:4-9`), what it leaves out in `tools/cts/mp2-deqp-gles2-exclude.txt` (21 names pending Q11: 17 wide-line draws at `:20-36`, the four range queries at `:37-40`), checked by `tools/cts/mp2-deqp-list-check.sh` (prints: 83 groups, 21 excluded, 17,144 cases) |
reaches GLES2 is `wideline_triangle_emu`, which is Q11.
LINE_LOOP waits on Q11; `:180-187`); its board conf sets the lifetime to 100 s
The last lines are `mp2-p9-diff: shared S, new N, fixed F, missing M` and
`mp2-gltest-diff: new N, flaky F, expected E, missing M`. `shared` is a failure
Reading `fixed` with Q11 in mind: a NotSupported counts as non-failing
## 4. Q11: wide lines on the DK's WIDELINE_TRIANGLE_EMU core
17 (all already listed "pending Q11" in
`tools/cts/mp2-deqp-gles2-exclude.txt:20-36`; the file lists 21 Q11 names, the
  their "pending Q11" entries had no wide-line reason in the source and were
  to 16 px, Q11 option A with the range [1, 16]); whether the 49 default
  list-shard sweep (they ran only in the `a5f1dc8e` Q11 shard; they come back
  with the Q11 follow-up); the cause of the DK-only failures (a source study,
  the Q11 decision goes back into the pre-study's Q11 row.
## 6. Results on the board (2026-11-24, built from `a5f1dc8e`)
Every result below was built from `a5f1dc8e` (origin/main), except the
gl_test set rerun, which was built from origin/main `670913e1`. Records are
The P9 gl_test result, like the dEQP sweep below, was built from `a5f1dc8e`
`20261124-1044-gl_test_all-a5f1dc8e`; diff line below, built from `a5f1dc8e`). The regression set (50 cases,
`mp2-gltest-diff: new 5, flaky 0, expected 0, missing 0` (back on Linux after 70 s of 100 s lifetime)
`mp2-gltest-diff: new 5, flaky 0, expected 0, missing 0` (shard 0 of 1, 50 cases: 14.4 s of 100 s; `gl_test: the suite took 11431 ms`, `PSCI SYSTEM_RESET at 14407 ms`, no `mp2: lifetime` line, back on Linux after 70 s)
again, built from origin/main `dd6cfa02`. The log is in
`mp2-gltest-diff: new 3, flaky 0, expected 0, missing 0` (built from `dd6cfa02`, shard 0 of 1: 14.4 s of 100 s; new 47, 182, 189; stale 0)
The rerun's line was `mp2-gltest-diff: new 5, flaky 0, expected 0, missing 0`
(14.4 s of 100 s). Cases 6 and 11 were not fixed: the same `zephyr.bin`
cause is open, and it is not fixed here. There was no hang or refusal
`tools/cts/mp2-gltest-expected.txt` is unchanged: Q11 is decided (option
alone, built from origin/main `dd6cfa02` with
Record `20261124-1857-deqp-gles2-a5f1dc8e`, built from `a5f1dc8e` with
`mp2-p9-diff: shared 12, new 1496, fixed 5, missing 0` (built from `a5f1dc8e`).
- Six group-prefix pattern shards (450 s at 150 ms a case), because a flat list
Failure classes (observed, not root-caused):
`mp2-p9-diff: shared 12, new 1348, fixed 5, missing 0, excluded 21`
because slice 1 had not run them yet, and slice 2 ran all 26 as
All 138 shards of the list-shard sweep, built from `66fcaa3a` (origin/main;
the 2026-11-30 rerun, whose image was not built from an origin/main commit);
list run leaves out the 21 Q11 names).
`mp2-p9-diff: shared 12, new 1348, fixed 5, missing 0`
- **fixed 5**, read with section 3's Q11 caveat: none of the five is a
116 was run again on 2026-11-30 only because its first log had no judge
`aeb05c1e`; every run gave the same 33 Pass and 92 Fail. The open causes are the
three failure classes (cause section below), not hangs.
`mp2-p9-diff: shared 12, new 1348, fixed 5, missing 0, excluded 21`
### Q11: the measured line width
Q11 board runs, all at `a5f1dc8e`, each case alone with `GL_TEST_MP2_SKIP=""`, all pass:
The dEQP Q11 shard (17 wide-line names at widths 1..16): 15 Pass, 2
The Q11 board test was repeated on 2026-11-25 with case 249 `linewidth`, which
reads back the drawn width. All six images were built from origin/main
Q11 measured width: record `20261125-1540-q11-be8802a9`, a line drawn at glLineWidth 16 is 16 px wide, and at 1, 2, 3, 4, 5, 6 and 8 as wide as requested.
in the `a5f1dc8e` Q11 shard. They stay listed until that follow-up lands.
### Cause of the DK-only failures (source study, not yet board-confirmed)
Mesa's etnaviv, plus the arithmetic below, found a likely cause. Nothing here
On the i.MX8MP the same instructions read right, so the cause is the
values: clock gating is not the cause. That session also saw the
second fault or the same one in another lane. This is a likely cause, not a
cause.
>   47, 182, 189), 1 SKIP (case 16). `mp2-gltest-diff: new 5, flaky 0,
>   expected 0, missing 0`. 14.4 s of the 100 s lifetime (`gl_test: the suite
> - dEQP-GLES2, 17,144 cases (83 groups less the 21 Q11 names) in 138 shards,
>   `mp2-p9-diff: shared 12, new 1348, fixed 5, missing 0, excluded 21`.
> - Q11: option A, the range is 1 to 16, measured (record
> - New causes: see the issues named in 3.3.
> `20261126-0118-gl_test_case1_tally-d3a5c59e`). Q11 line width: option A,
### 3.3 New cause issues
show 0 of each. The causes below are failures; the root cause of 1 is a
   errors; 6 and 11 depend on the run (two states). Likely cause (source study,
   `docs/notes/stm32mp257f-dk-p9.md` "Cause of the DK-only failures"): an f20
   only the `a8` cases pass. 30 mipmap cases are QualityWarning. The cause is
   **Body:** 14 new Fail in shards 26 and 27 (slice 2). Not root-caused; the
   **Body:** Not a Vivante defect. The RAM ring is lost because the warm reset
groups less the 21 Q11 names) ran in 138 shards from origin/main `66fcaa3a`:
`fragment_ops.interaction` (14). The line-width question Q11 is decided as
| P9 | `gl_test` regression set, then the dEQP-GLES2 sweep, diffed against the i.MX8MP's failures; the line-width decision (Q11) | board records | L, board. **Done 2026-11-24 to 2026-12-01** (details: `docs/notes/stm32mp257f-dk-p9.md`): gl_test (built from origin/main `dd6cfa02` and earlier) 44 of 50 pass, `mp2-gltest-diff: new 5, flaky 0, expected 0, missing 0`, 14.4 s of 100 s; dEQP-GLES2 17,144 cases in 138 shards from origin/main `66fcaa3a`: Pass 15,717, Fail 1,360, NotSupported 34, QualityWarning 33, `mp2-p9-diff: shared 12, new 1348, fixed 5, missing 0, excluded 21`, no hang, no refusal, longest shard 413.3 s of the 600 s lifetime; Q11 decided (option A, range 1 to 16, record 20261125-1540-q11-be8802a9) |
**Title:** `GL core: report the profile's line width range and clamp glLineWidth to it (Q11 option A)`
**Body:** Q11 of the STM32MP257F-DK pre-study is decided as option A: the

Fixture only (not in the note): the trimmed shard log of this tree gives
`mp2-p9-diff: shared 0, new 0, fixed 0, missing 0`
