<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# CLAUDE.md

Read `CONTRIBUTING.md` (how a change reaches main) first, and the open
GitHub issues of signal-slot/yakogl: they hold all open work, the known
defects and the next board sessions. This file is the short list.

## What to run locally

Locally you run only what you added or changed (owner's decision of
2026-11-12):

- The tests you added or changed: `cargo test --test <name>` with the
  feature sets named in that test's header.
- `cargo fmt --check` on the files you touched; `cargo clippy` on the crates
  you touched, if it is quick. A docs-only change needs none of this.
- Before you push, the three checks every change reaches, about a minute
  together: `python3 -I tools/source_rules.py`,
  `tools/gate/rows/licence-audit.sh` (a new file needs its SPDX header or an
  allowlist row) and, on the commits, `python3 -I
  tools/release/redaction-scan.py --since origin/main HEAD` (what the new
  commits and their messages bring; exit 0 or 3 is clean; a record slice's
  console text is where its findings come from). A pull request
  waits for a runner far longer than they take, and they were the only
  failing rows of 19 of the 24 red pull-request gates looked at on
  2026-12-10.
- Do **not** run `tools/check.sh` (`--changed`, `--quick`, `--local` or full)
  locally. A full or `--quick` run takes from tens of minutes to over an hour
  (a full run on a CI runner, about 2 h 45 min) and the pull request's CI runs the same rows. The only exception is a task
  whose stated purpose is a gate walk (for example an acceptance run of the
  gate itself).

The check is the CI gate: `.github/workflows/gate.yml` runs `tools/check.sh`
on every pull request (`--no-clippy --changed <merge base>`: the rows the
diff reaches, no clippy), on every push to main (the rows the landings since
the last finished push run reach, no clippy; docs/ci.md, section 10),
nightly on main's tip and when started by hand (every row). How to read its
log:

- Green is "N ok, 0 failed, 0 gap(s)". A `gap` row (Zephyr images, hal_nxp,
  pco_shc, aarch64) is a step that could not run; it is not a pass.
- A pull request's run starts no row after the first failed one
  (`--stop-at-failure`, owner, 2026-12-22): the summary names the failed
  rows ("check.sh: failed: <row>") and counts the "rows not started after a
  failed row". A row left may fail too; the next run shows it.
- `--quick` is most of the full plan's rows; `--local <base>` is the local
  set for a diff that reaches everything (`src/gl`, `src/shaderc`,
  `tools/check.sh`, `Cargo.toml`, ...). The CI does not use them.
- Exit 2 before any row: the gate could not start (cargo, rustfmt or clippy
  missing from the toolchain). That is the runner, not the code.

A pull request's CI gate runs `--no-clippy --changed <merge base>`: no
clippy row (owner, 2026-11-13). The clippy rows run in the nightly gate on
main, which is clippy's gate. Run clippy yourself on the crates you touched
when it is quick (`cargo clippy -p <crate> --all-targets`, with the crate's
feature set from `tools/check.sh`); `tools/check.sh --no-clippy ...` leaves
the rows out locally too, counted as "clippy rows left to the nightly".

## No stopgap fixes for a bottleneck

Owner's rule, 2026-12-06. When something is slow, waits, collides or fails
often (CI time, a check that did not run, merge conflicts on a shared file,
a board or farm wait), do not make the symptom go away: do not rerun until
green, widen a limit, run everything, or add a check or a table on top of
the thing that hurts. First say what the thing is for and whether it can
stop existing; then remove or redesign the cause.

The only exception is an emergency (main is red, a board or the farm is
down, data is at risk). Then a workaround may land. Write it as temporary,
with the condition that removes it, and start the root fix at once.

Example: `tools/cts/RESULTS.md` was a hand-kept copy of the run records.
Three fixes in a row added gate machinery around it before it was removed
(issues #25243, #25294).

## Common failures and how to avoid them

- **Two green pull requests, red main.** Each pull request's CI checks it
  merged onto main as it is when the job runs, not with what lands later,
  and a merge does not wait for that run (docs/ci.md, section 10). On
  2026-10-14 #787 added two fields to `YakoglBackend` (`generate_mipmap`,
  `return_mipmap_chain`) while #772 and #782 had just added
  `tests/es3_caps.rs` and `tests/es3_blit_ds.rs` with struct literals that
  lacked them: main then failed to compile those tests in 5 rows of
  `--quick`. When you add a field to a table struct, grep `tests/` for every
  literal of it (`grep -rl 'YakoglBackend {' tests src`) and recheck against
  the latest main before merging.
- Bare `cargo clippy --all-targets` fails with hundreds of errors: the crate
  needs a feature set. The CI gate supplies them; locally use the feature
  sets named in the test's header.
- Clippy follows the host's nightly (no rust-toolchain file); a newer clippy
  flags old code. Fix the code; do not `allow` a lint blindly.
- `gap` rows (Zephyr images, hal_nxp, pco_shc, aarch64) need `ZEPHYR_WS`,
  `HAL_NXP_DIR`, `PCO_SHC` (`tools/setup-gate-host.sh --check`). A gap is
  not a pass; never silence it.
- `MESA_V3D_TREE` set to a Mesa tree without `build-v3d` makes the three v3d
  rows one `gap` naming `MESA_V3D_TREE` (not a pass, the gate stays red).
  Unset it to run the vendored reference build, or point it at a built tree
  (`tools/v3d/README.md`).
- Generated files (`src/pvr/internal.rs`, `src/vivante/internal.rs`,
  `tests/reference/*.rs`, `tests/fixtures/`) are regenerated in the same
  commit as the change that moves them; the gate compares the bytes.
- Open work, known defects and board to-dos are GitHub issues, never a
  file in the tree (the old hand-off file was retired on 2026-10-19). A result
  that finishes, changes or finds one updates the issue: a comment with the
  commit and the record, closed when done, a new issue for a new item.
- A board result is its record. The raw run directory stays under
  `records/` on the host (gitignored); the redacted slice that reaches the
  tree is `tools/cts/log/<date>-<board>-<set>-<sha8>[-<suffix>]/`
  (`tools/cts/log/README.md`). A pull request with a result adds that slice
  directory and nothing else. No count, score or commit of a result is
  written into a document (README, docs, website). What a session found goes
  into the commit message and the issue; a cause or a design that code
  relies on goes into `docs/notes/` (`docs/README.md`).

## Do not touch

- `third_party/` (vendored Mesa and DDK headers; sha256 in each `UPSTREAM`).
- `driver/src/v3d/generated/`, `driver/src/pvr/generated/` (generator output).
- `driver/src/fw/pvr_fw_blob.h` (gitignored, never committed).
- Board addresses, IPs, ports, UART paths, credentials: environment only
  (the farm's board leases, `ask_farm`), never in a file or a commit.
- Do not push main by hand, force-push or rewrite main or someone else's
  branch, or delete branches. Your own topic branch is rebased onto
  origin/main and pushed with `--force-with-lease` (CONTRIBUTING.md).
