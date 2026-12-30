<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Contributing to YakoGL

YakoGL does not accept external pull requests. GitHub issues are welcome for
reproducible defects and other technical problems; security issues must be
reported through the process in `SECURITY.md`.

This file documents the maintainer development workflow. YakoGL is an OpenGL
ES 2.0 + EGL library for embedded GPUs, with no OS GPU driver. Start with
`README.md`, then this file. The open work, the known defects and the next
board sessions are the repository's GitHub issues.

## How a change reaches main

main moves only through pull requests: a topic branch, a pull request, a
review, then the merge; the long check runs afterwards, on main (the owner,
2026-12-29; docs/ci.md, section 10). Never push main by hand.

1. Locally, run only the tests you added or changed (`cargo test --test
   <name>`) and `cargo fmt --check` on the files you touched. Run each such
   test in every feature set that builds it, not only the sets its header
   names: the whole-suite rows build it too (the `suite:` blocks of
   `check.rows` and the "every tests/ target" rows of `tests/check.rows`),
   among them the `report-es2` sets. A break may show only hours after the
   landing: on 2026-12-30 two landed tests failed in a `report-es2` set
   because their authors had run only the sets named in the header. Do not
   run `tools/check.sh` locally,
   in any mode: the CI runs the gate. The one exception is a task whose
   stated purpose is a gate walk (an acceptance run of the gate itself).
   Before a push, also run `python3 -I tools/source_rules.py`,
   `tools/gate/rows/licence-audit.sh` and, on the commits, `python3 -I
   tools/release/redaction-scan.py --since origin/main HEAD` (exit 0 or 3 is
   clean). That scan reads what the new commits and their messages bring,
   not the whole tree; the gate and the release scan the tree.
2. Open the pull request. The CI runs the gate: `.github/workflows/gate.yml`
   runs `tools/check.sh --no-clippy --stop-at-failure --changed <merge
   base>` on the pull request (the merge of the branch into main; no row
   starts after the first failed one), the rows the landings since the last
   finished push run reach on a push to main (one run at a time; docs/ci.md,
   section 10), and every row nightly on main's tip and when started by hand.
   It runs on self-hosted runners that have the environment below. The file's
   header says which rows each event runs. `.github/workflows/main-build.yml`
   checks in minutes that the tree builds, on every pull request and every
   push to main: it is main's colour (docs/ci.md, section 9).
   (`.github/workflows/pages.yml` only publishes the
   website on a push to main that touches `website/`; it checks nothing.)
   A pull request's run leaves out the clippy rows (owner, 2026-11-13: they
   doubled the build of each feature set); the nightly run on main runs
   them and is clippy's gate. Run clippy on the crates you touched when it
   is quick, and fix a red nightly's clippy rows first (docs/ci.md, "The
   nightly").
   A pull request from a fork gets no gate: the runners are the project's
   own machines and a run executes the code it checks, so `.github/workflows/gate.yml` runs
   the gate only for a pull request from a branch of this repository. A
   fork's pull request shows `check` skipped and one check instead, `outside`,
   on a GitHub-hosted runner, which says so and fails on purpose (nothing
   checked the pull request). A maintainer who takes such a change reviews
   the diff, pushes the contributor's branch to this repository (for
   example as `work/<topic>`) and opens a pull request from it, or retargets
   an existing one; that pull request gets the gate on runners A, B and C
   and lands as described here (docs/ci.md, section 3.5).
3. The review reads the commit; it runs no check.
4. Merge when the review approves: an approved change lands at once. The
   merge does not wait for the pull request's gate run.
5. The verdict comes afterwards, from the push run of `gate.yml` on main
   (docs/ci.md, section 10). It checks main's newest tip, one run at a
   time, so one run may cover several landings; look at the run whose range
   holds yours. It runs the rows the landings reach and no clippy row; the
   nightly run on main runs every row, clippy too. A red row is not run
   again by itself, so a later green push run does not say that main is
   green: the open `nightly-red` issue says that main is red.
6. When that run is red because of your change, the change is reverted and
   made again. Only the change that broke main is reverted, not the others
   that landed.

While main is red (a `tools/check.sh` row fails on main's tip, or the
nightly gate failed), the only work is the fix that makes main green: no
other pull request is opened, made again or re-run until main is green
again (the owner, 2026-12-02).

## The gate: `tools/check.sh`

This section describes what the CI runs, how to read its log, and what a
host needs for a gate walk. It is not a list of commands to run before a
pull request (step 1 above).

- A red `cargo fmt --check` or a single warning is a defect.
- The options (the usage text at the top of `tools/check.sh`):
  - no option: every row. This is the nightly run and a run started by hand.
  - `--changed <base>`: the rows the diff from `<base>` reaches: a row
    runs when the diff touches a path the nightly's reads record says it
    reads, or the row's own definition, or when the record has no entry
    for it (`YAKOGL_CHECK_READS`; without a record, every row;
    `docs/ci.md`). A pull request's run is `--no-clippy --changed <merge
    base>`.
  - `--no-clippy`: leave out every clippy row; the summary counts them as
    "left to the nightly", never as gaps. `YAKOGL_CHECK_NO_CLIPPY=1` does
    the same.
  - `--local <base>`: like `--changed`, but a diff that reaches everything
    runs the local set only (what `tools/land.sh` runs).
  - `--quick`: most of the full plan's rows, for a tight edit loop; it
    leaves out the other feature configurations, the Zephyr images and the
    glmark2 corpus.
  - `--jobs N`: up to N rows at once (`YAKOGL_CHECK_JOBS`).
  - `--until <Unix time>`: no row starts at or after that time; the rows
    left are named and are not a pass (exit 3 when nothing else failed).
    The scheduled check of main uses it to give a result within its limit.
  - `--stop-at-failure`: no row starts once a row has failed; the rows
    that run at that moment end, the rows left are named and are not a
    pass, and the failed rows are named again at the end. A row left may
    hide a second failure: the next run shows it.
  The pull-request gate uses `--no-clippy --stop-at-failure --changed` and
  the nightly the bare run; CI runs neither `--quick` nor `--local`.
- The full run checks formatting, clippy (no warnings), the tests in every
  feature configuration, the C check programs, the generated files, the
  product archives, the Python tools, and the Zephyr image builds. On a CI
  runner (8 cores, 12 GB) a run of every row takes
  about 2 h 45 min (`.github/workflows/gate.yml`, comment above
  `timeout-minutes`); `--quick` takes from tens of minutes to over an hour
  depending on the host and the tree (cold or warm). No file keeps the row
  counts: `YAKOGL_CHECK_PLAN=1 tools/check.sh --quick` lists the quick
  plan's rows and runs none, `YAKOGL_CHECK_PLAN=1 tools/check.sh` the full
  plan's, and each summary line's first number is that plan's row count. A
  docs-only change reaches the rows that read the documents (issue #25243).
- A self-test (a tracked file named `*selftest.sh` or `*selftest.py`) needs
  no row of its own: the gate gives one to each that no row names
  (`tools/check_selftests.py` lists them). The
  row runs it with no argument and a `TMPDIR` of its own. A self-test that
  takes an argument needs a row that names it.
- A test file (`tests/<name>.rs`) declares the gate rows that run it in its
  header, one line per feature set: `//! gate: test <features>`
  (`tools/check_rows.py`). The gate gives each the row `test <features>
  (tests/<name>.rs)`, reached by a change of what it reads. `every-declared`
  after the features makes every `#[test]` of the file required to run and
  pass; `also local` puts the row in the `--local` set. So a new test row edits only the test file. The rows not moved
  yet are still written in `tools/check.sh` (issue #25328).
- A feature set the whole suite runs in is a block `suite: <features>` of
  the top `check.rows` (`also: local` for the `--local` set); the gate makes
  its `clippy` and `test` rows.
- Any other row that runs one tracked script (`*.sh`, `*.py`) is declared in
  that script's header: consecutive `# gate-row: <key>: <value>` lines with
  the keys of a `check.rows` block (`row`, `run`, `scope: local`, `uses`,
  `rowkey`, `needs`, `weight`, `quick: no` for a row that is not in
  `--quick`, `for-readers: <lane>` for a row planned only before the first
  row that reads the lane it writes, `tests: <target>...` for the root test
  targets a script runs, `plan-if: <command>` for a row that exists only
  when the command exits 0; `tools/check_rows.py --blocks`), and
  two of its own: `gap-unless: <command>`, the row is a gap whose text is
  the command's output unless the command exits 0 (a script answers its own
  `--probe`); and `rows-from: <command>`, one
  row for each word the command prints, the word in place of `{}` in the
  label and the command (a script answers its own `--list`). A row's script
  sources `tools/gate/lib.sh` for `row_gap` (the row could not run: a gap,
  not a pass) and `row_private` (the directories only it reads), and
  `tools/gate/cargo.sh` (then `cargo_state row`) for check.sh's `cargo`,
  which builds each feature set in a target directory of its own. A row
  that requires more of its tests than that they pass (tests by name, a
  count) runs `cargo_test_judged <its script> -- <cargo_test arguments>`:
  the script reads the tests' output on stdin and `cargo_test`'s status in
  `CARGO_TEST_STATUS`, and decides the row. A row whose check is
  more than one command (a pipeline, a loop, a check of the output) is a
  script of its own under `tools/gate/rows/`, with that header, named
  after what it checks (`mali-`, `pvr-`, ...). A row whose command is not a script (a
  `cargo` or `cc` command) is a block of the `check.rows` file of the
  directory of what it checks (the rows of the workspace as a whole in the
  top `check.rows`; `kind: none` there is a label without a kind). So a new
  tool's row edits only the tool's own files.
- It is green only at "N ok, 0 failed, 0 gap(s)". A step that could not run
  is a **gap**, and a gap makes the gate red. These need setup: `ZEPHYR_WS`,
  `HAL_NXP_DIR`, `PCO_SHC` (with `GLSLANG`, `GLSL2USC_CACHE`), the PowerVR
  firmware header, `lz4` (the am62p second-stage row), `qemu-system-aarch64`
  (the uboot-mp2 row) and the `aarch64-unknown-none-softfloat` Rust target
  (`rustup target add`). Without them you get a red run with named gaps;
  read which rows failed and which were gaps. The gate reads these
  variables from the environment only, so a stale value (a moved checkout)
  is a gap too, and a stale `DEQP_GLES3_TEST_DIR` fails the `shaderc-online`
  tests. `tools/cts/deps-env.sh --check` says which entries the dependency
  layout has, `export $(tools/cts/deps-env.sh)` sets them, and
  `tools/cts/deps-env.sh --build <NAME>...` builds the ones it lacks
  (`MALI_CSFFW`, `DEQP_GLES3_TEST_DIR`, `DEQP_GLES2_TEST_DIR`,
  `DEQP_ES2_PROGRAMS`, `PCO_SPM_LOAD_CAPTURE`, `HAL_NXP_DIR`, `LZ4`,
  `MP2_QEMU`; the two dEQP-GLES2 entries feed the V3D 7.1 corpus rows, a
  gap without them); run one build at a time. Then, after
  the export and the PowerVR header copy (below),
  `tools/setup-gate-host.sh --check` says whether the host has every tool
  and file the gate needs (`--install` installs the packages).
- Host traps that `tools/setup-gate-host.sh --check` reports: a `CC_<target>`
  variable naming a tool that is not there (for example
  `CC_aarch64_unknown_none`) fails the aarch64 and `no Mesa reference` rows
  from a cold tree (`unset` it); an `LC_ALL` or `LANG` naming a locale the
  host has not installed fails the rows that run `tools/` scripts
  (`export LC_ALL=C`).
- Run the gate from the checkout's canonical path (`cd "$(pwd -P)"` first),
  not through a symbolic link: from a linked path the two artefact rows "no
  table" and "no test knob in the artefact" fail
  (`docs/notes/gate-symlinked-path.md`). `ZEPHYR_WS` itself may be a link.
- If `MESA_V3D_TREE` is set on your host to a Mesa tree without `build-v3d`,
  the three v3d rows (tex_check, cl_golden, job_check) become one `gap`
  naming `MESA_V3D_TREE`, and a gap keeps the run red: unset it
  (`env -u MESA_V3D_TREE tools/check.sh --quick`) for the vendored
  reference build, or point it at a built tree (`tools/v3d/README.md`).
- A walk of these commands in a fresh clone is recorded in GitHub issue
  1606 and `docs/release/readme-walkthrough.md`.

## A test of a compiler's state fails on regressions only

A test that names what a compiler gives today (a reference listed as
byte-equal, one listed as differing, a refusal) fails when the compiler
gets worse, never when it gets better. A change that improves a compiler
cannot see the state tests of files it did not touch before its gate runs,
so a test that fails on an improvement costs a gate cycle and teaches
nothing (issue #31407).

- Still a failure: a reference listed as byte-equal that differs or is
  refused; a program held back because it was measured to differ that is
  now admitted with other words than its reference's; a refusal that is
  not a gap's message (`mali_ref::is_gap`); a back-end defect; a panic.
- Printed, not a failure: a refused or differing program that is now
  byte-equal to its reference, a refusal that moved to another gap, a
  differing program whose word count moved. The change that makes it
  moves the name to its byte-equal list in the same commit.
- Only a reference turns an admitted program into a pass: a program held
  back for safety that has no reference to compare with stays a failure
  when it compiles.
- A test about one rule checks the counts that state the rule, not the
  total of a whole shader, which every compiler pass moves.

For the Mali compiler use the helpers of `tests/mali_ref/mod.rs`, not an
equality of states: `assert_contract` / `assert_contract_with` for a family
of references, `refusal_change` / `assert_gap_or_compiles_ref` for a
refused one, `assert_held` / `held_change` (on `admission_change`) for one
the product holds back. A list in a test that only says "not yet" and that
no check reads goes away.

## Branches and commits

- Work on a short topic branch (for example `work/<topic>`). Bring main in
  by rebasing onto it (`git rebase origin/main`), then push your own topic
  branch with `git push --force-with-lease`. Never rewrite or force-push
  main or a branch someone else works on.
- Commit subject: `<area>: <what changed, as a result>`. Lower case, no type
  prefix (not `feat:` or `fix:`). Example: `shaderc: the back ends' own
  programs come from our compiler`.
- The body explains the design. It names the records and commits the change
  rests on.
- Cite only commits of this repository. Hashes in the tree from before the
  first public commit (for example `ab43a20c5:<path>` in a comment, or a
  commit in an old board record) name commits of the non-public working
  repository the project was developed in; they are kept as they are and
  cannot be read here.
- Regenerate generated files in the same commit as the change that moves
  them (Mesa packers, the internal shader tables, bindgen output, register
  and core tables). The gate regenerates them and requires the committed
  bytes. Keep `third_party/` in its upstream form (`third_party/README.md`).
- A change of the shader list or of a shader's variants moves lines of
  `tests/fixtures/precompile_counts/`: one generated file per build and
  app, one line per shader (its rows in the precompiled table; the
  compiler's code size is not pinned). Write them again with `PRECOMPILE_PIN_WRITE=1
  tools/precompile/prove.sh <build>` for each build it moves
  (`gpu-powervr`, `gpu-powervr,report-es2`, `gpu-vivante`,
  `gpu-vivante,report-es2`) and say in the commit message why they moved.
  No total is kept: the tool prints it. When a rebase conflicts in these
  files, take either side and write them again on the new base.

## A result is its record

- A board result is its record. `tools/board.sh` writes the raw run
  directory under `records/` on the host (gitignored). The redacted slice
  that reaches the tree is
  `tools/cts/log/<date>-<board>-<set>-<sha8>[-<suffix>]/`; its name and
  files are defined in `tools/cts/log/README.md`.
- A pull request with a result adds that slice directory and nothing else.
- No count, score or commit of a result is written into a document (the
  README, `docs/`, `driver/docs/`, the website). A tool may print a result
  from a record; a person does not copy it.
- What a session or an investigation found goes into the commit message
  and the GitHub issues it touches: a comment with the commit and the
  record on each issue it advances, the issue closed when it is done, a new
  issue for each new defect or open item (open work is never kept in a
  file).
- A cause or a design that code relies on goes into `docs/notes/`
  (`docs/README.md`). Such a note may quote a measurement it explains, with
  the record it comes from.
- No per-session or investigation records go in the tree besides the
  slices.

## Board results

- Every number comes from a real GPU. Software rendering is out of scope.
- A board runs only an image built from a commit on `origin/main`. Run
  `tools/board.sh` from a detached checkout of main.
- One GL client per board. Check that the board is idle first.
- A failed board row is not always a regression. Compare it with the known
  defects (the open issues labelled `bug`).
- Board addresses, UART paths, credentials and paths of local workspaces
  stay in the environment (`BOARD_HOST`, `BOARD_UART`, `ZEPHYR_WS`, ...).
  Never put them in a file, a record, a commit message or an issue. Run
  directories under `records/` are gitignored, and `tools/board.sh` redacts
  addresses in its copies.

## The PowerVR firmware

Never commit it, in any form. `rgx.fw` comes from TI's Processor SDK under
its own licence. Turn it into a header locally with `driver/tools/mkfwblob.sh`
(the header is `driver/src/fw/pvr_fw_blob.h`). Do not attach it to issues or
pull requests. The full gate builds the am62p images only with the header
in that place; a host whose dependency layout holds it (`PVR_FW_BLOB`)
copies it there first, as the CI does:
`mkdir -p driver/src/fw && cp "$PVR_FW_BLOB" driver/src/fw/`.

The Mali CSF firmware (`mali_csffw.bin`, Arm's; the NanoPC-T6's Armbian file
is linux-firmware's) is never committed either; `driver/tools/mkmalifw.sh`
turns it into `driver/src/fw/mali_csffw_blob.h`. The gate reads it at
`MALI_CSFFW`; `tools/cts/deps-env.sh --build MALI_CSFFW` fetches the file
pinned in `tools/cts/deps.toml`. Without it the firmware row is a gap.

## Licensing

- YakoGL's own code is Apache-2.0 (`LICENSE`). Every source file carries an
  SPDX line, like the one at the top of this file.
- Code derived from Mesa or other outside sources names the upstream file,
  version and copyright holder in its header, with the combined identifier
  (for example `Apache-2.0 AND MIT`). Add the origin to `NOTICE`.
- A file of `src/shaderc/online/mali/` with upstream text states it in its
  header as `Upstream:`, `Upstream-Copyright:` and `Upstream-License:`
  lines (`tools/notice.py` says how). Those lines are its entry in
  `NOTICE`'s per-file provenance; the change touches that file only, not
  `NOTICE`. In this repository `NOTICE` holds a fixed pointer where the
  entries go; `python3 -I tools/notice.py --list` prints them, and the
  release tooling writes them into the released `NOTICE`
  (`tools/release/make-snapshot.py`). `tools/notice_selftest.py` (a gate
  row every change reaches) fails, naming the file, when a header's lines
  are malformed or incomplete.
- Each licence used has its text in `LICENSES/`. Add a text when you add a
  new licence.
- Do not copy from GPL-only drivers (see `docs/source-form.md`). By
  contributing you agree that your work is licensed under Apache-2.0.

## Security

Report vulnerabilities as described in `SECURITY.md`, not in public issues.
