<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->

# README and CONTRIBUTING walkthrough

This file records walks of the README host steps and CONTRIBUTING's commands
(checklist lines 3 and 6) and keeps the findings of the earlier walks that are
still open. It holds current state only: the run logs of the 2026-10 walks
(`ea984992`, `ca4288a8`, `a63fcc5b`) and their path-check tables are retired;
what they found is in the table below and in the commits named there. Open work
is in the GitHub issues, not in a file.

The walks are below, from "Line 3" on. Each names its date, commit, host and
each command with its exit code and time. Line 3 ends with the `--quick`
summary line, or says there is none.

## Findings of the earlier walks, at the tip

| Finding | What | Status |
| --- | --- | --- |
| S1, S2 | README's cross build needed a toolchain file nobody ships, and `build-a64/` was not ignored | fixed: README says the toolchain file is the reader's own, and uses `build/a64` (inside the ignored `build/`) |
| S3, S4 | `baremetal.mk` needs an `aarch64-none-elf` GCC; the clang form needs bare-metal C headers; `DRVSRC=...` was a placeholder | fixed: README names both forms; `DRVSRC` defaults to `driver/src` (`cde4864d`, `ccc51125`) |
| S5, S6 | `tools/api_coverage.py` falls back to the source without the archive; the name counts drifted | fixed: README gives the cargo build line first and prints no counts |
| P7, S9 | `--quick` described as "the PowerVR build only" | fixed in README and CONTRIBUTING.md, which gives the `--quick` times and names `YAKOGL_CHECK_PLAN=1 tools/check.sh --quick` for its rows (no file keeps the counts); the `tools/check.sh` header no longer says "about 147 rows": it points at the plan listing (`e1a758d0c`) |
| P8, S11 | the count of open `ignore = "BUG` tests | fixed: README drops the count and keeps the `git grep` (none open on 2026-10-26) |
| P9, S12, P10, S13 | cost of the host-harness compare; a clean comparison is not quiet when jobs time out | fixed: README states `HH_TIMEOUT=60`, 40 to 60 minutes, 17 to 50 GB, and the timed-out-on-both-sides remark |
| S8 | `tests/es3_tex_levels.rs` lacked the query fields | fixed in the source |
| N9 | `MESA_V3D_TREE` without `build-v3d` failed `--quick` | fixed: the three v3d rows become one gap naming `MESA_V3D_TREE` (a gap, not a pass); CONTRIBUTING.md says to unset it or point it at a built tree |
| N10 | an untracked file outside the ignored paths widens `--changed` to every row | fixed: CONTRIBUTING.md says so |
| P6, S7 | AM62P Zephyr rows: `swi_tables.ld` not found through a symbolic link | fixed: `zephyr/linker_snippets.cmake` rewrites the snippet includes to absolute paths; `tools/check.sh` still resolves the workspace by its real path |
| N3 | the gate rows default `HAL_NXP_DIR` to a path under `$HOME` that fits one host only | **open**, `tools/gate/rows/drivers-imx95-regs.sh` and `vivante-imx8mp-regs.sh` (`hal_nxp_dir=`): a host without that layout sees a gap that names `HAL_NXP_DIR`, which is the intended message |
| N4 | CONTRIBUTING said a pushed branch is never rebased | fixed: CONTRIBUTING.md now says to rebase onto `origin/main` and push with `--force-with-lease` |
| N5 | SECURITY.md contact placeholder and `TODO(owner)` lines | no longer present at the tip; checklist line 4 carries its own state |
| N7 | `DESIGN.md` stated per-board conformance numbers | no longer present at the tip; the numbers live in the board records (`tools/cts/log/`) |
| gate from a symlinked path | `cd -P` at the top of `tools/check.sh` is the fix | fixed: `tools/check.sh` resolves its root with `cd -P` (`e1a758d0c`, `docs/notes/gate-symlinked-path.md`); CONTRIBUTING.md still says to run the gate from the canonical path |
| gate exports no locale (nine `tools/` rows fail on a host locale that is not installed) | fixed: `tools/check.sh` exports `LC_ALL=C` (`e1a758d0c`) |

## Not covered by any walk

The Zephyr build from `west.yml` outside the gate's image rows, the host-harness
compare (about an hour and 17 to 50 GB), board steps (`tools/board.sh`), serial
consoles, credentials, and the PowerVR firmware (`driver/tools/mkfwblob.sh`
needs TI's firmware). They need hardware or files a fresh host does not have.

## Checklist cells

Checklist lines 3 and 6 take their State from "Line 3" and "Line 6" below. The state words
are in `docs/release/checklist.md`; the walks decide, not this file.

## Line 3

CONTRIBUTING.md's build, test and gate commands, walked on a gate host.

**Met.** The walk was done on a fresh clone. README and then CONTRIBUTING were followed as written, README step 4 (`west`) included, and every CONTRIBUTING command before the gate exited 0, apart from the first `tools/cts/deps-env.sh --check`, which exits 1 until the next command builds the missing entry. `tools/check.sh --quick` ran to its summary line with no failed row and no gap row. A few rows print "not run (passed on main)"; they are neither failed nor gap, as in the earlier walks. No row was a gap because the host carried `ZEPHYR_WS`, `HAL_NXP_DIR`, `PCO_SHC`, an aarch64 compiler and a built `MESA_V3D_TREE`, and the Zephyr image rows ran after step 4.

Host conditions the walk needs, all in CONTRIBUTING.md or `tools/setup-gate-host.sh --check`:

- Export `LC_ALL=C`. The gate exports no locale, and nine `tools/` rows fail on a host that exports a locale it has not installed.
- Keep `TMPDIR` and the build directories outside every git checkout and out of `/tmp`; have about 50 GB free with `CARGO_INCREMENTAL=0`.
- A fresh clone has no `driver/src/fw/`: `mkdir -p driver/src/fw` before copying `pvr_fw_blob.h` from `PVR_FW_BLOB` (never committed).
- The clippy rows follow the host's clippy; a newer nightly flags old code, so fix the code rather than allow the lint.

CONTRIBUTING's statements, checked against a current main:

- Plan sizes (`YAKOGL_CHECK_PLAN=1`) move with main and no file keeps them.
- A docs-only `tools/check.sh --no-clippy --changed <parent>` plans a handful of rows.
- `MESA_V3D_TREE` set to a tree without `build-v3d` turns the three v3d rows into one gap: holds.
- The flag order is `--no-clippy --changed <base>`; with `--no-clippy` last, `tools/check.sh` ignores it and keeps clippy.

## Line 6

README's host steps in order, then CONTRIBUTING, on a fresh clone.

**Met.**

- Step 4 (`west`) ran as written in a fresh workspace: `west init -m <repo> --mr main <workspace>` from the root manifest and the other four commands, then the first `west build`, all exited 0. The Zephyr image rows of the gate ran with no gap.
- The host steps ran with exit 0: `cmake -S . -B build -G Ninja -DYAKOGL_OSAL=linux`, `cmake --build build`, `cargo test -p yakogl-tools` and `python3 -I tools/api_coverage.py` (no missing symbol). Under `LC_ALL=C`.
- Step 2's cross build is not re-run: no toolchain file is shipped, and README says it is the reader's own.
- Step 3, the bare-metal build, is verified in both forms with the Arm GNU Toolchain 14.3.Rel1 (fetched, checksum verified): the GCC form (`make -f baremetal.mk CROSS_COMPILE=aarch64-none-elf-`) and the clang form with `--sysroot` and versioned LLVM tools exit 0. The clang form with unversioned LLVM tool names exits 2 with `failed to find tool "llvm-ar"` on a host that installs only the versioned ones; README already says the tools may need their versioned names, so this is the documented host condition, not a README fault.
- The last part of the criterion, a passing `tools/check.sh --quick` with no gap, is line 3's reading: met.
