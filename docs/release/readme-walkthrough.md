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
| P7, S9 | `--quick` described as "the PowerVR build only" | fixed in README and CONTRIBUTING.md, which gives the `--quick` size and times; the `tools/check.sh` header no longer says "about 147 rows": it points at the plan listing (`e1a758d0c`) |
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
are in `docs/release/checklist.md`; the walks decide, not this file. Both read
**met** since the fresh-clone walk of `1258e7c7` (2026-12-11) in "Line 3",
whose `tools/check.sh --quick` ended "1399 ok, 0 failed, 0 gap(s)".

## Line 3

CONTRIBUTING.md's build, test and gate commands, walked on a gate host.

**Met: fresh clone of `1258e7c7` (2026-12-11), green.** The walked commit is
`1258e7c7` ("tests: es3_formats_v3d's compiler and GL rig tests take one lock,
the compile key is one per process", 2026-12-11), the tip of `origin/main` when
the walk started, fetched over HTTPS. It includes the `tools/check.sh` fix of
the earlier findings (`cd -P` at the top, `export LC_ALL=C`). README and then
CONTRIBUTING were followed as written in a fresh `git clone`, every command
under `LC_ALL=C`; the README part is in "Line 6" below. `tools/check.sh
--quick` ran once, detached (its time is above the 2 h command limit), and
ended with the summary line:

> check.sh: 1399 ok, 0 failed, 0 gap(s) (a gap was not run: it is not a pass), 0 skipped (every row), 0 clippy rows left to the nightly, 0 not run (passed on main) in 16716s; test binaries: 2348 run, 0 skipped (passed on main); runner: cargo-nextest 0.9.148 (cd1d6d546 2026-10-07) (the rows that read libtest's output run the binaries concurrently)

then `check.sh: clean`, exit 0. The plan listing of the same commit
(`YAKOGL_CHECK_PLAN=1 tools/check.sh --quick`) names 1399 rows, so every
planned row ran and was ok; no row was a gap.

- Host: Linux 7.0.0-43-generic x86-64, 4 cores, 7 GB of memory, rustc 1.99.1
  (58cf8f9c3 2026-10-13), clippy 0.1.99. The host's stale cargo cache
  (`ci-target/debug`, 154 GB, last written 2026-11-19) was pruned before the
  walk (173 GB free after), so the `--quick` time is a cold build on a small
  host, not a warm reading.
- Before the walk the host lacked four dependency entries and the Mesa
  etnaviv tree; they were built into the host's dependency layout
  (`$CONNECTED_DEPS_DIR`) with the commands CONTRIBUTING and
  `tools/setup-gate-host.sh --check` name, in the rows below.
- The gate's environment: `set -a; eval "$(tools/cts/deps-env.sh)"; set +a`
  (CONTRIBUTING's `export $(tools/cts/deps-env.sh)`, in the form that
  keeps values with spaces), `MESA_ETNA_TREE` set to the tree
  `tools/vivante/mesa-etna-build.sh` made, `MESA_V3D_TREE` unset,
  `CARGO_INCREMENTAL=0`, run from the clone's canonical path.

| Step | Command as written | Exit | Wall time |
| --- | --- | --- | --- |
| clone | `git clone https://github.com/signal-slot/yakogl.git <clone>` | 0 | 20 s |
| layout check | `tools/cts/deps-env.sh --check` | 1 | <1 s |
| build entry | `tools/cts/deps-env.sh --build MP2_QEMU` | 0 | 321 s |
| build entry | `tools/cts/deps-env.sh --build UBOOT_V2023_10_SRC` | 0 | 18 s |
| build entry | `tools/cts/deps-env.sh --build DEQP_GLES2_TEST_DIR` | 0 | 2 s |
| build entry | `tools/cts/deps-env.sh --build DEQP_ES2_PROGRAMS` (builds `HOST_DEQP_CTS` first) | 0 | 705 s |
| Mesa etnaviv tree | `tools/vivante/mesa-etna-build.sh` | 0 | 357 s |
| PowerVR header | `mkdir -p driver/src/fw && cp "$PVR_FW_BLOB" driver/src/fw/` | 0 | <1 s |
| export | `set -a; eval "$(tools/cts/deps-env.sh)"; set +a` | 0 | <1 s |
| layout check | `tools/cts/deps-env.sh --check` | 0 | <1 s |
| host check | `tools/setup-gate-host.sh --check` | 0 | 4 s |
| plan size | `YAKOGL_CHECK_PLAN=1 tools/check.sh --quick` | 0 | 3 s |
| gate | `tools/check.sh --quick` | 0 | 16717 s |

The first `deps-env.sh --check` exits 1 until the builds after it make the
missing entries (`DEQP_GLES2_TEST_DIR`, `DEQP_ES2_PROGRAMS`, `MP2_QEMU`,
`UBOOT_V2023_10_SRC`). `tools/setup-gate-host.sh --check` after the export
exits 0 with warnings only: the free disk below a full run's 220 GB, no
`aarch64-linux-gnu-gcc` (the Zephyr SDK of the layout is the aarch64
compiler), and no `V3D_SHC` (no `--quick` row needs it). Run before the
export and the header copy it exits 1, as CONTRIBUTING's order implies.

The earlier readings are superseded: `4f34ffb8` (2026-11-26, "488 ok, 7
failed, 0 gap(s)") and `a06902bd` (2026-11-26, "553 ok, 6 failed, 0
gap(s)"), red on clippy rows that `36c51e9a`, `6a54408d` and `e52f2e3f`
fixed, and the green `570cd8c6` (2026-11-12, "181 ok, 0 failed, 0 gap(s)").

## Line 6

README's host steps in order, then CONTRIBUTING, on a fresh clone.

**Met through the `1258e7c7` walk (2026-12-11).** README's host steps ran as
written in the fresh clone of "Line 3", under `LC_ALL=C`, on the same host,
and CONTRIBUTING's commands after them end in the passing `tools/check.sh
--quick` with no gap recorded there, the last part of the criterion.

| Step | Command as written | Exit | Wall time |
| --- | --- | --- | --- |
| 1 configure | `cmake -S . -B build -G Ninja -DYAKOGL_OSAL=linux` | 0 | 1 s |
| 1 build | `cmake --build build` | 0 | 64 s |
| host tools test | `cargo test -p yakogl-tools` | 0 | 92 s |
| API coverage, archive | `cargo build -p yakogl-capi --features gpu-powervr,mesa-reference-table` | 0 | 24 s |
| API coverage | `python3 -I tools/api_coverage.py` | 0 | <1 s |
| 3 GCC form, Arm GNU on `PATH` | `make -f baremetal.mk CROSS_COMPILE=aarch64-none-elf-` | 0 | 40 s |
| 3 clang form, `--sysroot`, versioned tools | `make -f baremetal.mk CC='clang --target=aarch64-none-elf --sysroot=<arm-gnu>/aarch64-none-elf' AR=llvm-ar-21 NM=llvm-nm-21 OBJCOPY=llvm-objcopy-21` | 0 | 40 s |

Outputs: `cmake --build build` ended `-- assembled <clone>/build/libyakogl.a
(73 runtime symbols made local)`; `cargo test -p yakogl-tools` "128 passed;
0 failed"; `api_coverage.py` `SUMMARY declared=186 exported=321
exported_source=nm:...` with every missing count 0 and `PINNED
missing_gl2=0 missing_egl=0`; both bare-metal forms `-- assembled
<clone>/build/bm/libyakogl.a (132 runtime symbols made local)`, with
`build/bm` removed before each. `<arm-gnu>` is the Arm GNU Toolchain
14.3.Rel1 for `aarch64-none-elf`, fetched from Arm with its sha256
(`ebaf2d47...3d2be9`) equal to Arm's `.sha256asc` and kept in the host's
dependency layout. The cargo commands built into the gate's shared target
directory (`CARGO_TARGET_DIR` of the host), which the prune above had
emptied.

Not re-run in this walk: step 2's cross build (no toolchain file is shipped;
README says it is the reader's own), and step 4 (`west`) in a fresh
workspace, which `--quick` does not reach (it leaves out the Zephyr images).
Step 4 was last walked at `4f34ffb8` (2026-11-26): all five README step-4
commands and the first `west build` exited 0 (`west init -m <repo> --mr main
<workspace>` from the root manifest), and the 33 Zephyr image rows of the
full gate exited 0 with no gap. README's host-test `cargo test` lines are
not run one by one: the `--quick` plan runs those feature sets as rows. On a
host whose LLVM tools are installed only versioned, the clang form with the
unversioned names (`AR=llvm-ar ...`) fails with `failed to find tool
"llvm-ar"` (exit 2, `40b44800` re-walk); README already says the tools may
need their versioned names.
