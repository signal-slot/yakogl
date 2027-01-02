<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# The gate in CI: where the time goes and how it gets short

The rule (the owner, 2026-12-29; section 10): approved changes land at once,
and the long check runs afterwards on main's newest tip. A review reads the
commit. The CI runs the gate. When this file was begun (2026-10-11) a merge
also waited for the pull request's gate, so the gate's wall time was the time
every change waited. That was 36 to 76 minutes per run. The target is a few
minutes for most changes and under 15 minutes for a change to a shared layer.
(Where it stands on 2026-10-12, after steps 1 to 4 and 6 and the third
runner: a document change 4 s, a change to one tool or GPU 10 to 25 minutes,
a change to a shared layer 20 to 35 minutes while the test binaries it
rebuilds run; main's full run 32 minutes on runner C, writing the caches.)

## 1. What a run costs today

Measured on 2026-10-11 from the gate logs of main `ea984992` (run
38117870891, runner B) and pull request #48 (run 38120375054, runner A),
141 rows each, both green. The self-hosted runners are named A, B and C in
this file.

| | runner B (12 cores) | runner A (8 cores) |
|---|---|---|
| whole `tools/check.sh` | 4567 s (76 min) | 2150 s (36 min) |
| `test` rows (34) | 3135 s | 1473 s |
| the four `shaderc-online` test rows | 2526 s | 1159 s |
| `gen` rows (16: precompiled-table proofs, Mesa table) | 865 s | 376 s |
| "no Mesa reference in the artefact" | 174 s | 89 s |
| `clippy` rows (26) | 146 s | 69 s |
| Zephyr images (4) | 112 s | 75 s |
| rows that took 0 s (cargo's cache was warm) | 69 | |

Runner B has more cores than runner A and takes twice as long: it also runs up to
five farm agents (three heavy) at the same time (`farm_status`: runner B
`max_concurrent=5`, `heavy=3/3`, load 5 to 7 during the run; runner A
`max_concurrent=1`).

One row measured on this host (64 cores, load 20 to 35), `cargo test
--features host-test,gpu-vivante,shaderc-online`:

| | |
|---|---|
| build, warm cache | 39 s |
| test run, 53 binaries, 2857 tests | 405 s wall, 365 s summed |
| the four slowest binaries | es3_ubo 78 s, stack_survey 78 s, gc_const_map 49 s, online_corpus 48 s |
| three of them at `opt-level = 3` | es3_ubo 38 s, gc_const_map 32 s, online_corpus 35 s (1.4x to 2x) |

27 of the 51 integration test files hold exactly one `#[test]`, so the test
harness has nothing to run in parallel inside them, and `cargo test` runs
the binaries one after another. A row's time is the sum of its binaries'
times, on one core each. The build is not the cost; the test execution is.

After step 2 (a row runs its binaries concurrently, `cargo_test` in
`tools/check.sh`), the same row on this host, warm cache, load 25 to 60,
2026-10-11:

| | before | after step 2 |
|---|---|---|
| `test host-test,gpu-vivante,shaderc-online` (52 binaries) | 405 s (test run) | 63 s (build check and run) |

The binaries' own run-time inputs are part of the cache key, not only
their bytes. From step 4 until 2027-01 that part of the key was a hand-kept
list of the files the tests open while they run, measured: the
580 binaries of every test row run under strace opened, inside the
checkout, only `tools/shaders`, `tests/fixtures`, `tests/reference`, a few
files under `tools/cts`, `tools/testdata` and `driver/`, the C sources
`tests/v3d_glmark2_mem.rs` compiles, and the generated glmark2 corpus.
(The library's unit tests also read `src/` and `tests/` then: the rules
of `src/test_rules.rs`, which are now the gate row `tools   source rules`,
`tools/source_rules.py`.) Before step 4 it was every tracked file except
the documents and the CI files. Since 2027-01 it is the whole tree again,
with no exception and no list (section 3.2, "The tree key").

After step 3 (`[profile.test] opt-level = 3`), the three slow binaries,
the same binaries back to back (two runs per arm), load 2 to 8:

| | opt-level 1 | opt-level 3 |
|---|---|---|
| es3_ubo | 50.4 s, 49.4 s | 30.7 s, 30.7 s |
| gc_const_map | 46.5 s, 45.9 s | 29.5 s, 29.5 s |
| online_corpus | 46.1 s, 46.2 s | 29.5 s, 29.5 s |

The whole `tools/check.sh` after steps 2 and 3, on this host, from an
uncommitted tree on top of `df934dfd` (a change to `check.sh` and
`Cargo.toml`, so every row, 142), load 2 at the start:

| | first run (records the cache) | second run (reads it) |
|---|---|---|
| whole run | 2377 s | 677 s |
| test binaries | 492 run | 0 run, 492 skipped |
| the 34 `test` rows | 1077 s | 25 s |
| slowest rows | Mesa table 202 s, `test` PowerVR tier 184 s, `test` PowerVR online 178 s | Mesa table 222 s, GC7000 table proof 174 s, PowerVR table proof 54 s |

A PowerVR online row now takes as long as its slowest binary,
`tests/usc_limits.rs` (130 to 135 s, one test,
`deqp_test_programs_compute_what_the_ir_means_in_each_if_lowering`).
The second run's remaining time is the non-cargo rows (step 4). Two
rows were red in both runs for a reason outside this change: the AM62P
gl_test images, whose generated linker script includes Zephyr's
`swi_tables.ld` by a relative path that does not resolve from a build
directory under `/tmp`.

With cargo-nextest 0.9.148 (built into a scratch directory here; this
host is not a runner) on `376e3a64`, which is main `5ad2fa0e` with these
changes merged, every row, 142:

| | first run (records) | second run (reads) |
|---|---|---|
| summary | 140 ok, 2 failed | 140 ok, 2 failed |
| whole run | 3100 s | 615 s |
| test binaries | 492 run | 0 run, 492 skipped |
| the 34 `test` rows | 1065 s | 20 s |
| slowest rows | "no Mesa reference in the artefact" 796 s, Mesa table 197 s, `test` PowerVR online 161 s | Mesa table 196 s, GC7000 table proof 154 s, PowerVR table proof 53 s |

The first run followed a change to `src/`, so every build was redone; an
earlier pair on `7020a32c` without a source change took 1325 s (test rows
545 s) and 755 s. The 796 s artefact row is not explained yet (99 to 154 s
in the other runs; a rebuild of the release archives is the guess, not
measured). The two red rows are the AM62P images (above). nextest found
one test that passed only when another test of the same process ran
first (`gl::shader::tests::a_refused_shader_online_logs_one_summary_line_and_no_source_chunks`,
fixed in `376e3a64`).

After step 4 (rows through a pool, input keys for the slow rows outside
cargo, the narrower test key), on this host restricted to 8 cores
(`taskset -c 0-7`, runner A's count), `tools/check.sh --jobs N --changed
origin/work/ci-fast` on `fc1bb2a6` (a change to `check.sh`, so every row,
143), 2026-10-12, every run green. This host has kache, a compiler cache,
in front of rustc and cc (`~/.cargo/config.toml`), so a build here is
faster than on a runner; cargo-nextest is not installed here, so the test
rows ran their binaries themselves.

| run | cache | whole run | test binaries | keyed rows |
|---|---|---|---|---|
| `--jobs 1` (target already built) | empty | 1174 s | 492 run | 11 run |
| `--jobs 2` | empty | 877 s | 492 run | 11 run |
| `--jobs 4` | empty | 593 s, 547 s (two runs) | 492 run | 11 run |
| `--jobs 4` | recorded by the run before, same commit | 87 s | 492 skipped | 11 not run |

The rows with an input key, before (`--jobs 1`, empty cache: the run
that recorded, and a second one) and after (read from the record): the
Mesa table 189 s and 195 s, the GC7000 table proof 156 s and 153 s, the
PowerVR one 57 s and 56 s, their ES 2.0 builds 37 s/38 s and 4 s/4 s,
"no Mesa reference in the artefact" 106 s and 8 s (the second run found
every archive built, with kache), the no-table and no-knob rows 0 to 2 s,
and three Python checks (16 s, 14 s, 3 s): each 0 s after, the log
printing `skip  <row> (passed on main fc1bb2a69)`. The first
recorded run did not let the next one skip the test binaries: their key
hashed the glmark2 corpus as it was before the run, which the run's own
glmark2 row then regenerated from a newer tree (the same bytes on every
regeneration since, checked); from the second recording on they are
skipped (the last row of the table).

"No Mesa reference in the artefact" builds 26 release archives, one core
each (`lto = true`, `codegen-units = 1`), and cargo builds one at a time in
one target directory: 731 s on runner A in the CI run of `5503e1c4`
(38148174637), 796 s once here. Since step 4 it builds them in 4 target
directories of its own at once. The row alone, cold (fresh target
directories, no compiler cache, 8 cores), the row's functions from
`fc1bb2a6` and from this change: 782 s before, 224 s after, the same
counts (controls 4800 and 1224 symbols, 24 products with 0) and the same
2.4 GB of target directories.

Step 6 (the slow one-test binaries), on this host, 2026-10-12, the same
binary built before and after each commit, warm build, load 5 to 35
from other agents (the load moves; each pair ran back to back):

| binary (feature set) | before | after | commit |
|---|---|---|---|
| usc_limits (PowerVR online), cargo test | 177.8, 150.6, 174.4 s | 101.0, 101.1, 102.5 s | `3351f98f` |
| usc_limits (PowerVR online), nextest | 89.6, 88.2 s | 48.7, 48.6, 48.8 s | `3351f98f` |
| stack_survey (GC7000 online), cargo test | 62.5, 57.6 s | 44.2, 36.0 s | `8ccc05ff` |
| stack_survey (PowerVR online), cargo test | 20.3, 17.2 s | 8.1, 8.1 s | `8ccc05ff` |
| es3_ubo (GC7000 online), cargo test | 33.5, 32.0 s | 31.9, 32.0 s | `c95a284c` |
| es3_ubo (GC7000 online), nextest | 20.3, 20.4 s | 5.4, 5.5, 5.4 s | `c95a284c` |

`usc_limits` was not short of threads: its survey decoded the same
groups again on every pass of a loop (`3351f98f` caches the decode).
Every test of `usc_limits` and `es3_ubo` holds one process-wide lock (the
compiler's scratch arena, the GL context), so under cargo test a split
runs no faster; under nextest each test is its own process.
`online_corpus` and `gc_const_map` (GC7000) are not split: each runs in
about 0.1 s on the 324 sources of `tools/shaders` (measured 2026-10-24).
They took about 33 s and 31 s while the Qt Quick 3D sources were in the
corpus (until #1509), most of it the GC7000 selection's dead-code pass on
their largest material shaders.

`tools/check.sh --changed` (the reads record, section 3.1) does not help a
shared-layer change much: `src/gl/draw.rs` and `src/shaderc/online/*` are
read by most rows; `src/vivante/*` reaches a subset; a document few. Plan sizes at `ab919063` (`YAKOGL_CHECK_PLAN=1
tools/check.sh <args> | grep -c '^plan'`, nothing built, 4-core host): the
full plan lists 540 rows, `--quick` 480, and `--no-clippy --changed HEAD`
with a `src/gl` change 501 (plus 40 clippy rows left to the nightly). The
counts move with every new row; re-measure them rather than trust these.

## 2. The four causes

1. **Serial test execution.** One core runs a 78 s corpus test while the
   other cores idle. The four `shaderc-online` rows alone are 55% of a run.
2. **The same work repeated.** Every run proves the precompiled tables
   deterministic (four rows, made twice and verified row by row), reproduces
   the Mesa table with `pco_shc`, builds the product archives for a symbol
   count, and runs every test binary, whether or not any input of that work
   changed since the last green run.
3. **One machine, one job, rows in sequence.** A run is one job on one
   runner. The two runners are the farm's worker machines, and the farm's
   agents compete for the same cores.
4. **Tests at `opt-level = 1`.** The dev profile is right for an edit loop
   and halves the speed of a compiler-heavy test.

## 3. The design

Three mechanisms, in the order they apply to a change. Each is exact: it
skips nothing a change can reach.

### 3.1 Run only what the change reaches (exists)

`tools/check.sh --changed <base>` runs the rows the change reaches. A row
runs when (a) the change touches a path the reads record says the row reads
(a directory it listed counts, so a new file in a directory it walks
reaches it), (b) the change touches the row's own definition (its
`check.rows` block, its script's header, its command, below), or (c) the
record has no entry for the row: a new row, a row that failed or was a gap
when the record was made, a row whose trace cannot be trusted, or no record
at all. There is no other map from paths to rows. On a pull
request the gate runs `--changed <merge-base with main>`; nightly on main's
tip it runs every row (not after each merge, and not again on a commit
that already passed one: the owner, 2026-10-25).

**The reads record** (issue #25328). The nightly on main runs every
process under `tools/reads/rowtrace.so` (`YAKOGL_CHECK_READS_RECORD`): an
LD_PRELOAD library that writes the files of the tree each process opens,
looks at (stat), lists and runs, and the words of each git command, one
file per process with its parent, each line once. The bash builtins of a
row's own shell are traced too: the whole run, check.sh's shells included,
is under the library. Each row writes into a directory of its own (its
shell sets `ROWTRACE_DIR`; outside the rows nothing is written). The test
cache skips no binary in that run, so a test row's record names what its
binaries read while they run (not the tree the cache's key lists); the
cache's own keys are made outside the trace. As a row ends,
`tools/check_reads.py reduce-row` gives it, if it passed, the files its
processes read, the directories it listed, the paths it looked for and did
not find, and the pathspecs of its `git ls-files` runs and of its
`git grep ... -- <pathspec>` runs (the contents under them: check.sh's
`tools/check_rows.py` greps `*.rs` at each start, which counted as every
file before), and its trace is removed; at the end `merge` makes `record.json` of the rows' records (the
artifact `gate-reads`, never committed). A run that did not reach its end
(a timeout, a cancel) folds its finished rows into the previous record
(`tools/ci/fold_reads_record.sh`, `tools/check_reads.py fold`): a row that
passed has its new record; a row that ended otherwise has none; a row that
did not end keeps its previous record only when main's change since that
record reaches neither what the row read nor its definition. The result is a
record of the cut run's commit, marked `"folded": true`, and it is used like
any other. The workflow does this after the gate log's upload and within a
time limit, since a cut job's last steps get only a few minutes; on any
error it publishes no record, and the previous one stays the newest. The
first design reduced one trace of the whole run
at its end, and the first two nightlies with it (2026-12-07, timed out at
5 h; 2026-12-08, its runner lost at 2 h 20 min) left no record. A pull request's run fetches
the newest such record (`tools/ci/fetch_reads_record.py`: of a run that
succeeded or failed, or of a cut one when the record has the mark; a partial
record without it is skipped) and `--changed`
reaches a row by what it read, each path of the pull request's diff taken
against the record's commit:
a document reaches the rows that read it, and a change of `src/gl` reaches
the test rows that compile it and no tools row. A path that did not exist
at the record's commit (the pull request adds it, or main added it since)
reaches the rows that list its directory, that looked for it by name, or
whose `git ls-files` pathspecs match it, and also the rows that read a
file main modified since the record whose text at the merge base names
it: a whole word of its path or its basename; for a Python file or a Rust
file cargo takes as a target also its stem (`import` and `--test` name it by
that); for any Rust file its module name (the stem, or the directory of
`<dir>/mod.rs`), but only in a Rust file of its own directory or of one
above it, where the `mod` that resolves to it is. Any other stem is an
ordinary word: by the stem of `cases.tsv` a pull request that added one
record slice reached most of the rows, and so did, by that of
`h618_display_chain/tests.rs`, one that changed a display driver. Main's change since the record reaches no row otherwise; a row
that started to read an existing file through that change is not seen
until the next nightly's record, the trade-off of not running every row
main's change reaches. The record does
not answer, and the row runs, when the row is
not in it (new; failed or a gap in that run; or its own program is not
among its reads, so the trace cannot be trusted), or when its definition
differs from the record's commit's script (`script_rows_changed`, the
rows' definitions only: machinery that changed on main since the record
changes no row's reads). A row's definition there holds the functions of
the gate the row's shells ran in the recording run (`fns` in its record:
`run_row` writes each function that runs under the command, by a `DEBUG`
trap with `set -T`, issue #30781), not every function a word of its
command's functions names. The words named too much: `cargo_test`'s text
`"skip ..."` named `skip`, which reaches `report_row`, and main's change of
one line of `report_row` (e1b4b3593324, which no row runs) left the record
of 2026-12-20 answering for only a small part of its rows. With the functions it
ran, a row runs the same commands when they, its command, its environment
and the values they name are the same. A function only some runs call (as
`order_runs`, for a changed test) is not in the set; main's change of it
reaches no row by itself, as for a file. A record without `fns` (made
before) defines a row by its words. Every row runs when there is no record, when the
pull request's own diff changes the machinery (the parts of `check.sh` no
row's definition holds, below: the rows' shells run that code without
reading a file, so no record names it), or when the change adds a path
`.gitignore` ignores (no trace sees a build reading it). A new target cargo
would find in `tests/`, `examples/`, `benches/` or `src/bin/` (cargo's
discovery is not traced) reaches the rows that built every target there
(they read the roots of two or more: a whole-suite or `--all-targets`
build); the row that builds just that target is new and runs anyway. A new
`Cargo.toml`, `Cargo.lock`, `build.rs`, `src/main.rs` or `src/lib.rs`
reaches the rows that read the package's `Cargo.toml`. The log says `check.sh:
reads record of <commit>: N row(s) answer by what they read, M of them
reached; K added path(s) cargo would find as a target`.
`tools/check_reads_selftest.sh` checks the library, the record and the
plan, a reached and an unreached row for each rule, the #25243 case among
them.

**A Python import is not a listing** (issue #35151). Python's import system
lists every directory of `sys.path` it searches and takes from the listing
only whether the module's name is there, so a script that imports a module
from `tools/` looked as if it read the names of `tools/`, and any file added
there reached its row. The library tells the two apart by the Python code
that is running when the directory is opened: a listing by the import system
is not in the row's `dirs`, and the names it was asked for are in the
record's `imports` (`tools/json`), found there or not. A path the change adds
or removes reaches the row when it gives or takes one of those names: the
module's file (`tools/json.py`, a `.pyc` or `.so`) or the package's directory
(`tools/json/`), so a new module that shadows an imported one is seen. The
script's own listings (`os.listdir`, `os.scandir`, `glob`, `pathlib`) reach
the row by any new name, also in a directory it imports from, and so does a
listing the library cannot tell. A record made before the field has the
directory among those listed, and its rows are reached as before until the
next recording run.

**A manifest or a build script's file** reaches a cargo test row only when
it changes the row's build (issue #35151). Cargo opens every `Cargo.toml` of
the workspace and `Cargo.lock` for any build, and a file that build scripts
include (`src/shaderc/mali_snir_cfg.rs`) is read by every build: as ordinary
reads they sent an edit of one manifest to every cargo row. So for a row
whose command is `cargo_test` or `every_declared_test`, with no environment
of its own, the record keeps them apart (`cargo` in the row's record): the
row's `cargo test` arguments, the manifests and the lock file that only the
row's cargo opened, the missing paths only it looked for to find targets,
and the files that only build scripts read. A manifest that another program
of the row reads (a script, the test binary, a cargo the test binary
starts) stays an ordinary read and reaches the row as any file does. When a
change touches a row only there, `tools/check_reads.py plan` compares the
merge base (a copy made in `build/check`) with the work tree:

- cargo's unit graph for the row's own arguments (`--unit-graph`): every
  unit's package, target, features, profile and dependencies. A changed
  dependency, a feature the row's set turns on, a profile or a new target of
  the row's package differs here;
- of each changed manifest of a package in that graph, and of the
  workspace's root, what the graph does not hold: the package's fields,
  `[lints]`, the targets' settings and the names of the features (a name
  gone or new changes the `unexpected_cfgs` warnings, and a warning fails a
  row);
- of a changed `Cargo.lock`, the entries of the packages in the graph;
- when a file only build scripts read changed: the row's build scripts,
  built and run on both sides, each script's standard output and the files
  of its `OUT_DIR`, which is all a dependant sees of a build script.

All equal: the row is not reached. Any difference reaches it, and so does a
comparison that cannot be made: cargo fails on a side, the toolchain refuses
the unstable `--unit-graph` (a stable cargo takes it because the call for the
graph, and no other, gives cargo `RUSTC_BOOTSTRAP=1`, which the compiler it
asks does not see), a manifest does not parse, a build script did not run, and any
other error on the way (a unit graph of a shape the code does not know, a
`cargo` field of the record that is no such record, a file that cannot be
written or read): no error of the comparison ends the plan or leaves the
row out. For the case that the plan itself ends early, it writes a row's
`valid` last, after its `want`: a row is then unanswered and runs, never
answered as not reached. The unit
graphs are one cargo run a side for each feature set, whatever the number of
rows. The build scripts' runs cost more (some compile C), so one plan gives
them a time limit and spends it on the feature sets with the most rows
first; the rows of a set not started within it are reached. A build script
that compiles C into `OUT_DIR` names its object files by the checkout's
path, so its output differs between the two trees and its rows are reached
by a change of its inputs, as before (the V3D and PowerVR builds).
A record made before the field has the manifests among the row's files: its
rows are reached as before, until the next recording run. `fold` asks cargo
nothing: a row whose cargo main's change touches is not kept. Such a row
still runs in the nightly, and in the push run when the landings change its
build. The log's line is `cargo <rows> <same> <seconds>` in plan's output;
why a row was reached through its cargo is on standard error.

**A change confined to `tests/`** builds, lints and runs, in the cargo
test rows it reaches, only the integration test targets it reaches
(`tools/check_tests_reach.py`): a changed `tests/<name>.rs` is the target
`<name>`; a changed module or file under a `tests/` subdirectory reaches
every target that pulls it in (`mod`, `#[path]`, `include!`) or names it,
a fixture the targets that name it. A row narrows so when the change
reaches it only through paths under `tests/`; a row it reaches through
another path, or a fixture the script cannot place, runs every target. The
whole-directory V3D row (`--tests` with the `gpu-v3d` feature set) does not
narrow to targets; a function that runs a root target says so with
`tests_row <target>`. The log says `check.sh: tests: targets ...`. The
nightly run on main is the backstop.

**A change of `tools/check.sh`** runs the rows whose definition it changed,
not every row (issue #25313: 36 of 53 slow every-row pull request runs had
`tools/check.sh` among their reasons, 27 as the only one). The merge base's
script and the pull request's each list their rows' definitions
(`YAKOGL_CHECK_ROW_DEFS=1`): a row's label, its command, `uses`,
`rowkey`, `needs` and `tests_row` lines, the environment it starts in, the
functions its command names and every function those name, and the values
of the variables those functions name. A row is run when it is new or its
definition differs. The rows whose program names `check.sh` (the gate's own
self-tests among them) always run. Every row runs when the change is
outside the row definitions: a function no row's closure holds (`step`,
`run_row`, `wanted`, the pool), a statement of the set-up (above the line
`# ==== the rows ====`, comments aside), a statement below it that changes
the shell (`cd`, `exec`, `trap`, `umask`, `ulimit`, `set`, `shopt`,
`source`); and when the merge base's script cannot list its rows (from
before this rule) or a label is not unique. The log says
`tools/check.sh changed the definition of N row(s)` and names them, or
`every row: tools/check.sh (outside the row definitions: ...)` with the
parts. `tools/check_reads_selftest.sh` pins the rows a definition change
runs. Listing the rows
takes about 7 s per script. The nightly run on main runs every row: the
backstop for a program that reads `check.sh` through another one.

**A change of only rows** (`check.rows` files, or row definitions in
`tools/check.sh`, and nothing of the engine) runs exactly the rows it added
or changed, the rows whose program reads `tools/check.sh`, and the rows
that read the changed files. It is the same comparison as above: the merge
base's script lists its rows with the merge base's `check.rows` files and
script headers (`YAKOGL_CHECK_ROWS_AT`), the pull request's script with its
own, and a row whose label, command, `uses`, `rowkey`, `needs` or
environment differs is run; a `check.rows` file the collector refuses, on
either side, is every row. An engine change in the same diff wins: every
row. Another path of the same diff keeps its own reach (the rows the reads
record says read it). The log names why: `changed the definition of N
row(s) (only row definitions changed in: <paths>; ...)`. Such a run needs a
reads record: without one every row runs, as for any change. The rows a
definition-only change leaves out (neither changed nor reading what it
changed) run in the nightly gate on main, which runs every row.
`tools/gate/change_selftest.sh` checks it on this tree's own rows: one
row's feature list (#23638's shape) runs that row and the gate's
self-tests and nothing else, a set-up statement runs every row, and a diff
that also changes `docs/ci.md` still runs the row that read it.

A block's `row:` line is the row's label: a kind padded to eight columns
and a text, or, with `kind: none`, the whole line (`cargo fmt --check`, the
rows of the top `check.rows`): a label is the row's name in the reads
record and in the times, so a row that had no kind keeps its name.

A row that runs one tracked script is declared in that script's header
(`# gate-row: <key>: <value>` lines, the keys of a `check.rows` block), not
in a `check.rows` file, so two pull requests that add two tools do not edit
one shared file. A row whose check is more than one command is such a
script of its own, under `tools/gate/rows/`. A change of the script, its
header included, reaches the row: the row reads its script. That is
why the keys only a header has are not part of a row's definition:
`gap-unless: <command>` (the row is a gap, with the command's output as its
text, unless the command exits 0 when the row is planned) and
`rows-from: <command>` (one row for each
word the command prints when the rows are listed, the word in place of
`{}`; when the command fails, one row that runs it, red with its output).
`quick: no` (the row is not in `--quick`) is a key of any row; the
definitions of the two scripts are listed in the same mode.

The feature sets the whole suite runs in are declared too: a block
`suite: <features>` in a `check.rows` file (the top one holds them).
`tools/check.sh` makes each set's `clippy` and `test` rows itself, in the
order of the blocks, because what they build depends on the run (the
targets a change of `tests/` reaches, the targets an earlier row of the
run already ran); the first block is the set of `--quick`. They are the
`CONFIGS` of the sections below.

A row that runs root test targets from a script names them in `tests:
<target>...` (`tests/<target>.rs`): `tools/check.sh` cannot see a `--test`
in the command, and a change confined to `tests/` narrows those rows to the
targets it reaches (the corpus rows, `tools/gate/rows/tools-glmark2-corpus.sh`
and `v3d71-corpus.sh`).

**A test that reads a corpus outside git** (glmark2's shader texts,
`GLMARK2_CORPUS` or `build/glmark2-host/shaders`, and glmark2's own files,
`GLMARK2_SRC`: GPL-3.0 text, never committed) is `#[ignore = "needs the
glmark2 corpus: ..."]` and fails when it runs without one
(`tests/v3d_glmark2_words.rs`): the ordinary test rows report it as ignored,
not as passed. The row that generates the corpus is the one that runs them
(`tools/gate/rows/tools-glmark2-corpus.sh`, issue #33913): it runs every root
test target that reads the corpus or glmark2's files, each in the feature sets
of its header, with `--include-ignored` and with `GLMARK2_CORPUS` and
`GLMARK2_SRC` set, and it fails on a failed test and on a target that ran no
test. Its `tests:` line names the targets, and the row fails when that line
and the list it runs differ; a new test that reads the corpus is added to
both. The V3D 7.1 corpus row does the same for
`tests/shaderc71_glmark2_corpus.rs`. No declaration says what reaches the row:
it builds each back end's library and those test targets, so the reads record
names the compilers' sources and the tests' files, and a change of either runs
it under `--changed`. It costs a pull request little: the targets are built in
their feature sets' own target directories, which the sets' test rows of the
same run build too.

A row that belongs to one state of the host says `plan-if: <command>`: it
exists when the command exits 0 where the rows are planned and is not in
the plan at all otherwise (the reference build of
`tools/gate/rows/v3d-mesa.sh`, which `MESA_V3D_TREE` replaces). `needs:`
names a file by one of the gate's paths as `$ZEPHYR_WS`, `$GLMARK2_SRC`,
`$MALI_CSFFW` (the firmware file) or `$DEQP_STAGE1` (the i.MX8M dEQP stage 1;
these two are the variable, or the dependency layout's place), in the line
and in the command's words. The names are the `ROW_PATHS[NAME]=` lines of
`tools/check.sh`, and `tools/check_rows.py` refuses a row that names another.
`a|b` is either of two
files, and a second `needs:` line is a second file with its own text (the
images that embed the Mali's firmware).

The rows the test files declare (`//! gate: test ...`) and the rows of the
self-tests no row names are planned by the same loop of `tools/check.sh` as
the rows of the `check.rows` files: `tools/check_rows.py --test-blocks` and
`tools/check_selftests.py --blocks` print them in the form of `--blocks`.

A row that makes what other rows read, and has no reason to run without
them, says `for-readers: <lane>` (a lane it writes): it is planned just
before the first row of the plan's order that reads the lane (`uses:
r:<lane>`), when that row runs, and not at all in a plan with no
reader (the tier tables, `tools/gate/rows/precompile-tier-tables.sh`, for
the rows that build with `YAKOGL_PRECOMPILED_TABLE`). `@tree/` in a command
word is the checkout's path and a slash.
A row's script shares the gap marker and the pruned directories with
check.sh through `tools/gate/lib.sh` (`row_gap`, `row_private`), and
check.sh's `cargo` and its target directories through
`tools/gate/cargo.sh`. The merge base's script, listing its definitions,
sources the merge base's copies of these two files, so a change of them is
a change of the definitions or of the machinery, as the same edit inside
check.sh is.

check.sh itself is short: its arguments, the order of its parts and the
rows that are not declared. Its machinery is in parts by concern,
`tools/gate/<part>.sh`, each loaded where the line `gate_file=<part>; eval
"$GATE_PART"` stands in check.sh, as if its text stood there. A part is
check.sh to every rule about it: the definitions are read from the script
with each part's text in the place of its line, so a change of a part
selects the rows whose definition it changed, or every row when it changes
the machinery, and text that moves between check.sh and a part changes
nothing. A change of a part whose definitions cannot be compared is every
row. The readers of check.sh's text (`tools/check_selftests.py`, the
self-tests that take a function out of it) read the parts with it.

The parts, in the order check.sh loads them, after its arguments:
`run_dirs.sh` (the run's
directories, the pruning of a row's builds; it loads `lib.sh` and
`cargo.sh`), `log.sh` (the log's entries, `gap`, a self-test's row),
`change.sh` (what `--changed` reaches), `select.sh` (which
rows of the plan run), `times.sh` (the rows' times, the watch of a row
that stopped), `pool.sh` (`--jobs`, the jobserver, the compilers' memory),
`declare.sh` (`uses`, `rowkey`, `needs`, `weight`, the lanes), `step.sh`
(`step`, the row and its end), `defs.sh` (the rows' definitions),
`keys.sh` (the input keys), `tests.sh` (`cargo_test`, the test cache, the
tree key), `order.sh` (the runs in another order), `summary.sh` (the end
of the gate), `modes.sh` (the modes that run one piece and exit). Among
the rows, the functions the declared rows name: `mali.sh`, `artefact.sh`
(the release archives' rows), `declared.sh` (`declared_rows`), `zephyr.sh`
(the images).

It verifies the same as running every row because a row's verdict depends
on its definition and on the files it reads, and the diff changed neither
for any other row: their definitions are byte-equal on both sides, and the
diff touched no file but the definitions, which only the rows that read
`tools/check.sh` (they run) read. The parts that are not one row's — the
set-up, the pool, `step`, `wanted` — are the engine, and a change there
runs every row. What this does not see (a program that reads `check.sh`
through another script) the nightly's full run on main catches.

How often it applies, measured on main's history from 2026-12-07 00:19 to
2026-12-08 07:52 UTC (527 commits, the window after rows moved into
`check.rows`, issue #25328): 36 commits (6.8 %) touched `tools/check.sh` or
a `check.rows` file; 4 (0.8 %) touched nothing else (3 only
`tools/check.sh`, 1 `tools/check.sh` and `tools/check.rows`, none only
`check.rows` files). The other 32 also changed code or tests, which reach
their rows by what those rows read. So the rule cuts every-row runs for few
diffs, but each of those was a full run before (#23638 changed one row's
feature list and ran every row). `tools/check_reads_selftest.sh` pins
the cases: a changed row runs, and an engine change runs every row.

### 3.1a Clippy runs nightly, not on pull requests (2026-11-13)

The owner decided: a pull request's gate passes `--no-clippy` and runs no
clippy row. Measured on run 43372841985 (scope "all"): 242 rows, 14,851 s
wall, rows summing to 41,723 s, of which the 38 clippy rows are 8,135 s
(20%; `host-test,gpu-powervr,shaderc-online,precompiled-shaders` alone
2,287 s), because clippy is a type-check build per feature set that the test
build of the same set cannot reuse. `cargo fmt --check` (10 s) and every
test row stay on pull requests.

- `tools/check.sh --no-clippy` (or `YAKOGL_CHECK_NO_CLIPPY=1`) leaves out
  every row whose label starts with `clippy`. The summary counts them apart
  ("N clippy rows left to the nightly"); they are not skips of `--changed`
  and not gaps, so a pull request's green is still "0 failed, 0 gap(s)".
  `--quick` keeps its rows unless the flag is given.
- `gate.yml`: the `pull_request` and `push` runs pass `--no-clippy`; the schedule
  (02:00 JST) and `workflow_dispatch` runs do not and run every clippy row.
- Agents still run clippy on the crates they touched when it is quick.

#### The nightly: a red one is a fix task

Built (2026-12-02): a red gate run on main opens a fix issue by itself.
Clippy lands on main unchecked, rows that a pull request's `--changed` did
not reach run only on main, and a red run there must not wait for someone to
look at the Actions page.

1. `gate.yml`, job `red-main`: `needs: check`, `if: always() &&
   (needs.check.result == 'failure' || needs.check.result == 'cancelled') &&
   github.event_name != 'pull_request' && github.ref == 'refs/heads/main'`.
   It runs after any run on main whose `check` job failed or was cancelled
   (a job cut at its time limit is `cancelled`): the nightly, a dispatch on
   main, a push run (section 10). A pull request's ref is `refs/pull/N/merge`, so
   no pull request's run reaches it. It is a job of its own, not a step of
   `check`, because GitHub grants a token's permissions per job: `issues:
   write` (with `actions: read` and `contents: read`) is given to this job
   alone, which runs only the script, on a GitHub-hosted runner, so the
   `check` job of a pull request never holds a token that writes issues, and
   no self-hosted runner waits for it.
2. `tools/ci/red_main_issue.py` (run with `python3 -I`) reads the artifact's
   `build/gate-ci.log`: the rows `report_row` of `tools/check.sh` printed as
   `FAIL  <label> [Ns]` or `FAIL  <label>: N warning(s) [Ns]`, and its `gap`
   rows (a gap is not a pass); a `FAIL` line inside a failed row's output
   (a self-test's own check.sh) is not a row. With no row in the log (the
   job failed before check.sh), it names the run's failed steps. It finds
   the last green run on main of the workflow that is running (`gate.yml` here)
   and lists the commits from that
   run's commit to the failing one. For the nightly and a dispatch only those
   two count as green: a green push run did not run every row.
3. If no issue labelled `nightly-red` is open, it opens one titled `main
   red: <rows>`, labelled `nightly-red` and `bug` (the farm reads open `bug`
   issues as fix tasks, CONTRIBUTING.md), and makes the label if the
   repository lacks it. On an open one it comments with the run URL, the
   rows and the commits, unless a report it wrote there (a comment or the
   issue's body) is of a run that failed the same way: the same workflow,
   cut at the limit or not, and the same failed rows and gaps, or failed
   steps when no row is named. Then it adds no comment and updates that
   report's last lines: the newest run and how many runs failed that way.
   It knows its reports by a marker on their first line and edits none but
   those of `github-actions[bot]`; when it cannot read the comments or
   update the report, it comments. Two runs that end at the same moment
   can both find no report and both comment (with no open issue, both open
   one), or both update one and count one run less; no new way of failing
   is lost.
4. One notice per red episode: the new issue. Nobody is named to be
   notified, so neither the issue nor a comment mentions anyone, and an `@`
   taken from a commit subject or the log is defused. The episode ends when
   the fix's pull request closes the issue; the next run on main proves it
   (a red nightly is run again, step `seen`), and the next red run after that
   opens a new issue.

Every network call of the script goes through one function (`Api.http`);
`tools/ci/red_main_issue_selftest.sh` replaces it and runs the cases under
`tools/testdata/red_main/`: no open issue (one is opened), an open issue
(a comment, no second issue), a green run (no call), and a log with two
failed rows (both named, an inner check.sh's FAIL line not). Each case is
one JSON file (its job status, gate log, API responses and expected calls):
JSON needs no licence header, and a change to the script or its cases
reaches the rows that read them (the self-test's row, through
`tools/check_selftests.py`) and not every row.

The nightly full run on main stays the proof of the whole; it is also the
run that writes the caches, so the next day's pull requests start from it.

### 3.1b A pull request's run stops starting rows at the first failure (2026-12-22)

The owner decided: a pull request's gate passes `--stop-at-failure`. Once
a row has failed (a failure or warnings; a gap is not one), no further row
starts. The rows that run at that moment end. Each row left is printed as
`left  <row> (not started: a row failed, --stop-at-failure; not run, not a
pass)`, the summary counts them ("N rows not started after a failed row")
and names every failed row again (`check.sh: failed: <row>`).

Why: a failed run is red whatever its other rows say, and its author can
do nothing until it ends. On the pull-request runs of 2026-12-21 failed
runs were common, and a failed run went on for most of its time after its
first failed row had ended (the medians: the header of
`.github/workflows/gate.yml`). The price is a second
failure with another cause in a row that was left: it shows only in the
next run. The nightly and a run by hand do not pass the option and run
every row, so main's record of every row stays whole.

`tools/check_pool_selftest.sh` pins it on the pool's demo rows, one row at
a time and with a pool whose next row waits for the failing row's place.

### 3.2 Never redo work whose inputs did not change (new)

**Test binaries.** cargo already rebuilds only what changed. The gate
extends that to running: a test binary is not run again when the same
binary already passed on main with the same arguments, in the same
directory, under the same environment and in the same tree.
`cargo test --no-run --message-format=json` names the executables; for
each one the gate hashes together the binary (sha256 of the file), the
arguments it gets, its directory, the row's environment key (the
toolchain, the dependency layout's tool ids from `tools/cts/deps-env.sh
--check`) and the tree key (next paragraph). A hash that passed on a
green run of main is a pass, recorded as
`$CARGO_TARGET_DIR/../test-ok/<hash>`; any other hash runs. A change to
any file of the tree, a source, a test, a tool or a document, changes the
tree key and with it every binary's hash, so every binary of the rows
that run is run: which rows a change needs is decided by `--changed`
(section 3.1), not by this cache. The record is written only by a run on
main (never by a pull request's run), so a pull request can only reuse
passes of what is already on main.

**The tree key.** What a binary opens while it runs is part of its key
too. The key holds the whole tree: git's listing of the index and every
file changed or added in the working tree, by content (`test_tree_key`,
`tools/gate/tests.sh`), and the generated glmark2 corpus outside git. So a
recorded pass is found again only in the same tree: for the binary that
two rows of one run on main both build, and in a run of the same tree
again. No list says which files a test reads, so a test that reads a
new path edits nothing, and no row checks such a list.

Until 2027-01 the key held a hand-kept list of those paths
(`tools/gate/tests.sh`), a scanner of the test code checked the list, and
the reader inventory held each path literal against it. A correct new test
that read a new path turned those rows red on main (7d7494015 and
1c459e043 on 2026-12-31). What the list could buy was a pass found again
across commits that left the listed paths alone. In the window looked at
it found none: the gate runs of 2026-12-30 to 2027-01-01 that published
their summary (`gate-summary` notices) were 25 pull-request runs, which
skipped 0 of 69,692 test binaries, and 16 push runs on main, which
skipped 11,471 of 110,618 (10.4 %). The push runs' skips are taken to be
of the first kind, the same binary in two rows of the run that records
it. That is inferred, not read from the runs' logs: the last green
`gate.yml` run on main, the only kind a machine image keeps entries from,
was on 2026-12-22, and 621 of the 2,278 commits on main since then
changed a listed path, so no earlier run's entry could match. The window
therefore does not show what the list would have found with main green
day after day: then it could have skipped binaries across commits, and
the whole-tree key does not. The whole-tree key keeps the skips inside
one run and needs no list. A key from the reads record (section 3.1) was
the other candidate; the record is one set of paths for a row, not for a
binary, so a row the change reaches has a changed path by definition and
its binaries would all run, and the binary two rows share would be found
under neither row's key.

**Non-cargo rows** with a slow run get an input key (`rowkey` in
`check.sh`, step 4): the files the row reads (git blob ids, and the
content of what is changed in the working tree), the bytes of the programs
it runs and of what it builds and reads (with every shared library they
load: glslangValidator is a front end to libglslang.so), the toolchain,
the environment, the row's command and the text of its shell functions.
Each input set was measured with strace, not only read from the code. The
keyed rows: the four table proofs, the Mesa table, the three release
archive rows, and three Python checks. The archive rows also check cargo's
dep-info against their key on every build, so an input added outside the
key fails the row instead of being missed. The record is
`$TEST_OK_DIR/rows/<key>` (next to the test binaries'), written only on
main; a hit prints `skip  <row> (passed on main <commit>)` and the output
the row printed on main, and the summary counts it as "not run (passed on
main)". A row whose inputs cannot all be named has no key and its comment
says why: the Zephyr images (the west workspace and the SDK are outside
the checkout), common-tally (it runs board.sh, which runs cargo and git
over the checkout), the board.sh self-test (not traced). The other rows
take about a second.

Both caches live on the runner (`~/.cache/yakogl/`), next to the cargo
target directory that already persists between runs. A cache entry is a
claim about identical inputs, so there is no staleness; a wrong entry can
only come from a wrong key, and the key is printed next to each skipped
row (`skip   test ... (passed on main a1b2c3d4, hash 9f...)`), so a skip is
visible and attributable.

### 3.3 Run the rest in parallel (new)

**Inside a row.** The test binaries of one `cargo test` row run
concurrently: the gate runs the executables itself (from the same
`--message-format=json` list), N at a time (N = cores), each binary's own
harness threads as today. A row's wall time becomes its longest binary
(78 s) instead of the sum (365 s). On a host with `cargo-nextest`
(0.9.148 on runner A and runner B, in `~/.cargo/bin`), a row runs its
binaries through `cargo nextest run` instead, which runs every test as
its own process, so a binary's tests spread over the cores too. A host
without it (a developer's machine) uses the gate's own runner. The hash
cache comes first in both cases, and the runner is part of the key. The
rows that read libtest's output (the knob tests by name, the V3D count,
the PowerVR pool) always use the gate's own runner. Measured once each
on this host, no cache: the GC7000 online row 44 s (own runner) and
52 s (nextest); the PowerVR online row 136 s and 97 s, because nextest
splits `tests/usc_limits.rs` over processes.

**Across rows.** `check.sh --jobs N` (`YAKOGL_CHECK_JOBS`, step 4) runs up
to N rows at once, each in its own process with its output in files, and
prints them in the script's order, so the log reads the same with any N
and a red row's output stays under its FAIL line. cargo serializes builds
on its directory lock; what the pool must order is a path two rows leave
different, so a row that shares one names it (`uses w:NAME` / `r:NAME`):
an uplifted binary or archive rebuilt per feature set, a generated table
another row reads, a scratch directory, and the checkout itself for the
rows that edit it. The list is in `check.sh`; one entry was found by the
strace survey (yakogl-precompile's tests write fixed paths under
`build/test-tmp`). The CI runs as many jobs as cores (`gate.yml` sets
`YAKOGL_CHECK_JOBS` from `nproc`), and the pool also bounds the rows by
the cores they use: each row has a weight, and the rows at once weigh at
most the cores (`YAKOGL_CHECK_POOL_CORES`, default `nproc`). A whole-suite
test row weighs a quarter of the cores, a Zephyr image row 2, a row whose
block or `weight` line says so its number, every other row 1 (`check.sh`,
"The pool", has the measurements). So on 8 cores four whole-suite rows
run at once, as with the 4 jobs before (4 jobs took half the time of 1,
section 1), and the one-core rows after them run 8 at once, not 4: with
4 jobs, half the cores were idle for about 3,500 s of a 4,742 s full gate
(issue #25313). The pool starts rows in the script's order and no row
passes one that waits, so a heavy row is never starved. Each row's line
of `build/check-times` gives its CPU seconds (`cpu_s`), to check a weight.

**Compiler slots.** Every compiler cargo starts (rustc, clippy-driver)
goes through `tools/check_rustc_slot.py` (check.sh sets it as
`RUSTC_WRAPPER`), which waits until the compilers' memory budget has room
for it. The budget is `MemAvailable` at the start less 2048 MB kept back
for the test binaries, cargo and the shells (`YAKOGL_CHECK_MEM_BUDGET_MB`
sets it). A compiler books what its class needs: the classes are a table
of measured peaks in the wrapper, with a quarter on top (the library's
unit-test binary, the library, the archive, a test crate, a build script, a
registry dependency, any other crate), in 128 MB units, each a flock(2)
lock, so a killed compiler frees its units. The wrapper measures each
compiler with its children (the linker); a compiler above its class is
named in its row's output and in the summary (in the CI a notice,
`gate-over-class`), which say to measure the class again, so the table
cannot rot. It fails no row: the compile is right, and the change under
test is seldom the one that made the crate grow.
Every compiler's line (wait, time, peak, class) is in
`build/check-times/<pid>.compilers.tsv` (the CI artifact). Without the
bound each cargo starts one compiler per core: on 2026-10-13 runner C (16
threads, 16 GB, no swap) ran about ten clippy-drivers of 1 to 1.6 GB under
four rows, ran out of memory and hung for two hours. The run prints its
budget on its first line.

The compilers hold the slots, never the rows (issue #25313). Until then a
pool row held a jobserver token for its whole life: 4 rows, 3 tokens, and
the cargo that compiled had no token to spare, so it ran one rustc on one
thread while the other rows waited for its lock on the shared target
directory or ran tests. The gate compiled on one core of eight. Now
check.sh's GNU make jobserver (a FIFO in a directory of its own under
TMPDIR, or /tmp when TMPDIR is inside the checkout) holds one token per core and is only for the compilers' threads
(cargo `-j`, rustc's parallel code generation), and each feature set builds
in a target directory of its own under `$CARGO_TARGET_DIR/set/` (tools/gate/cargo.sh,
`cargo_build`), so rows of different sets compile at the same time and rows
of one set share their units. A compiler that waits for memory lends its
token back meanwhile. Each row prints under its line when it started and
ended, how long it waited and what its compilers did, and
`build/check-times/<pid>.tsv` (in the CI artifact) has one line per row in
the order the rows ended.

A row with no progress is named while it runs. The log prints rows in the
script's order, so one row that never ends stops the log. PR #25319's
gate (run 47630483538) printed nothing for 3 h 56 min until the job's
limit: the pool self-test's nested check.sh had kept the outer run's
slots' wrapper as its inner wrapper, so a compiler waited for the slot
its own wrapper held. That is fixed (check.sh does not wrap the wrapper,
and a wrapper started under itself stops with the reason). Now a watcher
prints `check.sh: no progress for Ns: row N "<label>"` with the row's
processes when none of the row's files changed for
`YAKOGL_CHECK_STALL_S` seconds (default 900), and again each time that
long passes. It only reports.

The CI machine is 8 vCPU / 12 GB (connected's project settings for yakogl,
`[environment.ci]`; `tools/env/yakogl-gate.yaml` counts it against its host),
about 11,100 MB available at the start, so the compilers' budget is about
9,000 MB. The size stays 12 GB because the hosts'
real memory is the limit: on 2026-11-14, 39 CI machines filled every host
(the four hosts had 0, 3, 7 and 14 GB free). A bigger machine adds no cores
to the farm, it only lowers how many run at once; the two 15 GB hosts cannot
hold a 28 GB machine at all. The job count
(half the cores, 4 on 8) is set by the job's first step in `gate.yml` from
`nproc`.

The FIFO is not under the checkout. On 2026-10-18 (run 39062794102) seven
V3D test rows were red with rustc's "failed to connect to jobserver" for a
`build/check/tests-<pid>` path of a pid that was not the run's. Observed: a
`check.sh` of a cancelled run still alive, its `tests-<pid>` directory gone,
and the warning stored by cargo in the shared target directory (replayed to
every build of a fresh unit). Inferred, not observed: the next job's
`git clean -ffdx` removed that orphan's FIFO. The fix: the FIFO lives in its
own directory under TMPDIR (locked for the run's lifetime, swept by the next
run only when the lock is free), and the outermost run removes the stored
warnings before its rows; a build that still cannot open its jobserver
stays a red row. A TMPDIR inside the checkout (a self-test row's, passed on
to a check.sh the self-test starts) is not used for it: the FIFO goes under
/tmp (issue #25435). The other directories a run makes (a self-test row's
TMPDIR, the host-replay self-test's output) are made by mktemp for that
run, so two runs in one checkout never remove each other's.

**Across machines.** When one machine is not enough, the workflow splits a
run into shards (one job per scope class: `pvr`, `vivante`, `v3d`,
`precompile`, `tools`, `images`), each a `check.sh --shard <class>` on its
own runner, and a last job joins the summaries. More runner capacity is a
matter of registering more runner instances: a machine can run several
(one per directory).

**Beside the farm.** connected runs its agents at nice 10 / CPUWeight 20
by default, and the runner units will be set below that. So a gate run
on a busy machine is slower by design, and the gate makes up for it by
doing less and running in parallel.

**The runners (2026-10-14).** `gate.yml`'s `runs-on` names the label
`yakogl-gate`, which runners A, B and C all carry, so a run takes
whichever is free. From 2026-10-12 to 10-14 the gate ran on runner C alone
(label `gate-primary`), to keep it away from farm agents; on 2026-10-13
runner C hung out of memory (section "Compiler slots") and every pull
request queued behind it for hours. A slower runner is still a runner
(user, 2026-10-14): the compiler slots keep a run inside the host's
memory, and the farm keeps priority through CPU weight (above). GitHub
has no priority among runners, so the faster one is not preferred.

Runner C is a mini PC (Ryzen 9 5900HX, 8 cores / 16 threads, 16 GB,
Gentoo, no swap). Measured there on 2026-10-12, every row: 2009 s cold on
its first run (five rows red for the host, since fixed: the table proofs
needed the library's `.rmeta`, #222, and a glmark2 tree copied with two
directories missing) and 1900 s green on main `bf6c98ca6` (run
38248051277, 144 ok, the cache-writing run); runner A's run of the same main
took 2261 s. A document pull request's gate took 4 s there (#225).

### 3.4 Make the slow tests faster

- `[profile.test] opt-level = 3` (inherits dev otherwise): about 2x on the
  compiler-heavy tests, measured above. Debug assertions and overflow
  checks stay on. The dev profile for the edit loop is unchanged.
- `[profile.test] debug = false`: the test binaries carry no DWARF. With it a
  gate run wrote about 120 GiB and spent about 2 h on build output; no test
  reads debug information (a panic's location and the symbol table stay).
  What this change is *not*: a cause of any red test. Four pull requests that
  made it failed on tests that depend on shared scratch paths and pinned
  counts instead (3.9).
- The one-test corpus binaries (`es3_ubo`, `stack_survey`, `gc_const_map`,
  `online_corpus`, ...) split their corpus into several `#[test]`s (by
  dEQP group, by shader directory), so the harness runs them on several
  cores. Mechanism 3.3 already removes most of their cost; this removes the
  rest and helps the edit loop too.
- The precompiled-table proofs run their four configurations in parallel
  (3.3) and skip when the list and the compiler did not change (3.2).

### 3.5 A pull request from a fork gets no runner (2026-11-16)

The runners are lab machines: they share their hosts with the farm's agents
and hold the firmware blob and the dependency layout, and a gate run executes
the code it checks (`build.rs`, the tests, `check.sh`). So `gate.yml` runs
the `check` job only for the schedule, a dispatch and a pull request whose
head repository is this repository (`github.event.pull_request.head.repo.full_name
== github.repository`; a head repository that no longer exists counts as a
fork). This is the CI side of #1606 step 9 (D7, "promote and make public");
plan #363's workflow-readiness finding named fork pull requests on the
self-hosted runners as the one blocking question.

What an outside contributor sees: `check` is skipped and their pull request
gets one check, `outside`, on a GitHub-hosted runner with no token and no checkout. It prints
that the gate runs on the project's own runners and does not run on a pull
request from a fork, and it fails on purpose: a skipped required check counts
as a pass, and a green on a pull request nothing checked would mislead. What
a maintainer does: reviews the diff, fetches the fork's branch, pushes it as
a branch of this repository (for example `work/<topic>`) and opens a pull
request from it, or retargets an existing one. That pull request gets the
gate on runners A, B and C as any other and lands as CONTRIBUTING.md
describes. Same-repository pull requests, the
nightly and `workflow_dispatch` are unchanged.

The `if` is not a security boundary. A `pull_request` run uses the workflow
file of the pull request's merge commit, so a fork can edit `gate.yml` and
remove the `if`; GitHub's default approval covers only a first-time
contributor's workflows. Before the repository is public, one of these is
set in GitHub (the owner, D7; a requirement, not an option): "Require
approval for all outside collaborators" for fork pull request workflows
(Settings > Actions > General), or a runner group for the `yakogl-gate`
runners that does not allow public repositories. `gate.yml` uses no
`pull_request_target` and no `workflow_run`; `pages.yml` runs on
`ubuntu-latest` on pushes to main and by dispatch only, so no fork reaches
it.

**The runner's version (2026-12-30).** GitHub stops giving jobs to an old
runner, and a generation captured from a job keeps the runner of the machine
it came from: a version pinned in the image recipe reaches no machine until
someone rebuilds the image. So no version is pinned.
`tools/env/runner-update.sh` puts the newest release on the machine. The image
build runs it, and so does every job whose machine can be captured: `image`
and `check` of `gate.yml` on main, and the job of `main-watch.yml`, the runs
with nothing to check included (`tools/env/runner_update_selftest.sh` refuses
a self-hosted job of a main run without it). It unpacks a release beside the
running one and makes `~/actions-runner/run.sh` start it. A merge that changes
the script runs job `image` at once. A job that was running before the change
landed can still leave an older runner behind; the next job on that generation
replaces it.

### 3.6 The build cache keeps only the units the last runs used (2026-11-23)

A job's machine starts from the image of the last green run on main, with
that run's build cache (`~/.cache/yakogl/ci-target`). Cargo never removes
what it stopped using: a unit (one crate built for one feature set, profile
and target) whose features, flags or dependencies changed gets a new hash,
and the old unit's outputs stay beside the new ones. Each generation of the
image inherited the ones before it. Measured on the image of 2026-11-19
(issue #10579), sizes as `df -h` counts them:

| | |
|---|---|
| disk at the start of a job | 193 GiB: 174 GiB used, 20 GiB free |
| build cache | 179,105 files, 163.9 GiB |
| units not used since October | 2,722 of 16,878: 16,670 files, 23.8 GiB |
| incremental files, none written since October | 76,744 files, 47.5 GiB |
| in use | 85,691 files, 92.7 GiB; 80.2 GiB of it the 5,612 test binaries of the 557 files in `tests/` |
| test files at the image's commit, and on 2026-11-22 | 557, 691 |

A file in `tests/` is one binary per feature set that builds it (10 to 13),
0.144 GiB together. The 134 test files added in three days needed about
19 GiB beside the checkout and the temporary files, 20 GiB were free, and at
least seven runs on 2026-11-22 ended with "No space left on device", some as
a dead runner without a log.

`gate.yml` now removes the unused units before the gate and prints the
disk's free space before the gate and after it. The rule lives in
`tools/env/build-cache-units.sh` (`gate.yml`'s step calls it; its self-test
is `tools/env/build_cache_units_selftest.sh`), and it covers both of cargo's
build-dir layouts, the old `<profile>/.fingerprint` and `<profile>/deps`
one and the new `<profile>/build/<package>/<hash>` one. A unit is in use when cargo
read or wrote its record (`.fingerprint/<package>-<hash>/`) in the two days
before the cache's last write; cargo reads that record in every build that
has the unit, also when the unit is fresh. On that image the step takes 5 s
and leaves 88 GiB free; every file of a unit in use stays (checked file by
file), and a build of `yakogl-tools` after it finds its 44 dependencies
fresh.

The rule is by unit, not by file, for a measured reason. Cargo never reads a
fresh unit's `invoked.timestamp`, `.d` or `.rmeta` file, so those look as
old as the unused ones. Removing every file not read in those two days freed
the same space, and the same build of `yakogl-tools` then compiled 23
third-party crates again.

What this does not fix: the cache a run needs grows with every test file.
At 0.144 GiB each, the 88 GiB are about 600 more test files, two weeks at
the rate of those three days. Issue #10653 holds that.

### 3.7 A full run's disk (2026-11-14)

The full gate of `760aad3d` (2026-11-14, `tools/check.sh --jobs 2`) passed
`tools/setup-gate-host.sh --check`, then its shared cargo target directory
reached 180 GB, 80 GB of it `debug/incremental`, on a 193 GB disk. The last 15
Zephyr image rows and the summary line failed with "No space left on device".

For a full run: `export CARGO_INCREMENTAL=0` (no incremental files), a
`CARGO_TARGET_DIR` on a disk with at least 40 GB free (never under /tmp; the
figure is below), and `cargo clean` of an old target first. `setup-gate-host.sh --check` prints the
target directory (from `cargo metadata`, as check.sh reads it), the free space
and CARGO_INCREMENTAL as `gate-target-dir`, `gate-disk` and
`gate-cargo-incremental`. The minimum is `YAKOGL_GATE_MIN_FREE_GB` (`GATE_MIN_FREE_GB` is an alias);
the default is the one figure of the next paragraph.

The one disk need of a full run is **40 GB** free (`GATE_DEFAULT_MIN_FREE_GB`
in `setup-gate-host.sh`, used by `gate-disk`, `disk` and `disk-build`), for a
run under the disk redesign (PR #26899: `YAKOGL_CHECK_PRUNE=1` frees target
space between build-configuration groups, with `CARGO_INCREMENTAL=0`). Basis:
the largest group peak, Mali+PVR 18.8 GiB (disk-peak-mali-pvr-2; V3D+Vivante
about 12.2 GiB, disk-peak-v3d-gc-2 at `c88a8892`; neither ran out of disk), plus
what persists across groups, at most about 10 GB for the Zephyr/driver rows
(gate-walk-zephyr-driver on `03b1d7ae2`, unpruned) and about 0.5 GB for the
host/GL-core builds (gate-walk-tests-rest), about 29.3 GB, plus a 10 GB margin.
No whole run under the redesign was measured yet (gate-final-9 does); a run
without `YAKOGL_CHECK_PRUNE=1` keeps every group and needs more.

Those lines are `warn` (never counted, exit status unchanged) by default: the
CI gate job's `--check` step runs on a warm cache and does not set
CARGO_INCREMENTAL, so it ignores them. `GATE_FULL_RUN=1 tools/setup-gate-host.sh
--check` makes them `missing` and the exit status 1; use it before a full run.

#### The prune knob: `YAKOGL_CHECK_PRUNE=1`

`YAKOGL_CHECK_PRUNE=1 tools/check.sh ...` is for a full run on a small disk.
It is off by default (nothing is pruned: the CI runners keep these
directories warm between runs) and only the value `1` turns it on. With it:

- cargo writes no incremental files: check.sh exports `CARGO_INCREMENTAL=0`
  unless the caller already set it;
- a row that passed removes the build directories only it reads, before the
  row is complete (so a row waiting on its `uses` lane starts after the
  removal). These are `<target>/check-artefact` (the "no Mesa reference"
  row's archives), `build/pvr-check/rgx-target` (after pvr `km_check`, its
  last reader) and `build/zephyr-werror/<image>` (each image a Zephyr row
  built, after that row's own checks of it). Each removal is noted as
  "check.sh: pruned <dir>" in the row's output;
- kept: a row that failed keeps its directories, and so does everything a
  later row reads: the shared target's deps, the test-ok store,
  `build/precompiled`, `build/glmark2-host`. A check.sh started from a row (a
  self-test) never prunes.

With `--jobs 1` (the default) and `CARGO_TARGET_DIR` set, check.sh also runs
`tools/env/gate_prune.sh $CARGO_TARGET_DIR --incremental --artefacts
--if-free-below <GiB>` after each row: the compiled test executables go only
when the target's disk has less than `YAKOGL_CHECK_PRUNE_FREE_BELOW` GiB free
(default 40). Later rows relink what they need; no row is skipped or turned
into a gap. With `--jobs` above 1 rows share the target, so the script is not
called. The test-ok store lies outside the target and is never touched.

Whether a pruned run fits a 193 GB host has not been measured yet. Without
pruning a full gate needs about 220 GB free (3.8).

Fallback for a host that still runs short: `tools/env/gate_prune.sh
<target-dir> --artefacts`, run from outside the gate (not by check.sh), for
example between two parts of a walk. `--artefacts` removes the compiled test
and example executables of finished rows and keeps rlib/rmeta/.so/.d files,
build-script output, `.fingerprint`, every `release*` profile tree and `.a`
archives; `--incremental` removes the `incremental` directories, and with
neither flag it does both. `--if-free-below <GiB>` acts only when the
target's filesystem has less free space than that. It refuses a directory
that is not a cargo target directory.

#### The uboot-mp2 qemu row needs `MP2_QEMU`

The row "uboot-mp2 qemu" runs `driver/tools/uboot-mp2/qemu/run.sh`, which
needs a `qemu-system-aarch64` (from `MP2_QEMU` or the PATH), an aarch64 cross
compiler and some host tools. When it prints `run.sh: skip: <why>` the row is
a gap, not a pass, and a gap keeps the summary from reading "0 gap(s)". For a
full walk build the pinned binary and export it first: `tools/cts/deps-env.sh
--build MP2_QEMU`, then export what `tools/cts/deps-env.sh --present` prints.

#### The Vivante ST rows' tree and the dEQP-GLES2 corpora

Three inputs that a host often lacks. A row whose input cannot be had is a
gap, never a pass:

- `MESA_ETNA_TREE`: the Mesa 26.2.1 etnaviv tree that the rows
  `tools/vivante/gate_st_hwdb_tree_selftest.sh`,
  `tools/vivante/gate_st_golden_tree_selftest.sh` and
  `tools/vivante/gate_st_table_tree_selftest.sh` use (the STM32MP257F's
  GC8000 hwdb, golden stream and ST shader table; through
  `tools/vivante/gate_st_tree.sh`). It is not a `deps.toml` entry. Build it
  once with `tools/vivante/mesa-etna-build.sh` into
  `<layout>/mesa-etna-26.2.1` (`tools/vivante/README.md`, "Building it":
  network once; the packages it needs are in the script's header).
  `deps-env.sh --present` then exports it as
  `<layout>/mesa-etna-26.2.1/mesa-26.2.1`. When it is unset, each of the three
  rows tries to build it first (about 10 minutes with 2 jobs) and is a gap
  (exit 77) only when that fails. `deps-env.sh --check` names it in one
  `note` line (where the tree goes and what builds it); the line does not
  count in the exit status and is the same text whether the tree is built or
  not, because `tools/check.sh`'s test cache key reads every line of
  `--check` and a row may build the tree during a run. Its state is what
  `tools/vivante/mesa-etna-build.sh --check` and `setup-gate-host.sh --check`
  print (`warn` while it is missing).
- `DEQP_GLES2_TEST_DIR` and `DEQP_ES2_PROGRAMS`: the dEQP-GLES2 shader
  library and the harvested dEQP-GLES2 programs of the V3D 7.1 corpus rows
  `shaderc71_es2_corpus` and `shaderc71_deqp_programs` (each is a gap without
  its input). Both are `deps.toml` entries: `tools/cts/deps-env.sh --build
  DEQP_GLES2_TEST_DIR` (a sparse VK-GL-CTS checkout, a few seconds) and
  `--build DEQP_ES2_PROGRAMS` (it builds `HOST_DEQP_CTS` first, then one host
  mustpass run of minutes). `deps-env.sh --check` counts them, and
  `setup-gate-host.sh --check` checks the marker of a value that is set.

### 3.8 Free disk check

`setup-gate-host.sh --check` also prints `disk` (the filesystem of
`CARGO_TARGET_DIR`, default `~/.cache/yakogl/ci-target`) and `disk-build` (the
repository's `build/`): `ok disk <GB> free`, or a line naming the need. Both
use the same single figure as `gate-disk` (3.7, 40 GB by default; the basis is
there). `YAKOGL_GATE_MIN_FREE_GB` overrides it. A shortfall is `warn`, and
`missing` (exit status 1) when `YAKOGL_GATE_MIN_FREE_GB` is set or
`GATE_FULL_RUN=1`. `YAKOGL_GATE_MIN_FREE_GB_PRUNED` no longer exists.

`runner-fs` finds a CI runner work tree (`$HOME/actions-runner*/_work`, or the
`_work` above `RUNNER_WORKSPACE`) and compares its filesystem (`stat -c %d`)
with that of `CARGO_TARGET_DIR`. On the same filesystem the runner's builds
fill the disk under a full run (gate-final-5 and gate-final-6 were placed on
such hosts): the line names the work tree and is `warn`, `missing` (exit 1)
under `YAKOGL_GATE_MIN_FREE_GB` or `GATE_FULL_RUN=1`, as for `disk`. Put
`CARGO_TARGET_DIR` on another filesystem or use another host.

The aarch64 C compiler line is `aarch64-cc`: `missing` (exit 1) unless one of
the compilers the `xbuild71` row (`tools/v3d/check71.d/xbuild71.sh`) tries
builds a probe (`aarch64-zephyr-elf-gcc` from `ZEPHYR_SDK_INSTALL_DIR`,
`clang --target=aarch64-none-elf`, `aarch64-linux-gnu-gcc`); the
`aarch64-linux-gnu-gcc` line reports that one name on PATH. Without a compiler
the row is a gap, not a pass.

Run the check in the shell that starts the gate, after the exports the full
gate is started with: `export $(tools/cts/deps-env.sh --present);
tools/setup-gate-host.sh --check; tools/check.sh --jobs 2`. `--check` reads its
inputs from the environment, like check.sh. A bare `--check` in a fresh shell
reports `aarch64-cc` (the Zephyr SDK's `aarch64-zephyr-elf-gcc` is found
through `ZEPHYR_SDK_INSTALL_DIR`) and `GLMARK2_SRC` as `missing` on a host
whose inputs are prepared: false misses. The other inputs `deps-env.sh
--present` prints (`ZEPHYR_WS`, `HAL_NXP_DIR`, `PCO_SHC`,
`PCO_SPM_LOAD_CAPTURE`, `MESA_PAN_TREE`, `DEQP_GLES3_TEST_DIR`, `LZ4`,
`MALI_CSFFW`, `DEQP_GLES2_TEST_DIR`, `DEQP_ES2_PROGRAMS`) are read the same
way; treat a `missing` for any of them from a bare shell as unconfirmed until
it is repeated after the exports.

### 3.9 What a test may share with another row, and what it may pin (2026-11-27)

Four pull requests with `debug = false` in `[profile.test]` failed the gate
three times, each time on a different test, and the profile was not the cause
(the same tests pass on main and with the profile, and every red one passed
run alone; no test reads DWARF, and the C the tests build is compiled by `cc`
with its own flags). Two defects of the tests:

- **A fixed scratch path.** The rows of one run shared one target directory
  (the binaries of every feature set; since issue #25313 one per feature
  set), hence one `CARGO_TARGET_TMPDIR`
  (`target/tmp`); the cargo rows also run a row's binaries at once
  (`--jobs`, YAKOGL_CHECK_TEST_JOBS). A test that builds a C harness at
  `$CARGO_TARGET_TMPDIR/<name>/harness` and runs it, run by two rows at once,
  had one row's `cc` relink the executable the other was spawning:
  `spawn().unwrap()` panicked with "Text file busy", "Permission denied" or
  "No such file" (reproduced on main: 39 of 40 concurrent instances of
  `v3d71_cube_packed` failed, 37 of 40 again in a `debug = false` build, both
  times at the panic site the CI reported,
  `tests/v3d71_cube_packed.rs:233:92`;
  0 of 40 after the fix; `v3d71_texfill` and `tests/v3d71_ref/mod.rs`, used
  by six binaries, had the same form). Name every scratch path by
  `std::process::id()`; the rule `scratch-path` of `tools/source_rules.py`
  (the gate row `tools   source rules`) fails a test file that names
  `CARGO_TARGET_TMPDIR` or `temp_dir()` and not `process::id()`.
- **A pinned count of a directory other pull requests grow.**
  `shaderc71_mali_testdata` pinned the pairs of `tools/mali/testdata` (1818)
  and the numbers that compiled. The tree grows with every pull request that
  adds a dEQP shape, and each one had to know to move the pins as it landed:
  7a806750 pinned 1800 on a base main had left behind (1814 pairs), so main
  failed this test from 00:23 to 08:28 on 2026-11-26 and every pull request
  that merged with that main (the gate checks `refs/pull/N/merge`) failed it,
  whatever it changed; da7b250c and 956f22af re-pinned after it. A pin of a
  count over a tree many pull requests add to is a red main by construction:
  pin the exceptions by name. It now pins the keys of the pairs that do not
  compile (a pair that compiles changes nothing) and a floor.
- **A self-test's pinned check count.** About 23 self-tests ended with
  `EXPECT=<n>` to catch a check that vanished, so every pull request that
  added or removed a check edited that one line: two such pull requests
  conflicted, and #25296 was red on 2026-12-06 for 32 checks against 31.
  A check is now known by its call site: `tools/selftest_checks.sh` (bash)
  and `tools/selftest_checks.py` record the line each check ran from and,
  at the end, name every check line of the script that did not run
  (issue #25329). A new self-test uses them and pins no count.

Why this change in particular. `Cargo.toml` is read by most rows, so a change of a profile runs the full 2 h 45 min to
3 h 30 min gate on `refs/pull/N/merge`, where a typical pull request runs a
few rows; and with no DWARF the builds end sooner, so the rows' test phases
overlap more. Every race of a test that two rows share, and every red that
another pull request just put on main, shows only in a run that reaches all
of them; the change that reaches all of them is the one that meets them, and
each of its failures was a different test. Not reproduced here: the
`gc_npot_repeat` red of run 45898370233 and the one red row of #14509 (those
jobs' logs are not readable from this host; `gc_npot_repeat` passes on this
tree, it writes no scratch file, and its 18 cases serialize on one mutex, so
it is not claimed as explained).

**A test file a change edits runs in other orders** (issue #25448). A row
runs a test binary in one order: libtest's (names sorted, then as threads
free up) or nextest's (each test alone in its process). A test can pass in
that order and fail in another: it reads a static that an earlier test of
the process changed, it needs a test that ran before it, or the product
leaks state from one GL context to the next one (issue #25433: a new context
took the render-target marks of the context that had its slot, and a test
pinned the value the leak gave in libtest's order). So on a pull request and
on a push, each target the change edits (`tools/check_tests_reach.py`) runs
again after it passed: shuffled in one thread (an order is a seed, and the
failure line prints the command that runs the same order again), shuffled on
libtest's threads, and, when the row's own run was not nextest, which does
that already, with each test alone in a fresh process (`order_runs` in
`tools/gate/order.sh`; `tools/check_order_selftest.sh`). This is a row of
its own, the last of the run, and it takes one binary per target, not one
per feature set: of those the run's rows ran and that passed, the one with
the most tests. The nightly runs the other feature sets' binaries (section
8). The runs book their memory from the
compilers' budget (`tools/check_rustc_slot.py --run`): the first run on
threads runs alone and is measured, and every other run books its peak with
a quarter on top, so they start as the budget has room. A test that needs another one fails alone
every time; a test that another one harms fails in most shuffled orders. A
leak that shows only when two contexts overlap in time is found by chance:
the threaded runs raise the chance, they do not make it certain. The test
that pins such a leak is a test of the product's rule (a new context starts
clean), as #25433's fix added.

When this row fails, the run's check-run notices, which need no token, have
one more, `gate-order-failures` (`tools/ci/gate_notices.py`): a line per
failed order run with the test target, the row whose binary it is (its
feature set), the kind and the seed (one thread, threads, or alone), and the
failed tests. It is read from the row's whole output, since the log quotes
only the last 40 lines; where that file is missing, and when an annotation
cannot hold every run, the notice says so.

The command that runs an order again is in a second notice,
`gate-failed-details`, which every red run has: each failed row and, below
it, what failed in it. For a test row that is the failed binaries and their
tests (libtest's and nextest's lines); for this row each failed run with its
kind, seed, failed tests, the row whose binary it is and the command; for a
compile failure the first error, for a row that fails on warnings the first
warning. `tools/ci/red_main_issue.py` writes the same text into the main-red
issue below its list of rows. Both take it from one extractor,
`tools/ci/gate_failures.py`, which reads the rows' whole output
(`build/check-fail/`), publishes only lines of those shapes, turns absolute
paths into paths inside the repository (a test binary outside the checkout
keeps what is below its target directory, `$CARGO_TARGET_DIR/set/<build>/...`,
so the command can be run where that row was built), redacts with the classes
of `tools/release/redaction-scan.py` (loaded, not copied; without that file
nothing of a row's output is published) and the machine's own names, cuts a
line only after that, and bounds the text: a row's entries and the rows that
do not fit are counted, and rows that failed on warnings are cut first.

The text is cleaned once, on the machine the gate ran on, because that
machine's host name, runner name and user are among what is redacted: the
notices step keeps the extractor's answer in `build/gate-failed-details.json`
(`gate_notices.py --details-out`), which is part of the run's artifact. The
red-main job runs on a GitHub-hosted machine that does not know those names,
so it publishes that file's text and cleans nothing itself; without the file
the issue names the rows only and says so. The issue's key (the same failure
again) is of the rows alone, as before. `tools/ci/gate_failures_selftest.py`
pins it on invented logs.

**The gate does not stop at the first red row** (and why). `tools/check.sh`
runs its rows through a pool and `run_row` records each row's verdict
whatever the others did; the report prints a `FAIL` line when the row ends
(in order) and the script exits 1 once every row has ended. Every cargo row
also runs `--no-fail-fast`. The reason is the one stated at `--no-fail-fast`
(a pull request's author gets the whole list of red rows in one run, not one
per 3 h run). What it would take for a red to be known at the first failure:
a step of gate.yml that watches `build/check/tests-*/rows/*.verdict` for
`fail` and marks the pull request's status red (or cancels the run) while
the rest continues; check.sh needs no change for that. Not done: it is a
policy choice (cancelling would lose the other rows' results).

## 4. What a pull request waits for after this

Estimates from the runner A numbers (8 cores, no farm load), with 3.1 to 3.4 in
place; to be replaced by measured runs as each step lands.

| change | rows | today (runner A) | after |
|---|---|---|---|
| a document, a record | 2 | 36 min (every row ran) | under 1 min |
| one GPU backend (`src/vivante/*`) | 38 | 36 min | 3 to 5 min |
| a shared layer (`src/gl/*`, the online compiler) | 134 | 36 min | 10 to 15 min on one 8-core runner; 5 to 8 min sharded over two |
| a test file | its binary | 36 min | 1 to 2 min |

## 5. Steps, in order

1. `gate.yml`: a pull request runs `tools/check.sh --no-clippy --changed <merge-base>`;
   the nightly run on main runs every row. (No decision needed.)
2. `check.sh`: test binaries run concurrently inside a row, and a binary
   whose hash passed on main is skipped (3.2, 3.3). The gate's summary
   counts skipped-by-cache rows separately from the `--changed` skips.
3. `Cargo.toml`: `[profile.test] opt-level = 3`, with a measurement of the
   four slow binaries before and after in the commit message.
4. Done: `check.sh` runs rows through a pool (`--jobs`; `gate.yml` set
   4, the cores since issue #25313 with the rows' weights), the slow rows outside cargo have input keys, the test binaries'
   tree key held only what the tests read (the whole tree since 2027-01, section 3.2), and the artefact row builds
   its archives in four directories at once. Measured in section 1: a full
   run on 8 cores 1174 s with one job, 547 to 593 s with four, 87 s when
   the same commit's record exists.
5. `gate.yml`: shards, one job per scope class, when a second runner
   instance exists. Needs the owner: runner instances (which machines, how
   many), and the farm's slots on them.
6. Split the one-test corpus binaries, one at a time, each with its before
   and after time.

Every step is measured on the same commit on runner A before and after (the row
times in the gate log) and the numbers go into this file's section 1.

## 6. Where a full run's time goes (2026-11-27)

The gate of a pull request whose diff reaches every row took 3.8 h on
2026-11-26 (pull request #14791: 581 rows, 37,635 s of rows on 3 compiler
slots; `test` rows 24,355 s). The owner, 2026-11-27: a gate of 4 to 5 hours
is wrong. This section holds what was measured that day and what changed
with it.

### 6.1 One whole-suite test row, build apart from run

`host-test,gpu-vivante,shaderc-online` (1,924 s in that run) on main
`2f763281`, on a 4-core, 8 GB machine, 3 compilers at once (`-j3`, the CI's
slot count), from an empty target directory, the 943 binaries run 4 at a
time. Compiler seconds are each unit's own time from `cargo --timings`.

| | |
|---|---|
| build (`cargo test --no-run`) | 711 s wall, 1,979 compiler seconds, 20 GB |
| the library's unit-test binary (one rustc) | 523 s |
| the library as an rlib | 132 s |
| the 347 targets of `tests/` that hold code in this feature set | 1,191 s, 3.4 s each |
| the 595 targets that hold none (crate-level `#![cfg]` false) | 131 s, 0.22 s each, 7.2 MB each |
| run, 5,550 tests | 152 s wall, 254 s of CPU |
| `redaction_scan` (4 tests; one scans the whole tree with a Python tool) | 146 s |
| the library's 3,351 unit tests | 42 s |
| the other 346 targets that hold code | 65 s |
| the 595 empty binaries | 0.8 s |

The row is 89% build. On 2026-10-11 it was the reverse (section 1: 39 s of
warm build, 405 s of run), with 53 test files and a cache that still
matched; `tests/` had 295 files on 2026-11-15 and 942 on 2026-11-27, and a
pull request's machine starts from an image whose build cache no longer
matches main.

The same build with other settings (every test passed unless said):

| | build wall | compiler CPU | written |
|---|---|---|---|
| as on main `2f763281` (`opt-level = 3`, debug info, incremental) | 711 s | 2,072 s | 20 GB |
| `CARGO_INCREMENTAL=0` | 454 s | 1,340 s | 16 GB |
| `debug = false` | 508 s | 1,454 s | 3.5 GB |
| `debug = false`, `CARGO_INCREMENTAL=0` | 365 s | 1,069 s | 1.6 GB |
| `debug = false`, `opt-level = 1` (`stack_survey` fails: it pins stack sizes) | 413 s | 1,201 s | 3.6 GB |

The run did not move with any of them (249 to 263 s of CPU).
`debug = false` is main's `[profile.test]` since `71e94e8d` (section 3.9), so
the third row is where a pull request's build stood before section 6.3 and
the fourth where it stands with it.

### 6.2 Which pull requests run every row

Each of the 3,051 commits main took from 2026-11-13 to 2026-11-27 (one per
pull request), its paths through `tools/check.sh --scope-of` as the map
stood on 2026-11-27: 362 (11.9%) reach every row; 714 are documents only,
505 the tools scope, 406 the tests scope, the others one or two GPU or
driver scopes. Of the 362, by the paths that select every row:
`tools/check.sh` in 97 (alone in 60; 72 of the 97 add or remove a `step`
line), a `tools/*_selftest.sh` the map did not know in 102 (alone in 52),
`src/shaderc` in 70, `src/gl` in 69, another unknown file directly under
`tools/` in 33.

### 6.3 What changed on 2026-11-27

- `gate.yml` sets `CARGO_INCREMENTAL=0` for every job: the second table.
- A self-test no row names (`tools/<tool>_selftest.sh`) gets a row of its
  own (the loop over `tools/check_selftests.py`), which its change reaches.
- A whole-suite test row (`cargo test --features F` with no target, and the
  V3D row's `--tests`) builds only the targets of `tests/` that hold code
  in `F`: `tools/check_live_tests.py` reads each file's head and names the
  targets whose crate-level `#![cfg(...)]` is false for the feature set
  whatever the host (anything it cannot read is built), and `cargo_test`
  names the others (`--lib --test a --test b ...`; `live_test_targets` in
  `tools/check.sh`). On 2026-11-27 (main `e56bb57b`, 967 files) that is
  6,361 of the 8,703 test binaries of the nine `CONFIGS` rows and 518 of
  the 967 of the V3D row: about
  0.2 s of build and 7.2 MB each (with debug info), and one process each
  to list and run. The run on main (`gate.yml`,
  `YAKOGL_CHECK_EMPTY_TARGETS=prove`) proves the reading with rustc, so a
  wrong one is found within a day and leaves a test unrun on pull requests
  until then. It builds the live targets, and takes the files the tool calls
  empty as the modules of one generated crate (`#[path]`,
  `tools/check_live_tests.py --prove`), compiled with the features cargo
  resolved for the row: rustc evaluates each file's own `#![cfg(...)]`, so the
  crate must list no test, and a file wrongly called empty fails the row by
  name, by its tests or by a compile error. A file that cannot be a module
  (an inner attribute only a crate's root may have, a `fn main`) is built as
  a target of its own and must run no test. In the three measured builds of the row above, none of the 595
  targets it calls empty ran a test and each of the other 347 ran at least
  one.

### 6.4 The host-test feature-set rows: what each adds (feature-rows-dedup)

The nine whole-suite test rows of `CONFIGS` in `tools/check.sh` build and
run the library's unit tests and every target of `tests/` that holds code in
their feature set (section 6.3). Measured on 2026-12-11 on that day's main
with `tools/check_live_tests.py` (the live targets) and, for the build and run
times, on a 4-vCPU, 7 GB machine with `CARGO_INCREMENTAL=0` (the CI's
setting):

| row (`host-test,` + ...) | what it adds over the others | live targets |
|---|---|---|
| `gpu-powervr` | the PowerVR with the offline table and no compiler (`cfg(not(feature = "shaderc-online"))`: the table back end, the Mesa reference) | 169 |
| `gpu-powervr,report-es2` | the same, reporting ES 2.0: the ES 3.0 enums and rules off (`crate::REPORT_ES2`) | 155 |
| `gpu-vivante` | the GC7000 with the offline table and no compiler | 180 |
| `gpu-powervr,shaderc-online` | the in-process compiler on the PowerVR: the GL suite compiles its shaders | 391 |
| `gpu-vivante,shaderc-online` | the in-process compiler on the GC7000 | 402 |
| `gpu-powervr,shaderc-online,report-es2` | the dEQP-GLES2 online image's set: ES 3.00 sources refused | 193 |
| `gpu-vivante,shaderc-online,report-es2` | the i.MX8MP dEQP-GLES2 image's set; 20 targets are live in no other row | 268 |
| `gpu-powervr,shaderc-online,precompiled-shaders` | the tier in front of the compiler (gl_test_es100's table): every look-up of a source the table holds is a hit | 391 |
| `gpu-vivante,shaderc-online,precompiled-shaders` | the same on the GC7000 | 402 |

The two tier rows build the same targets as the plain `shaderc-online` row of
their GPU, and every other target is live in more than one row. That is not
repeated work: each row compiles the library with its own features, and a
target that links the library is another program in each row (cargo's hash
of a unit holds its features, section 3.6). Which tests the tier or
`report-es2` cannot change is a property of the library's code, not of the
test file, so the rows keep running them.

What was repeated is a target that does not link the library at all: it
takes modules of `src/` in with `#[path]`, or reads tracked files, and no
feature changes its text. `tools/check_live_tests.py --same` names them (39
of the 1,353 targets on 2026-12-11, at first; how it reads them is in its header).
Each of the nine rows compiled and ran each of them, to the same result. Built
in all nine feature sets, every one of the 39 has the same test list and the
same result in each set and holds no symbol of the library; its instructions
are the same with the addresses masked in 26 of the 39, and in the other 13
they differ only in register choice, from where the compiler places code in
its codegen units, which follows the crate's symbol hash (`-C metadata`,
which holds the feature list): the only input that differs.

A feature that every one of the nine sets turns on changes no text between
them either. `tools/check.sh` gives `--same` the features every `CONFIGS`
entry has (`host-test` alone), and `feature = "host-test"` is then not
counted: 13 more targets (52), all V3D 7.1 targets that take modules of
`src/v3d` in with `#[path]`, where `host-test` chooses the reason type. A
build dependency is not counted as a name of a crate either: it is the build
script's, no target can name it, and `cc` is a variable in two of the 13.
Built and run in the seven sets a host without a precompiled table can
build, the 13 have the same 107 tests with the same results in each and no
symbol of the library; the two `precompiled-shaders` sets are left to the
run on main, which builds and runs them in every row.

Since then the first row of the run that runs tests builds and runs them and
the later rows leave them out (`cargo_test --leave`, `SAME_RAN` in the
`CONFIGS` loop). On a pull request whose diff reaches every row, the first
row is `host-test,gpu-powervr`; on a narrowed run, whichever row runs first.
The run on main (`YAKOGL_CHECK_EMPTY_TARGETS=prove`, the nightly) still
builds and runs them in all nine rows: that is where what a pull request
leaves out runs, and the proof of the reading on the real tree.

The whole-suite rows of the other GPUs, declared in `tests/check.rows`, leave
out the same targets when a `CONFIGS` row of the same run builds and runs
them (`cargo_test --leave @same-ran`; `tools/check.sh` puts in the targets
`SAME_RAN` holds, and nothing in the prove mode):

- `test    host-test,gpu-v3d,shaderc-online,no-shader-table (every tests/
  target)`: the targets it leaves out on a pull request still run in this
  row in the nightly full run of `gate.yml` on main.
- `test    host-test,gpu-mali,shaderc-online,no-shader-table (every tests/
  target, ...)`: the targets it leaves out on a pull request still run in
  this row in the nightly full run on main.
- `test    host-test,gpu-mali,shaderc-online,no-shader-table,report-es2
  (every tests/ target, ...)`: the targets it leaves out on a pull request
  still run in this row in the nightly full run on main.

The V3D 7.1 feature set (`gpu-v3d71`) has no whole-suite row of tests/ (its
rows are `--lib` rows and the rows its test files declare, which name their
target), so it has nothing to leave out.

The saving per run that reaches all nine rows, as an estimate to be confirmed
with `tools/ci/ci_stats.py` on CI runs:

| | per row | per full run (8 rows leave them) |
|---|---|---|
| compiler seconds of the 39 targets, this machine (`cargo --timings`, `host-test,gpu-vivante,shaderc-online`) | 29 s of the row's 372 s | 235 s |
| their run, one at a time | 1.6 s | 12 s |
| compiler seconds at the CI's 3.4 s per target (section 6.1) | 133 s | 1,060 s, about 18 min |
| row time at the CI, at that row's share (39 of about 350 targets' 60% of an 89%-build row of 19–24 min) | about 1.2 min | about 10 row-minutes |

About 2% of the 529 row-minutes of a full run. The rest of the nine rows'
time is their own programs, and the cause of their 19–24 minutes on the CI
(the same build took 95 s of wall time here with the library built) is the
host's load (`slowdown-cause`), not repeated work.

Also looked at and left as they are: 131 rows that test files declare
(`//! gate: test <features>`) name a feature set of `CONFIGS`, so their
target runs in that set twice, once in the whole-suite row and once in its
own. They share the whole-suite row's build directory, so the binary is
built once; the second run of the 80 of them in the two `shaderc-online`
sets took 9.7 s together. A declared row also checks what the whole-suite
row does not (its target is named, so a target with no test is red; an
`every-declared` row requires every `#[test]` to pass), and it is what a
change of that file reaches.

## 7. The scheduled check of main (`main-watch.yml`)

The gate runs the rows a pull request's diff reaches, the rows the landings
reach on a push to main (section 10), and the full set once a night. This
check was built before the gate ran on a push: then a change that broke a row
it did not reach stayed on main until the nightly (2026-11-30: 15.5 h of red
pull requests). `.github/workflows/main-watch.yml` closed most of that gap at
a small cost.

- **When.** `0 5,11,23 * * *` UTC (three runs a day, away from the nightly
  at 17:00), and by hand from main.
- **Skip when unchanged.** The first step runs `tools/ci/main_watch.py`
  (self-test `tools/ci/main_watch_selftest.sh`, a `tools` row). It asks the API
  for a successful run of `gate.yml` or `main-watch.yml` on main by a
  schedule or by hand whose head is main's tip. If there is one, the job ends
  there: no checkout, no environment step. An unreadable API answer runs the
  check. The cost of a skipped run is a few seconds on a runner; it still
  takes a self-hosted runner slot, so the rest of the job is conditional.
- **Whole-tree checks first.** After the checkout, `tools/ci/whole_tree.sh`:
  `check_rows.py --blocks` and `source_rules.py`. They need python3 and
  git only (seconds), so they run before the environment
  step and do not depend on it. They are the checks two
  pull requests can each pass and break together (a row declared in two
  `check.rows` files; a file one adds that a row of the other reads), which
  only a run on main sees. A break that shows only inside a row of
  `check.sh` (a self-test that starts `check.sh`, a test) is not seen here:
  that is the next step's, or the nightly's.
- **The build, before the rows.** After the environment steps,
  `tools/ci/build_check.sh` (section 9): a tree that does not compile is
  red at once, and the rows do not run. `red_main_issue.py` names the
  failed step (it does so when there is no check.sh log). On the runner's
  warm build cache it takes seconds. The nightly does not run this step:
  its rows build every set, and a step that stopped its job would cost it
  the rows' results and the reads record.
- **What it must give.** A verdict on main's tip a few times a day, within
  the job's limit: red with the rows that failed, green when every row it
  had to run passed, or "not complete" with the rows it did not start. A
  row not run is never a pass. Until 2026-12-19 its rows took most of the
  limit, and from then on every run was cut by the limit and said nothing:
  a cancelled run is neither red nor green (issue #30776). Two things made
  the work too large. The rows a few hours of main reach are most of the
  suite (the whole-suite test rows, the artefact rows and the images are
  reached by almost any change of `src/`, and one changed line of a
  function most rows call changes the definition of each of them), and
  the runner's speed varies widely with the load of its host. A shorter
  change alone does not bound that work; a limit on when rows start does.
- **Rows.** The environment steps are those of `gate.yml` (the entries
  `tools/cts/deps.toml` marks `job_built`, `deps-env.sh --build-job`: one
  list, in `deps.toml`), then `tools/check.sh --no-clippy --until <limit>
  --carry <passes> --changed <the record's commit>` with the newest reads
  record: the rows main's change since the record's commit reaches, by the
  rule of a pull request's diff, the rows whose definition changed since
  the record and the rows the record has no entry for; every row when there
  is no record. No clippy row.
- **A run takes over from the one before it.** `<passes>` is the artifact
  `main-watch-passes` of the newest earlier run of `main-watch.yml` on main
  that kept one (`tools/ci/fetch_reads_record.py --workflow main-watch.yml
  --artifact main-watch-passes --member passes.json`): each row that run
  passed, with the commit it passed at (`tools/check_carry.py`). Of the rows
  the record's change reaches, `check.sh --carry` (`tools/gate/carry.sh`)
  does not run a row whose pass at `<X>` still holds: main's change from
  `<X>` to the tip reaches it neither by its definition nor, by the same
  record, by what it read (the rule of `--changed <X>`), or nothing changed
  since `<X>`. The log prints `skip  <row> (passed at <X>; the change since
  does not reach it)` and the summary counts it as carried. A row whose
  pass the change reaches is put off (`later  <row>`) and runs after every
  other row; a row with no pass (it failed, was a gap, was not started, or
  is new) runs where it stands. So the rows one run left are the first the
  next run starts, and over consecutive runs every row gets a verdict. At
  its end the run writes the file again for the next one: each row it ran
  and passed at the tip, each carried row at its `<X>`; a row that failed,
  was a gap or was not started is not in it. A pass from before the
  record's commit is dropped: the nightly that made the record ran every
  row, and its verdict is the newer one. A missing or unreadable artifact
  carries nothing: every row the change reaches runs.
  Why: a run that leaves rows out is not a pass, and the runners keep no
  cache between jobs. Before the passes travelled, every run started the
  same first rows in the same order and left the same last ones until the
  next nightly's record moved the base, so the rows at the end of the
  script's order got no verdict between two nightlies while the rows at
  its start ran again and again with unchanged inputs. The earlier base,
  "the newest passed run on main after the record" (`main_watch.py
  --base`), is gone: a passed nightly makes the record, whose commit is the
  base, and a passed main-watch run leaves a pass for each row it had to
  run, which the next run carries row by row.
- **The limit.** `--until` is 50 minutes after the job's start: no row
  starts later. The rows left are printed as `left  <row> (not started:
  --until passed; not run, not a pass)` and counted in the summary, and
  check.sh then exits 3 when no row failed and there is no gap (1 when one
  did). The other 40 minutes are for the rows that started (the longest
  row of the runs of 2026-12-18..21 fits in them, on a busy host too) and
  the steps after them. The job's limit stays 90 minutes and guards
  against a hung row only. The run is green only when every row it had to
  run has a pass that holds for the tip, its own or carried; a run that
  left rows out did not pass, and its tip is checked again by the next
  run, which starts with the rows it left.
- **Red.** A failed run calls `tools/ci/red_main_issue.py` in a job of its
  own, as the nightly does (section above): an issue labelled `nightly-red`,
  or a comment on the open one. The script's "last green run" is looked up in
  the workflow that is running (`--workflow`, by default the file named in
  `GITHUB_WORKFLOW_REF`; `gate.yml` only when that is unset), so a main-watch
  red is measured from main-watch's own last green, not the nightly's. A
  run whose rows all passed but some were not started (the verdict
  `incomplete` of the rows step) fails the job without calling it: no row
  failed, so there is nothing to fix, and the job's warning says how many
  rows were not started.
- **Cost per day.** At most 3 runs, each at most the job's limit. `python3
  -I tools/ci_stats.py --workflow main-watch.yml --since <UTC> --until
  <UTC>` measures it: it prints runner-hours per day, separately for
  skipped runs and for runs that ran rows.
- Left alone: `gate.yml`'s pull-request path and every timeout.

## 8. Where each skipped row still runs

A pull request's gate (`gate.yml`, `tools/check.sh --no-clippy --changed
<merge base>`) leaves some rows out. Each kind, and the run that still runs
it. No run's count or id is written here; the mechanisms are named.

| Skipped on a pull request | Why | Still runs in |
|---|---|---|
| A row the diff does not reach (the reads record names no path of the diff for it, section 3.1) | `--changed` | the nightly full run of `gate.yml` on main (schedule and `workflow_dispatch`, every row); in between, the push run of `gate.yml` runs the rows the landings reach by the same rule (section 10), and `main-watch.yml` runs the rows main's change since the record's commit reaches, and every row when there is no record, less the rows whose pass in an earlier main-watch run still holds; the rows one run did not start are the first of the next (section 7) |
| A row that read an existing file only through a change main made since the record | the record's commit is the base of the comparison (section 3.1) | the next `main-watch.yml` runs, which take the record's commit as their base, and the nightly, which makes the next record |
| The order runs of an edited test target in its other feature sets (`order_row` in `tools/gate/order.sh`, section 3.9) | a `--changed` run orders one binary per target, the one with the most tests; the row's log names the rows it leaves | the nightly, for the targets edited since the last finished run of every row on main (`tools/ci/push_range.py --nightly`, `YAKOGL_CHECK_ORDER_BASE`): every binary but the one a `--changed` run picks, which the push run that covers the edit ran. When that last run is not known, the targets edited in the last days of main, and the log says so. A nightly that is cut leaves its targets to the next one. `main-watch.yml` orders one binary per target, as a push run does |
| A `clippy` row | the pull request passes `--no-clippy` (section 3.1a); counted as "clippy rows left to the nightly", not as a `--changed` skip | the nightly full run only: `main-watch.yml` passes `--no-clippy` too |
| A test target of a whole-suite row left out by `@same-ran` or `--leave` (section 6.1, 6.4) | the same target is built and run once by another row of the same run | every such row in the nightly (`YAKOGL_CHECK_EMPTY_TARGETS=prove` runs them all in every row); `main-watch.yml` does not use the prove mode |
| Integration test targets outside the ones a `tests/`-only diff reaches | `tools/check_tests_reach.py` | the nightly, and `main-watch.yml` when it reaches the row through other paths |
| A row or test binary whose key passed on main (`skip <row> (passed on main <commit>)`) | the cache, section 3.2 | it was run on main when the record was written; a changed input changes the key, so the row runs on the pull request itself |
| A diff of only rows (`check.rows` files or row definitions in `tools/check.sh`) | runs the rows it added or changed, the rows whose program reads `tools/check.sh`, and rows that read the changed files; other rows are not reached | the nightly and `main-watch.yml`; an engine change in the same diff runs every row on the pull request |
| A row that a comment-only, layout-only or constant-only edit of the gate machinery (the set-up of `tools/check.sh` above its rows line) does not reach | the set-up key splits (`setup_split`, `setup_data_keys`, `row_defs_end` in `tools/gate/defs.sh`; the `machinery` parts in `tools/gate/change.sh`): the `setup` part is the set-up's statements as bash parses them, without comments, layout or the value of each constant it assigns, so a comment or layout edit changes no part and reaches no row. A constant's value is a `machinery<TAB>data:<NAME><TAB><sha256>` line and reaches only the rows whose functions read it (every row when the machinery itself reads it). An assignment added, removed or moved, and any other statement, change `setup` and reach every row | the nightly full run of `gate.yml` on main (every row). `main-watch.yml` does not run them for this edit: it compares only the rows' definitions against the record's commit (`script_rows_changed` with `rows`, so the machinery parts are not compared), and a row's definition holds the constants its functions read, so it runs the rows that read the changed constant and no others (section 7) |

Three things are not skips of this table: a row that is a `gap` or fails is
red, not skipped; a row the record has no entry for runs on the pull
request (section 3.1); a diff that changes the engine part of `tools/check.sh`
or adds a path `.gitignore` ignores runs every row.

What `main-watch.yml` does not run: the clippy rows, the prove mode, the
rows that would start after its limit (named in its log, the run is not
green, and the next run starts with them), a row whose pass in an earlier
main-watch run the change since does not reach (`skip  <row> (passed at
<X> ...)`), and any row when main's tip already has a successful `gate.yml` or
`main-watch.yml` run (section 7). Those are the nightly's alone, so the nightly stays the
backstop for the whole.

## 9. The colour of main's tip (`main-build.yml`)

These runs check main, each for its own question:

| Workflow | When | Question | Time |
|---|---|---|---|
| `main-build.yml` | every push to main, every pull request, by hand | does the tree build? | minutes |
| `main-watch.yml` | three times a day (section 7) | the rows main's change reaches | up to 90 minutes |
| `gate.yml` | every push to main, one run at a time (section 10); nightly | the rows the landings reach; the nightly: every row, clippy too | hours |

Until 2026-12-22 no run completed on main's tip: `gate.yml` did not run
on a push then, and main-watch's runs were cut at their limit (issue #30776).
connected takes main's colour from the push runs on main of the
workflows it has also seen on pull requests, so it knew none for yakogl:
its "stop landing while main is red" did nothing. On 2026-12-21 two pull
requests, each green, together broke the Mali crate's build (one listed
`tan` in `snir/builtins.rs`, the other lacked its `mod tan;`), and
nothing said so for hours.

- **Steps.** `tools/ci/whole_tree.sh` (section 7), then
  `tools/ci/build_check.sh`: `cargo check -p yakogl --lib
  --no-default-features --features <set>` for one set per GPU, each with
  `shaderc-online` (Mali with `no-shader-table`), one after the other. The
  GPU features exclude each other, so `--workspace` (which unifies the
  members' features) always fails, and `--tests` or `--all-targets` fail
  on test targets that need features of their own. The output is
  `build/build-check.log` in the artifact.
- **Runner.** GitHub-hosted (`ubuntu-latest`), with its own Rust toolchain
  (reported, never pinned). The build scripts compile only the C the tree
  vendors and read no firmware blob, no Mesa tree and no dependency
  layout, so the gate's environment is not needed. So a run never queues
  behind the gate's jobs on the `yakogl-gate` runners: connected waits for
  the tip's answer before it lands the next change. A fork's pull request
  runs here too: GitHub's runner, a token that only reads, no secret.
- **Pull requests.** connected learns which workflows give main's colour
  from the ones it sees on pull requests, and a pull request that does not
  build is red in minutes instead of after the gate's hours.
- **Concurrency.** On a pull request, one group per pull request: a newer
  run cancels the older one. On main every commit keeps its own run to
  the end. GitHub shows a cancelled run as a red cross beside the commit,
  which reads as "landed red"; and the first red commit is the one to
  revert, so each commit has its own answer.
- **Red.** A failed run of a push to main runs `red_main_issue.py` in a
  job of its own (as `gate.yml`'s `red-main`): it names the failed steps
  and the commits since the last green run of `main-build.yml` on main. A
  pull request's run never reaches that job.
- **Cost.** One run per push to main and one per push to a pull request.
  A cold build of the four sets takes minutes (measured: the
  comment above `timeout-minutes` in `main-build.yml`); the hosted runner
  builds cold each time (no cache), on 4 cores.

## 10. The push run on main (`gate.yml`, 2026-12-29)

The owner decided: approved changes land at once, the long check runs
afterwards on main's newest tip, one run at a time, and only the change that
broke main is reverted and made again. The push run of `gate.yml` is that
check.

- **One at a time.** The push runs are one concurrency group (`push-main`)
  with `cancel-in-progress: false`: a running run goes to its end. Of the
  runs that wait GitHub keeps the newest and cancels the older, so one run
  covers several landings.
- **The range.** `tools/ci/push_range.py` asks the API for the newest push
  run of `gate.yml` on main that finished, red or green, and gives
  `--changed <its commit>`. Finished means that its job `check` passed the
  step "every picked row has a verdict", which looks for check.sh's summary
  at the end of the log: a run whose environment step failed or whose
  machine was lost checked nothing, and its landings stay in the next range.
  Every row runs when there is no such run, when the API cannot be read, or
  when the commit is not an ancestor of the pushed one.
- **The rows.** As on a pull request: `check.sh --no-clippy --changed <base>`
  with the nightly's reads record. Without `--stop-at-failure`: a row left
  out would count as checked, and the next range starts after it. A push
  run makes no reads record (it does not run every row).
- **A red row is not run again by itself.** The range after a red run starts
  at the red run's commit. The fix or the revert touches what broke the row
  and so reaches it, but a landing in between that does not reach it can be
  green while the row is still broken. The open `nightly-red` issue says that
  main is red, not the colour of the newest push run.
- **The image.** The job `push-range` (GitHub-hosted, seconds) says whether
  `tools/cts/deps.toml` or `tools/env/runner-update.sh` changed in the same
  range; the job `image` runs only then. It waits for the push run before it, as the rows do.
  Beside the job-built entries it makes the boards' trees that gate rows
  name (`deps-env.sh --build-image`: the i.MX8M Nano deqp image row's
  `DEQP_STAGE1`), and it fails, so that its machine is not captured, when one
  is not made. The captured machine is the new image only on the server that
  ran the job (issue #33911). A job that checks builds none of these trees:
  its warm check names a missing one in a warning, and the row is a gap. The
  one exception is the next point.
- **Temporary: the full run on main builds the boards' trees itself
  (2027-01-01).** The nightly and a run started by hand on main mostly land on
  a server whose image lacks `DEQP_STAGE1`, so the run had a gap and could not
  be green. Job `check` therefore passes `board-trees` to
  `.github/actions/gate-env` for these two, which runs the same
  `deps-env.sh --build-image` before check.sh: nothing when the trees are
  there, a build of minutes when they are not. The warm check runs before it
  and may still warn. A failed build leaves the row a gap. Pull-request, push
  and main-watch runs build no board's tree. This is an emergency workaround,
  not the cure. It goes (the input, its step and this point) when every gate
  server's image holds the trees: the image rebuilt with
  `tools/env/gate-image.sh`, then the per-server warming of issue #33911.
- **Readers of the run list.** Most push runs end as cancelled, many a day.
  A script that looks for the nightly among the newest runs of `gate.yml`
  asks by event (`fetch_reads_record.py`, `red_main_issue.py`), or the
  nightly is out of its page within hours.
- **Beside it.** The nightly keeps the clippy rows, the prove mode, the reads
  record, the rows that no landing reaches by the record and the order runs of
  an edited test target in the feature sets this run leaves (section 8).

`tools/ci/push_range_selftest.py` pins it on fixtures of the API's answers,
with check.sh's own plans for the arguments the script gives.
