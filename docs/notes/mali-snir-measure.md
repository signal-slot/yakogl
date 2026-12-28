<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# How to measure the shader NIR path (issue #11251) from outside snir/

The shader NIR line (`src/shaderc/online/mali/snir/`, `cfg(mali_snir)`) is
the Mali back end's compile path by default: a `gpu-mali` build takes it
unless it names the cargo feature `mali-old-walks`, which builds the old
walks (`nir/`, `nir_fs/`) alone (src/shaderc/mali_snir_cfg.rs,
docs/notes/mali-shader-nir.md 7.4). This note
lists the tools that measure it, each with its inputs, its outputs and its
command, as the scripts are in main. It holds no counts, scores or commits:
every figure is made by running the tool at the sha you care about.

All commands run from the repository root. The Mali family row's feature set
is `host-test,gpu-mali,shaderc-online,no-shader-table` (the path); the
scripts below use it by default. Append `mali-old-walks` to measure the old
walks alone, as section 4 does. Run the long ones in the background: each builds the tests
first and then runs for minutes.

## 1. `tools/mali/snir_deqp.py`: the dEQP-GLES2 programs, program by program and case by case

Host only, no board. Puts every dEQP-GLES2 program through the old path (the
product's entry points) and through each stage of the new path, then groups
the must-pass cases into four classes.

    python3 -I tools/mali/snir_deqp.py <out> [--programs DIR] [--deqp-run RUN]
        [--mesa-cache DIR | --no-mesa] [--slice DIR]... [--mustpass FILE] [--jobs N]

The Mesa cache (section 2) is found by itself: `--mesa-cache`, else
`$SNIR_DEQP_MESA`, else the path `tools/cts/deps-env.sh --present` prints for
it. With no cache the run exits 2 and prints the build command
(`tools/cts/deps-env.sh --build SNIR_DEQP_MESA`); pass `--no-mesa` to run
without references (every program the new path selects is then `nomesa`).

Inputs:

- `--programs DIR` (default `$DEQP_ES2_PROGRAMS`): the harvest declared in
  `tools/cts/deps.toml`: `programs/<id>.vert` and `.frag`, `index.tsv` (the
  first case of each program only) and `cases-without-program.txt`.
- `--deqp-run RUN`: a `tools/mali/deqp-host-measure.sh` run directory, made
  with `--cases tools/cts/gles2-mustpass.txt` for the whole tree. Its
  `programs.tsv` maps every case to every program it logs. Without a run the
  case map is the harvest's one case per program, the per-case tables are
  partial, and the summary says so. Both inputs are read and joined by the
  program's text.
- `--mesa-cache DIR` (default `$SNIR_DEQP_MESA`): Mesa 26.2.1's words, see
  section 2. `--no-mesa` instead: no references, every program the new path
  selects is `nomesa`. The two exclude each other.
- `--slice DIR` (any number): `tools/cts/log/<date>-<board>-gles2-*` slices
  with a `results.tsv`, for the cases that do not pass on the board (a later
  slice wins).
- `--mustpass FILE` (default `tools/cts/gles2-mustpass.txt`), `--jobs N`
  (default: CPUs minus one).

What runs: `cargo test` builds the lib test once
(`shaderc::online::mali::snir::deqp_measure_tests::the_new_path_on_the_deqp_programs`),
then N processes each take a share of the programs through `SNIR_DEQP_LIST`.
Per program it prints one `SNIRDEQP` line: the old path's verdict (compiles, or
refused at a step with its log), and for the vertex and the fragment stage
the six steps `owns`, `blockers`, `xlate`, `nir`, `select`, `words`. A process
that dies is read as dying in the program after its last line (`error`), and
the rest of its share runs again.

The case classes:

| class | meaning |
|---|---|
| i | no program of the case is refused on the old path (a program the front end rejects as invalid GLSL, a negative case, is not a refusal) |
| ii | the old path refuses a program of it, and every such program compiles on the new path to Mesa's words in both stages |
| iii | the old path refuses a program of it, and the new path does not give Mesa's words for every such program: the reasons are listed, all of them |
| iv | no program data for the case |

Class iii is the work list: its reasons (the scope blocker classes, the
translation, the pass pipeline, the selection, "words differ from Mesa", "no
Mesa words") are ranked by cases, as the only reason and as one of the reasons.

Outputs, in `<out>` only (nothing is written into the tree): `programs.tsv`
(one row per program: old verdict and text, new verdict, reasons, the twelve
step fields), `cases.tsv` (case, class, board status, reasons) and
`summary.md` (also printed: per-stage stopping steps, refusal texts of the
steps after `owns`, the class tables, programs whose words differ with the
first difference, the programs without Mesa words with Mesa's reason).

Self-test: `python3 -I tools/mali/test_snir_deqp.py` (a row of
`tools/mali/check.rows`). It stubs the test binary and checks the Python
side only (the classes, the table, the `SNIRDEQP` field count); the real line
format is whatever `deqp_measure_tests.rs` prints.

## 2. The Mesa cache `SNIR_DEQP_MESA`

The reference words `snir_deqp.py` compares with. Declared in
`tools/cts/deps.toml` as `SNIR_DEQP_MESA` (board `nanopc_t6`, path
`snir-deqp-mesa`, marker `snir-deqp-mesa/complete`, requires `MESA_PAN_TREE`
and `DEQP_ES2_PROGRAMS`). It holds, per program, `<key>.expect.json`,
`<key>.noref` (Mesa's reason, when it gave no words) and `<key>.zero-uniforms`,
keyed by `corpus_diff.py`'s program key (the first 16 hex digits of the
SHA-256 of `<vs>\0<fs>`, each text ending in a newline). The build runs
`corpus_diff.py`'s `gather` stage over the harvest and its `ref` stage (a
drm-shim draw per program, `tools/mali/deqp_ref.sh`), copies `corpus.tsv`
beside the references and writes the `complete` marker last, so an interrupted
build is not this entry. A reference does not depend on our commit: build it
once per host. It is derived data, never committed.

    set -a; eval "$(tools/cts/deps-env.sh)"; set +a      # when the entry is present
    tools/cts/deps-env.sh --build SNIR_DEQP_MESA          # otherwise; makes
                                                          # HOST_DEQP_CTS and DEQP_ES2_PROGRAMS first, needs network
                                                          # (the shim is built into $DEPS/mesa-shim when absent)

## 3. `tools/mali/snir_pairs.sh`: the translation measure on the committed pairs

Measures the translation of Mesa's NIR text into our IR on the committed
reference pairs (`tools/mali/testdata/<name>.vert/.frag`), in one command.

    tools/mali/snir_pairs.sh [--build-dir <shim work dir>] [--jobs N] [--verbose] [<name prefix>,...]

Inputs: the drm-shim build of `tools/mali/drm_shim_ref.sh` (`--build-dir`,
default `$MESA_SHIM_WORK`, else `$CONNECTED_DEPS_DIR/mesa-shim`; build it
with `tools/mali/drm_shim_ref.sh build <mesa-26.2.1.tar.xz> <dir>` when
absent); the optional comma-separated list of pair-name prefixes
(`SNIR_PIPELINE_PAIRS`; default every pair); `YAKOGL_SNIR_PAIRS_FEATURES`
(default the Mali family row's set).

What runs: `tools/mali/nir_refs.sh --texts <scratch>` makes Mesa's NIR text of
every pair (the prefix only filters the test, not this step; a pair with no
draw has no texts and the test skips it), then the lib test
`pipeline_tests::the_translation_on_mesa_texts` runs with `SNIR_XLATE_TEXTS`
naming them.

Output: the test's own lines on stdout, per stage and per point the equal /
differ / refused numbers, each reason with its count and one example; the
sha it measured is printed to stderr first. `--verbose` adds the per-stage
verdict lines (`SNIR_XLATE_VERBOSE`). The test's "NIR at selection" line is
the nir-equal level. The script pins no count and fails on nothing the test
does not fail on. `nir_refs.sh` also writes `tools/mali/testdata/*.nir.sha`;
the script puts that set back on exit, so the tree is as it was.

## 4. `tools/mali/route.sh`: the product route against Mesa's references

Runs each program through the back end's entry points in the GL core's order
(compile of each stage, `compile_vs_linked`, link) and compares with its
Mesa drm-shim reference by the rule of `tests/mali_ref`
(`measure_list`, run by `tests/mali_ref_selftest.rs`
`the_measure_reads_a_list`).

    tools/mali/route.sh measure <dir> [--jobs N] > <out>.tsv
    tools/mali/route.sh compare <main>.tsv <tip>.tsv

`measure` input: a directory of `<name>.vert` beside `<name>.frag`, with
`<name>.expect.json` where a reference exists (a reference is equal when it is
equal under `--uniform-values` or with every uniform 0). Output: one sorted
TSV row per pair: `<name> EQUAL|DIFFER|REFUSED|NOREF <digest> <detail>`. The
digest covers the compiled words and facts (`-` when refused); the detail is
the first difference, or the refusing step, its return code and its log. A
program that kills its test process is `REFUSED` with the signal, and the
rest of its share runs in a fresh process. `--jobs` (default 8) is the number
of shares run at once.

A kept loop's pass counter is the back end's one deliberate deviation from
Mesa (docs/notes/mali-loop-board-failures.md). On the shader NIR path a
program that differs is compiled again without the counter, and when that
program is the reference's the row is `EQUAL` with the detail `but for the
loop cap`; the digest stays the product's. The old walks cannot leave the
counter out, so their kept loops are `DIFFER`.

`compare` reads the two TSVs (`tools/mali/route_cells.py`) and applies the
landing rules: rule 1, a program main compiles equal to Mesa is refused or
different on the tip; rule 2, a program main refuses compiles on the tip with
words that are not Mesa's; plus "needs a reference" (a moved program without
one). Exit 0 when none is broken, 1 otherwise, 2 for a malformed file.

To measure the shader NIR path against the old walks, set
`YAKOGL_MALI_ROUTE_FEATURES` (default
`host-test,gpu-mali,shaderc-online,no-shader-table`, the path) with and
without `mali-old-walks` appended, measure the same directory twice, and
compare:

    YAKOGL_MALI_ROUTE_FEATURES=host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks \
        tools/mali/route.sh measure <dir> > old.tsv
    tools/mali/route.sh measure <dir> > new.tsv
    tools/mali/route.sh compare old.tsv new.tsv

The two files must measure the same directory; the script of each tree is
the one that measures that tree. (If both are run from one tree, only the
feature set differs, which is what the proof over the dEQP programs needs.)

## 5. `tools/mali/corpus_diff.py`: every program, ours against Mesa, one table

The corpus differential of the Mali compiler, and the maker of the cache of
section 2.

    python3 -I tools/mali/corpus_diff.py <out> [--deqp RUN] [--glmark2 DIR]
        [--shaders DIR]... [--pairs DIR]... [--jobs N] [--ref-cache DIR]
        [--no-mesa] [--stage all|gather|ref|measure|table]

Stages: `gather` (programs into `<out>/pairs/` and `<out>/corpus.tsv`), `ref`
(Mesa's words through `tools/mali/deqp_ref.sh`, kept in `--ref-cache`, default
`build/mali-corpus-ref/<digest>/`), `measure` (`tests/mali_corpus_diff.rs` in N
processes, into `<out>/measure.tsv`) and `table` (`<out>/table.tsv`, one row
per corpus and program, and `<out>/summary.md`). Verdicts per program: equal,
differ, refused, noref, invalid, error. The measure runs with the cargo
features of the environment it is started in, so it is the shader NIR
path's table unless `mali-old-walks` is named; use `route.sh` (section 4)
for a comparison of the two and `snir_deqp.py` for the new path's stage-by-stage reasons.

## 6. The board switch in `tools/cts/t6-deqp-images.sh`

The NanoPC-T6 dEQP images take the shader NIR path by default
(`CONFIG_YAKOGL_MALI_SHADER_NIR=y`, the Kconfig default); unset or
`MALI_SHADER_NIR=1` builds them. The old walks alone are the opt-in variant:

    MALI_SHADER_NIR=0 tools/cts/t6-deqp-images.sh <table> <fresh img-dir>

builds the images with the overlay `driver/samples/zephyr/deqp/old-walks.conf`
(`CONFIG_YAKOGL_MALI_SHADER_NIR=n`, the crate's `mali-old-walks` feature).
Use a fresh `<img-dir>`: a resume into a directory of the other variant is
refused. `--run` reads the image's `.config` and writes `image-variant.txt`
into the records directory: `variant=oldwalks` for an old-walks image,
`variant=` for the default one. `tools/cts/t6-tree-slice.py` gives the slice
the record's variant (records of two variants are refused together); an
old-walks slice is named `<date>-t6-gles2-<part>-<sha8>-oldwalks`, so it is
never mixed into the default state. Slices named `-snir` were measured with
the path when it was still opt-in; they keep their name. The OK3572-C and
iMX95 image scripts, `tools/cts/deqp-tree-images.sh`,
`tools/cts/mali-glmark2-build.sh` and `tools/mali/deqp-host-measure.sh` take
the same `MALI_SHADER_NIR=0`; `tools/mali/panthor-gles/build.sh` takes
`--old-walks`.

## Which to use

- What blocks a dEQP case on the new path, and why: `snir_deqp.py`.
- Does the translation hold on Mesa's NIR of the committed pairs:
  `snir_pairs.sh`.
- Does the path move any program's words or verdict against the old walks:
  `route.sh measure` with and without `mali-old-walks`, and `compare`.
- A whole-corpus table of ours against Mesa, and the cache maker:
  `corpus_diff.py`.
