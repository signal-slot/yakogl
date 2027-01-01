<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# tools/cts/log — board results, one directory per slice

`tools/cts/log/` is where board results reach the tree. A run's raw output
stays under `records/` (gitignored): the per-run directories
`tools/board.sh` writes, with `meta.txt`, `console.txt`, the bridge's
`console.raw` / `console.ts` and `INDEX.txt`. A **slice** is what a board
session commits here: one dated directory, redacted, holding the record and
the files its numbers are re-read from. The slice is the board result: a
later run adds its own slice, and no slice is edited or renamed afterwards.
No document holds a copy of a slice's numbers (#25294).

## Directory name

`<date>-<board>-<set>-<sha8>[-<suffix>]`

- `date`: the run day `YYYY-MM-DD` (board clock). Slices of 2026-11 whose day
  was not kept carry `YYYY-MM` alone;
- `board`: `am62p`, `imx8mp`, `x2`, `pi4`, `reterminal` (`tools/board.sh`'s
  names; `cm4` is its alias, never a slice board), or
  `t6`, `imx95`, `mp2`, `pi5`, `zero2w` (the Orange Pi Zero 2W), `ok3572` (the Forlinx OK3572-C, RK3572), `imx8mn` (the NXP i.MX 8M Nano EVK, issue #7) for the boards the slice was run on by ssh or
  by hand; `host` for the host harness;
- `set`: what ran, the tree file's stem (`gles3` for
  `tools/cts/am62p-gles3-tree.txt`), `gles2`, `es2`, `gltest`, `glmark2`,
  `sweep`, `uboot`; for `t6-gles2` and `imx95-gles2` the session
  (`smoke`, `S1` … `S4`, with a letter for a split or rerun) follows;
- `sha8`: the `origin/main` commit the board images were built from —
  board images are built from `origin/main` alone;
- `suffix`: what tells slices of one commit apart: `rowsAA-BB` when a tree
  ran in several slices (the rows of the tree file this slice covers,
  counted from 1: `rows01-15`; `rows00-15` where a table counts from 0),
  or a word (`aborts`, `aborts2`, `map`, `rerun`, `fbo`, `tex1`, `s32c`).

Earlier slices predate this name and stand as they are: the Mali session
records (`<date>-<set>`, described by `tools/mali/sweep_passsets.py`), the
Pi 4 slices `2026-10-31-pi4-gles3-a`, `2026-11-pi4-gles3-b` and
`2026-11-pi4-gles3-c` (`<date>-<board>-<set>-<letter>`, the plan item's
letter), and the MP2 slices `2026-11-mp2-gles2-p9` and `2026-11-mp2-gltest-p9`
(`<set>-<phase>`, no commit in the name). From 2026-12-07
`slices.py check` holds a new slice's name to its `slice.txt` (below).

## The slice format

Every slice holds `slice.txt`, and a slice with a per-case result holds
`cases.tsv`. These two files are all that `tools/cts/slices.py` reads, so
every view of the results is built from them alone: the current state per
board and set, and the failure families. The other files of a slice are the
record they were read from. `python3 -I tools/cts/slices.py check <dir>`
checks one slice by itself (it reads no other slice and no document); the
gate runs it on every slice (`tools/cts/slices-selftest.sh`).

There is no list of slices in this file and no total in any document: the
directory is the list, and `slices.py state` prints the totals when someone
reads them.

### slice.txt

Three `#` lines (the two SPDX lines, then a title), then one `key=value` per
line:

- `board` (required): `am62p`, `imx8mp`, `x2` (the Armadillo-X2, an i.MX 8M
  Plus board), `pi4`, `reterminal` (the reTerminal, a Compute Module 4 running
  the Pi 4's V3D 4.2 work; its slices are measured on the reTerminal, not the
  Pi 4), `pi5`, `t6`, `imx95`, `mp2`, `ok3572` (the Forlinx OK3572-C, RK3572), `imx8mn` (the NXP i.MX 8M Nano EVK, issue #7), `zero2w` (the Orange Pi Zero 2W,
  issue #31625), or `host` (the host
  harness, not a board).
- `set` (required): what ran, one word: `gles2`, `gles3`, `es2` (the dEQP-GLES2
  regression rows of a GLES3 session), `gltest`, `glmark2`, `sweep`
  (`panthor-gltest --sweep`), `uboot`, `ref` (reference programs).
- `commit` (required): the full 40-hex sha of the commit the images were
  built from. `unknown` only with `result=none`.
- `date` (required): the run day `YYYY-MM-DD`; `YYYY-MM` only for a slice
  whose day was not kept. The directory name starts with it.
- `result` (required): `cases` (the slice has `cases.tsv`) or `none` (the
  record is prose, a probe or a comparison; it has no per-case result).
- `listed` (optional, `result=cases` only): `all` (the default: every case
  the run gave a result is listed) or `notpass` (the record names only the
  cases that did not pass; an empty `cases.tsv` then means every case
  passed). The views read such slices with newer `all` slices of the same
  board and set as one state, and refuse a `notpass` slice that is newer
  than an `all` one: the cases it passed are not named. The exception is
  an i.MX8MP count-table slice whose `scope` names the tree rows it ran:
  over those rows it is a whole result, its unnamed cases passed
  (`docs/notes/slices-notpass-scope.md`). That holds for a row only while
  the slice's own count table (`results.tsv`) agrees with `cases.tsv`: when
  the table counts more not-pass results for the row than `cases.tsv` names
  (`NotSupported` cases counted, not named; the candidates of one CRC
  group, `a,b`, are one result), or has no count for it, the
  views show the row's unnamed cases as `Unresolved`, not as `Pass`. The
  table also counts cases outside the mustpass list; one it names is left
  out of the comparison, one it only counts cannot be told apart and leaves
  the row `Unresolved`. A slice without a count table is read as passed.
- `value` (optional): the unit of `cases.tsv`'s value column, for example
  `ms` (glmark2: milliseconds a frame).
- `variant` (optional): a word for a run that is not the default build (a
  knob on, a prediction commit on top of main). The views show a variant
  apart, never mixed into the default state. A rerun of the default build at
  a later commit is not a variant: the newest result is the default state,
  and a campaign of one commit is read with `--commit` ("Reading the
  results"). `snir` marks the Mali shader NIR
  path from when it was opt-in; it is now the default build, which writes no
  variant, so `state` stops showing `snir` as current once the default record
  covers it ("Reading the results").
- `replaces` (optional): slice directory names, comma-separated, that this
  slice reruns at the same commit. It orders the slice after them.
- `scope` (optional): free text, the rows of the tree file the slice ran.
  A Mali glmark2 slice (`board=t6`, `set=glmark2`) says which compile path
  its build had: `scope=shader NIR path (mali-shader-nir)`, from the run's
  `meta.txt` (`shader_nir=yes`, `features=`); `mali-glmark2-build.sh` builds
  the pair with it by default, and a build without it (`shader_nir=no`)
  says `scope=old walks alone (no mali-shader-nir)`.

From 2026-12-07 the directory name is
`<date>-<board>-<set>-[<session>-]<commit, 8 hex>[-<suffix>]`, built from
these keys; `check` refuses another name. Slices made before keep their
names.

### cases.tsv

Three `#` lines, the header `case	status	value	detail`, then one line per
case, sorted by case name, each case once, four tab-separated columns:

- `case`: the dEQP case name; `gl_test.<number>.<name>` for a gl_test case;
  `glmark2 <scene string>` for a glmark2 scene, and `glmark2 score` for the
  score.
- `status`: dEQP's own word: `Pass`, `Fail`, `NotSupported`,
  `QualityWarning`, `CompatibilityWarning`, `ResourceError`, `InternalError`,
  `Crash`, `Timeout`, or `NoResult` (the case was selected and never gave a
  result). A gl_test `SKIP` is `NotSupported`.
- `value`: a number in the unit of `slice.txt`'s `value=`, or `-`.
- `detail`: the case's first message (dEQP's `  <Status> (<message>)` line,
  the runner's reason for a `NoResult`), one line; empty for a `Pass`. The
  cause-family rules match it.

A case that no row of the slice selected is absent. `slices.py cases <dir>`
writes the file from the run files a session commits: the Mali runner's
`results.tsv`, dEQP consoles, gl_test consoles, `panthor-gltest --sweep`
verdict files, the Mali glmark2 runner's `run/scenes.tsv`, a Zephyr
glmark2 console, and the i.MX8MP tree's count table (`results.tsv`: counts
per entry and the failing names only, so the slice is `listed=notpass`). A session writes it before the commit, then runs `check`.

A Pi 5 session (`board.sh pi5 tree`, `board-stage.sh pi5 deqp|common`)
copies into its slice the per-row consoles from `records/pi5/...`, redacted
(`<LABEL>.console.txt`: the rpi_5 dEQP image's `deqp: <Status> <case>` lines
and `deqp: summary` / `v3d_deqp: build <id> DONE|INCOMPLETE|STOPPED`, or the
gl_test build's `v3d_gl_test: case N PASS|FAIL|SKIP|...` and `v3d_gl_test
RECORD end`), and the verdict lines `board.sh` printed, in its `README.md`.
`slices.py cases` reads the consoles (a `v3d_gl_test` line has no case name:
the case is `gl_test.<N>`); then `slices.py check`. The slice is
`board=pi5`, `set=gles2` or `gltest`.

### Reading the results

- `python3 -I tools/cts/slices.py state [--board B] [--set S] [--mustpass
  FILE] [--cases [STATUS,...]]`: the current result per board, set and
  variant. Each case takes its status from the newest slice that has it:
  the later commit (its commit time), then the later date, then the name,
  with `replaces=` first. A whole tree run in several slices, and a rerun of
  some of its rows at a later commit, read as one state; the output names
  the commits and slices each case came from. With `--cases`, stdout holds
  only the case lines (tab-separated: status after two blanks, case, commit,
  slice, the value when the case has one, message) and everything else of the
  view goes to stderr. With `--mustpass FILE`,
  `--cases Unnamed` lists the cases of the list that no slice names (the
  rows that aborted and wrote no slice), as `Unnamed`, case, `-`, `-`.
  Without `--variant`, `variant=snir` is not printed as a current state when
  every case of it has a result in the default state of the same board and
  set, each from a slice of that board that is later in the order above than
  the `snir` slice giving the case and whose `meta.txt` says it is a
  `mali-shader-nir` build (`features=` of its `lib=` line). One line under the
  default state then names the superseded variant, its commit and its slice.
  The variant stays apart when the default state lacks a case, holds it as
  `NoResult` or `Unresolved`, or takes it from an older slice, from an
  old-walks build or from a slice that does not say, and when the `snir`
  slices do not list every case. No state mixes cases of the two. `--variant
  snir` prints the `snir` state either way, and `families` is not affected.
- `--commit SHA[,SHA...]` (`state` and `families`; lower-case hex prefixes of
  8 to 40 digits) reads only the slices whose `commit=` starts with one of
  them, so a campaign is read at its own commit while the default view keeps
  taking the newest result. The order, `replaces=` (a slice it names outside
  these is no error), the variant groups and the `listed=notpass` rules then
  hold on those slices alone. A prefix that matches no slice with cases of the
  board, set and variant asked for exits 1 instead of printing an empty
  result.
- `python3 -I tools/cts/slices.py families --board B --set S --rules
  tools/cts/<board>-<set>-families[.txt] [--cases | --tsv]`: the not-pass
  cases of the current state grouped by cause family; `--tsv` prints the
  not-pass list itself with each case's family. The rules are triage
  (causes, by case glob and message), never counts. A rules directory
  (`tools/cts/am62p-gles3-families/`) holds one file per family, its `#`
  lines the cause, one rule a line; each not-pass case belongs in exactly
  one family and each rule should match a case. The exit code does not say
  that both hold: after the view, a `no family names:` line lists each case
  that no family names and a `rule matches no not-pass case:` line each rule
  that matches none, and the view still exits 0 (`--tsv` prints neither
  line; an unnamed case has the family `unclassified` there). Only a case
  that two families name exits 1; a malformed family file exits 2. The gate's
  `tools/cts/slices-families-selftest.sh` tests this behaviour on slices and
  rules of its own, not those of the tree: a result pull request adds its
  slice and nothing else, and its new cases are triage (`unclassified`), not
  a red gate.

The `slice.txt` and `cases.tsv` of the slices made before 2026-12-07 were
added to them on that day from their own files (`slices.py cases`); nothing
else in those slices changed.

## README.md: the record itself

- **What ran, against what**: the commit the board images were built from
  (an `origin/main` commit: 8-hex short and full sha) and, when the tree was
  built from a commit on top of main (Mali's prediction commits), that commit
  too; the plan item and issue; each image's sha256 and build stamp.
- **The exact commands**, with the knobs in effect: host environment names
  (`BOARD_BOOT=uboot-mmc`, `TREE_ROWS`, `TREE_IMAGE_DIR`, `RUN_BOUND` —
  names only, never values) and the Kconfig compiled into the image
  (`CONFIG_DEQP_PVR_NATIVE_3D`, `CONFIG_GL_TEST_CASES`, the watchdog arm).
  When a farm console lease held the bridge and the board steps were done
  by hand, each `tools/board.sh` step is listed in its order, as
  `2026-10-31-pi4-gles3-a` does.
- **One verdict line per row, verbatim as `tools/board.sh` prints it** (or
  recomputed by `tools/board.sh tally`): `board.sh am62p img12 rc=0
  verdict=done boot=uboot-mmc row boot_verdict=done result=... resets=absent
  record=... back_after=531s`. A clean row is `verdict=done` with `resets`
  absent or 0; `done_with_resets`, `done_lossy` (with `lost=<n>`),
  `done_stopped` (dEQP ended the session early),
  `scan_failed`, `died_after=<stage>` and a row that took the 600 s RTI
  watchdog are named as such, with the rerun that replaced them.
- **Resets**: per row and for the session — GPU recoveries (AM62P: from the
  console, `board.sh`'s `pvr_resets`) and board reboots (an unchanged
  `boot_id` across the session shows none).
- **Span**: the session window (board clock, timezone) and each row's time
  (`back_after`; for dEQP also the span from the
  first to the last `Test case` line, `tools/cts/README.md` section 2e).

## Other files a slice holds

Whatever its record re-reads from: per-row consoles (`<LABEL>.console.txt`)
and tallies (`<LABEL>.tally.txt`), the whole-slice `table.txt`, the boot
`cycles.txt`, `*.verdicts.txt` and `predictions.txt` (the Mali records),
board reference programs (`*.c`), scrubbed console excerpts. Every committed
`.txt` starts with three `#` lines (SPDX twice, then a title), as the
existing log text files do; the tally reads past them. Raw captures stay
out.

## t6-gles2 slices: the NanoPC-T6 dEQP-GLES2 runs

`<YYYY-MM-DD>-t6-gles2-<session>-<sha8>` (`<session>` is `smoke`, `S1` … `S4`,
as the runner's `--session`; `<sha8>` is the `commit` of `meta.txt`) is what
`tools/cts/mali-deqp-run.sh --out` writes, redacted, from a run of
`tools/cts/mali-gles2-tree.txt` rows over the board's Armbian
(`tools/cts/README.md` section 6). It holds no README of its own kind of
console: the board's output is the files below, and the record's text is the
commit message that adds it. Its files:

- `meta.txt`: `key=value` lines: `commit` (the `origin/main` commit the
  `deqp-gles2` and the `libGLESv2.so.2` / `libEGL.so.1` were built from; the
  runner refuses a build whose commit is not on `origin/main`), `session`,
  `rows` (`A-B` of the tree table), `reruns` (only in a rerun slice:
  the earlier slice directory names it replaces the Lost rows of, comma-separated;
  the runner's `--reruns`), `tree`, `lib` (the libraries' build stamp or
  sha256), `started`, then `boot_id_before`, `kernel` (`uname -r`),
  `boot_id_after` and `ended`. `boot_id_after=unknown` marks a run that stopped
  early.
- `chunks.tsv`: a header line, then one line per tree row run:
  `row label cases status seconds kmsg resets ssh_after boot_same exit_line`.
  `status` is `done`, `crash`, `hang`, `fault` (kernel lines with panthor
  resets or faults between the chunk's markers) or `lost`; `kmsg` is the
  number of kernel lines between the markers, `resets` the panthor job-timeout
  and reset lines among them, `ssh_after` whether the board answered ssh
  after the chunk (`yes`/`no`), `boot_same` whether `boot_id` was unchanged,
  `exit_line` the last `yakogl-mali-exit:` line. `-` is an unknown value (a row
  never run, a lost capture).
- `results.tsv`: a header line, then `case status detail` per case of the rows:
  dEQP's status and its Result text, or `Lost` with `chunk-crash`,
  `chunk-hang`, `board-lost`, `not-run` or `wrong-lib` as the detail.
- `refusals.tsv` (slices since 2026-11-15): a header line, then `case refusal`
  for each case whose log holds one: the first shader or program info log in
  which the library refuses, whitespace folded (dEQP logs an info log in two
  forms, `<InfoLog>` and a `Section` named `Info Log`; both are read). The
  tally takes a case's cause from it.
- `refusals/<label>.txt` (optional): one chunk's stdout and stderr merged, in
  the order the process wrote them: dEQP's `Test case '<case>'..` lines and
  the backend's per-draw lines `yakogl-mali-refusal: <errno> <reason>`
  (`<reason>` is the bare word `errno` when the cause was already logged
  elsewhere). Only `mali-deqp-tally.py --tally --per-case` reads it: a
  refusal belongs to the last `Test case` line before it, the case's first
  line is its cause, and a case without one, or a chunk without the file,
  keeps the default cause. The `yakogl: a draw was refused:` line (first
  refusal of the process only) is not used. Caveat: dEQP's stdout buffering
  into a file can reorder lines against the `Test case` lines, so check the
  order in the raw `.out` before trusting a slice; the library's rate limit
  also writes nothing for two consecutive cases that fail on their first
  draw for one reason (`docs/notes/mali-frame-refusals.md`).
- `kmsg/<label>.txt`: the kernel lines between that chunk's markers, to be
  classified with `tools/cts/mali-kmsg.py` (`docs/notes/mali-panthor-kmsg.md`).
- `<file>.license` beside each of them (the runner writes it since
  2026-11-15): the licence of our results.

The raw `.qpa`, stdout and stderr and the whole `dmesg` capture stay in the
runner's `RAW_DIR` and are never committed. A slice is checked for the
redaction rules below by the runner itself; read it again before committing.
`tools/cts/mali-gles2-tree.txt` is the four-session tree table and
`tools/cts/mali-deqp-tally.py` the cover check and tally over slices
(`docs/es2/board-recipe-mali.md` section 7); this section describes the
slice, not them.

## zero2w-gles2 and zero2w-gles3 slices: the Orange Pi Zero 2W dEQP runs

`<YYYY-MM-DD>-zero2w-<gles2 or gles3>-[<session>-]<sha8>` is what
`tools/cts/pf-deqp-slice.py slice` writes from a `pf_deqp` run on the board
(`tools/mali/panfrost/README.md`, "pf_deqp"). It has the files of a t6-gles2
slice above (no `shaders.tsv`, no `refusals/`), with these differences:

- the set is the dEQP module of the run's cases, one a slice; `meta.txt`
  `tree=` is that module's mustpass list and `lib=` ends in what the library
  was built with, `features=report-es2` for `gles2`, `features=none` for
  `gles3`;
- the date is the laptop's clock at the fetch (`meta.txt` `fetched=`): the
  board has no RTC, so `started` and `ended` are `unknown`;
- `meta.txt` adds `board=orangepi-zero2w`, `gpu`, `driver` (panfrost's), `cts`
  (the VK-GL-CTS commit) and `fetched`;
- a chunk is one dEQP child (`p<N>`); `ssh_after`, `boot_same` and `exit_line`
  are `-`, and `kmsg` and `resets` are `-` when the board's dmesg lacks the
  child's markers; only a chunk with kernel lines has `kmsg/p<N>.txt`;
- `results.tsv` can say `Fault` or `JobTimeout` (pf_deqp's words), which
  `cases.tsv` reads as `Crash` and `Timeout`.

## Superseded slices

When a later campaign of the same board and set covers the same tree, the
earlier campaign's slices are removed from the tree in one commit, so that
the merge check and `slices.py state` see one campaign commit. The
commit's message names the last commit that still holds them: git history
keeps them, and `git show <that commit>:tools/cts/log/<dir>` (or
`git checkout <that commit> -- tools/cts/log/<dir>`) reads them back. No
slice is renamed, and no copy, table or count of the removed slices is kept
in any document.

A campaign is finished when every entry of its tree has a record of the
campaign commit and `imx8mp-gles3-merge.py --check` over those records names
one campaign and nothing else. A finished campaign then retires the older
slices of its board and set: the commit that completes it removes them, as
paragraph 1 above says. An unfinished campaign keeps them, as the records of
the entries it has not re-run at its own commit yet.

The i.MX8MP dEQP-GLES3 campaign commit is declared in one place,
`tools/cts/imx8mp-gles3-campaign.txt`, and `imx8mp-gles3-acceptance.sh` and
`imx8mp-gles3-report.py` read only the slices of that commit. A campaign at
another commit changes the declaration, never the record directories: no
slice is deleted or renamed to make a check pass while its entries are still
needed by the campaign the declaration names. The declared campaign's slices
must be in the tree for its acceptance checks to pass; a slice removed with
an earlier campaign comes back with
`git checkout <commit that still holds it> -- tools/cts/log/<dir>`, in a pull
request of its own.

## Redaction: what must never appear

Board addresses are environment (CLAUDE.md): nothing under `tools/cts/log/`
carries `BOARD_HOST` or `BOARD_UART` values — no user@host logins, no
machine or board host names or SoM serials, no tailnet / LAN / IPv6
addresses, no `host:port` pairs, no port numbers, no `/dev/tty…` paths or
UART device names, no credentials or keys. Environment **names** are fine;
values are not. `tools/board.sh redact_dir` scrubs the copies it keeps:
host words → `<board-host>`, IPv4 → `192.0.2.<n>`, MAC →
`02:00:00:00:00:<nn>`. A hand-made console excerpt is scrubbed the same way
— keep the run's result lines, drop login banners and pointer dumps, name
what remains `<board-host>`, `<host:port>` or `<ipv6>` — and before
committing, read the file for `@` logins, dotted-quad numbers, `:`-ports
and `/dev/`.
