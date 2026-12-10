<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Splitting the `yakogl` crate into a workspace: where the compiler's memory and time go, the cut lines, and what each split would give (study, nothing applied)

The library is one crate of about 656,000 lines, and every feature set the
gate builds compiles all of it twice (the rlib and the `--lib` unit-test
binary). This note measures where one compile of it spends memory and time,
maps which modules of `src/` use which, names the cut lines and the cycles
that block them, estimates what four candidate splits would give, and
reports one prototype cut. No split and no profile change is applied: the
owner decides after this note.

## 1. How it was measured

- Host: Intel Core Ultra 7 155H, rustc and cargo 1.100.1, each build pinned
  to 8 logical CPUs (`taskset -c 0-7`) with `cargo -j 8`, the CI machine's
  vCPU count. `CARGO_INCREMENTAL=0`, as `gate.yml` sets it. A cold target
  directory per series, so the library is compiled from scratch.
- Each rustc ran under a `RUSTC_WRAPPER` that wraps it in `/usr/bin/time`
  (wall, user, system, maximum resident set size). Memory is given in MiB,
  the unit `tools/check_rustc_slot.py` logs (`ru_maxrss` / 1024).
- The host was shared: its load rose from about 1 to 25-47 during the knob,
  time-passes and prototype series (sections 2.2, 2.3, 5) from other work
  outside this study. Peak memory does not depend on the load (it repeated within 2%
  across series); wall and CPU seconds of those series are inflated and are
  given only to compare rows measured in the same series.
- `-Z time-passes` (with `RUSTC_BOOTSTRAP=1`) for the phases, `cargo
  llvm-lines` (built under the worktree's `build/`) for the LLVM IR by
  module.
- "Test profile" is `[profile.test]` of `Cargo.toml` (`opt-level = 3`,
  `debug = false`, codegen units left at cargo's default of 16 without
  incremental, which also turns on rustc's thin local LTO across the 16
  units). The gate builds the rlib in this profile too: its integration
  tests link it.

The feature sets are the four of the task, each with `host-test`, exactly as
`tools/check.sh` names them (`V3D_CONFIG`, `MALI_CONFIG`, and the two
`shaderc-online` rows of `CONFIGS`).

## 2. Measurements

### 2.1 One compile per feature set (load about 1 at the start of the series)

| feature set | rlib, test profile: wall / CPU / peak | `--lib` unit test: wall / CPU / peak | rlib, dev profile: wall / CPU / peak |
| --- | --- | --- | --- |
| `host-test,gpu-vivante,shaderc-online` | 30 s / 113 s / 1,293 MiB | 80 s / 319 s / 2,661 MiB | 35 s / 131 s / 1,595 MiB |
| `host-test,gpu-powervr,shaderc-online` | 33 s / 105 s / 1,389 MiB | 93 s / 379 s / 2,772 MiB | 34 s / 114 s / 1,653 MiB |
| `host-test,gpu-v3d,shaderc-online,no-shader-table` | 36 s / 116 s / 1,316 MiB | 99 s / 401 s / 3,002 MiB | 41 s / 142 s / 1,654 MiB |
| `host-test,gpu-mali,shaderc-online,no-shader-table` | 80 s / 284 s / 2,601 MiB | 192 s / 747 s / 4,549 MiB | 106 s / 416 s / 3,098 MiB |

The Mali unit-test peak agrees with the gate's (`--lib` row, 4,484 MB). The
other peaks are below the 2.3-2.7 GB that `tools/check_rustc_slot.py` books
a library rustc for: in the test profile only the Mali rlib reaches that
range; the dev profile (debug information, `opt-level = 1`) adds 260-500 MiB
to every rlib; clippy was not measured here. In `cargo build --timings` of
the rlib the library is the whole build (80.5 s of 80.9 s for the Mali set;
its only dependencies are `cc` and its two crates, for build.rs).

In every feature set the unit-test binary costs 2.6 to 3.6 times the CPU of
the rlib and about twice its memory: it is the rlib's code plus 207,000 lines
of `#[cfg(test)]` code (section 3.1), all in one rustc.

### 2.2 The profile knobs (one knob at a time, `[profile.test]` overridden by `CARGO_PROFILE_TEST_*`)

| knob | GC7000 set: rlib peak / CPU | GC7000 set: unit test peak / CPU | Mali set: unit test peak |
| --- | --- | --- | --- |
| as in `Cargo.toml` (from 2.1) | 1,293 MiB / 113 s | 2,661 MiB / 319 s | 4,549 MiB |
| `codegen-units = 1` | 1,255 MiB / 90 s | 2,644 MiB / 251 s (wall 256 s) | 4,609 MiB |
| `codegen-units = 256` | 1,227 MiB / 171 s | 2,413 MiB / 483 s | |
| `opt-level = 1` | 1,280 MiB / 157 s | 2,647 MiB / 436 s | |
| `opt-level = 0` | 1,134 MiB / 29 s | 2,326 MiB / 81 s | 4,047 MiB |
| `debug = "line-tables-only"` | 1,379 MiB / 175 s | 2,942 MiB / 594 s | |
| `debug = true` | 1,568 MiB / 243 s | 3,546 MiB / 674 s | |

CPU seconds of every row but the first were measured under the load of
section 1 and are only comparable among themselves.

Findings:

- No knob moves the peak by much. Even `opt-level = 0`, which removes almost
  all of LLVM's optimisation, leaves 87% (GC7000) and 89% (Mali) of the
  unit-test peak. One codegen unit instead of 16 leaves it where it is and
  triples the wall time.
- Debug information is the one knob that raises the peak (full DWARF: +33%
  on the unit test). `debug = false` in `[profile.test]` is already right for
  memory as well as for disk (docs/ci.md, section 6.1).
- `opt-level = 0` would cut the library's compile CPU by about 75% but slows
  the tests themselves (`opt-level = 3` was chosen for the run time of the
  compiler-heavy tests, docs/ci.md, section 3.4). It is a trade between
  build and run, not a memory fix, and is not proposed here.

### 2.3 Where one compile spends its time and memory (`-Z time-passes`)

Wall seconds under load (section 1), so the shares matter more than the
seconds. Resident memory after each phase, in MB as rustc prints it.

| phase | GC7000 unit test | Mali unit test | GC7000 rlib | Mali rlib |
| --- | --- | --- | --- | --- |
| type check | 39 s, 1,256 MB after | 45 s, 2,112 MB | 13 s, 727 MB | 24 s, 1,348 MB |
| borrow check (MIR) | 42 s, 1,879 MB | 46 s, 3,234 MB | 27 s, 992 MB | 23 s, 2,003 MB |
| monomorphisation collector | 40 s, 2,209 MB | 42 s, 3,857 MB | 5 s | 4 s |
| crate metadata (rlib only) | | | 26 s, 1,149 MB | 19 s, 2,276 MB |
| codegen to LLVM IR (peak at its end) | 70 s, 2,748 MB | 77 s, 4,644 MB | 11 s, 1,303 MB | 19 s, 2,677 MB |
| LLVM passes, in parallel with codegen | 45 s | 69 s | 16 s | 25 s |
| thin local LTO across the 16 units | 55 s | 95 s | 25 s | 49 s |
| total | 236 s | 320 s | 115 s | 152 s |

Findings:

- **The front end sets the peak.** What rustc holds after type check and
  borrow check (the HIR, the typeck results, the MIR of every function) is
  68% (GC7000) to 75% (Mali rlib) of the peak, and it is held to the end of
  code generation. The LLVM modules in flight add the rest. Memory therefore
  grows with the amount of code in one crate, not with the profile; a crate
  boundary is the only lever on it.
- **The front end is serial.** Type check, borrow check and the collector
  run on one thread: about half of the unit test's wall time, during which
  seven of the eight CPUs are idle unless another rustc runs.
- The thin local LTO step is the largest single LLVM item (23 to 32% of the
  wall). It exists because the 16 codegen units of one crate are optimised
  apart and then re-linked; `lto = "off"` in `[profile.test]` would drop it
  at the price of cross-unit inlining in the tests' code. Not measured
  further here; a profile change is the owner's call on its own merits.

### 2.4 Which code makes the LLVM IR (`cargo llvm-lines`, unit-test binary, test profile)

| group | GC7000 set | Mali set |
| --- | --- | --- |
| total LLVM IR lines | 2,706,000 | 5,069,000 |
| std/core generics instantiated over yakogl types (`Vec<T>`, iterators, `drop_in_place`, `fmt`) | 23.4% | 20.5% |
| other std/core code | 9.2% | 7.4% |
| `shaderc::online` (front end, IR, passes) | 20.9% | 10.3% |
| `gl` | 19.8% | 10.3% |
| `shaderc::online::powervr` | 10.0% | 5.3% |
| `shaderc::online::vivante` | 6.4% | 2.6% |
| the GPU's back end (`vivante`, `mali`) | 7.0% | 10.9% |
| `shaderc::online::mali` without `snir` | | 16.3% |
| `shaderc::online::mali::snir` (the shader NIR) | | 14.3% |
| everything else | 3.3% | 2.0% |

Findings:

- The PowerVR and GC7000 code generators (`shaderc::online::powervr`,
  `::vivante`) are not gated by a GPU feature: they are compiled and their
  unit tests built in every feature set, also for the V3D and the Mali, because
  the V3D and Mali code generators reuse their passes (`powervr::unroll`,
  `powervr::abi`). They are 16% of the GC7000 unit test's IR and 8% of the
  Mali's.
- The shader NIR (`snir`, 137,000 lines) is compiled in every `host-test` Mali
  build (`cfg(any(test, feature = "host-test", feature = "mali-shader-nir"))`),
  14% of that IR.
- A third of the IR is generic library code instantiated for this crate.
  After a split each crate instantiates what it uses again: this part does
  not shrink with a split and partly duplicates.

## 3. The module graph

### 3.1 Sizes

Lines per group of `src/` (test lines: files declared `#[cfg(test)] mod x;`,
and inline `#[cfg(test)] mod x { ... }` blocks):

| group | lines | of which tests | compiled in |
| --- | --- | --- | --- |
| `shaderc::online::mali` (of it `snir` 137,460) | 234,663 | 58,420 | `gpu-mali` |
| `gl` | 97,896 | 46,864 | every set |
| `shaderc::online` (front end, IR, passes, the back-end glue) | 65,756 | 22,104 | `shaderc-online` |
| `mali` | 53,457 | 26,952 | `gpu-mali` |
| `v3d` | 41,660 | 671 (its other tests are in `tests/`) | `gpu-v3d` |
| `shaderc::online::v3d` | 40,774 | 20,079 | `gpu-v3d` |
| `vivante` | 31,065 | 14,206 | `gpu-vivante` |
| `shaderc::online::powervr` | 30,911 | 5,843 | every `shaderc-online` set |
| `pvr` | 28,934 | 1,776 | `gpu-powervr` |
| `shaderc::online::vivante` | 12,360 | 4,295 | every `shaderc-online` set |
| files directly in `src/` (`backend`, `util`, `testutil`, `target_key`, ...) | 9,241 | 4,010 | every set |
| `shaderc` (the table, link, record keys, precompiled tier) | 5,719 | 937 | every set |
| `msaa_hw`, `osal` | 3,866 | 1,103 | every set |
| total | 656,302 | 207,260 | |

### 3.2 Who uses whom (non-test code)

Each line: a group, and the groups it names with a `crate::` or `super::`
path, with the number of its files that do (a script over `src/`, comments
left out):

```
gl                -> util 19, osal 14, backend.rs 20, shaderc 10, shaderc::online 3,
                     pvr 3, vivante 4, v3d 1, mali 1
shaderc, online   -> util 11, backend.rs 3, gl 10 (shaderc 2, online 3, online::mali 5),
  and codegens       vivante 5
online::mali      -> shaderc::online 50, shaderc 13, online::powervr 3
online::v3d       -> shaderc::online 16, shaderc 7, online::powervr 4
online::powervr   -> shaderc::online 15, shaderc 8, backend.rs 1, pvr 1
backend.rs        -> pvr, vivante, v3d, mali (g_backend, per-GPU constants), shaderc
pvr               -> backend.rs 5, util 3, osal 3, shaderc 4, gl 1, ds_retention 2, target_key 2
vivante           -> backend.rs 12, util 13, osal 12, shaderc 6, gl 1, msaa_hw 2, ds_retention 2
v3d               -> backend.rs 7, osal 3, shaderc 4, online 2, online::v3d 1, gl 1
mali              -> backend.rs 1, shaderc 2, online 1, online::mali 3, gl 2
util, osal        -> backend.rs (osal's heap table only)
```

The edges that matter for a cut:

1. **shaderc -> gl**: constants only, except two functions. `gl::consts`
   (GL enums), the limits in `gl::context` (`MAX_VARYING_VECTORS`,
   `MAX_VERTEX_UNIFORM_VECTORS`, `CAP_SAMPLERS`, ...), `gl::context::max_draw_buffers()`
   and `gl::state::advertises()` (the extension list, for `#extension ...
   : require`). `shaderc::precompiled`'s tests call the GL entry points.
2. **shaderc -> back end**: `crate::backend` constants that differ per GPU
   (`FRAGMENT_HIGHP`, `GLES_VS_TEX_UNITS`, `GLES_MAX_TARGETS`), and the GC7000
   back end's register limits and test knobs (`vivante::shader::constant_files_fit`,
   `vivante::regs::GC_NUM_CONSTANTS`, `vivante::knobs_lane_z`,
   `vivante::backend::READS_LANE_Z_LITERALS`), and the PowerVR's internal
   shader table in tests (`pvr::internal`).
3. **backend.rs -> every back end and shaderc**: the shared contract file
   selects `g_backend` (`&pvr::backend::yakogl_backend_pvr`, ...) and
   re-exports per-GPU constants from the back ends; it uses `ShcShader`
   and the `SHC_RT_*` constants of `shaderc`.
4. **gl -> shaderc**: almost all through `g_shaderc`, a C-ABI table of
   function pointers (`ShcBackend`), and the shared `ShcShader` struct; but
   `gl::tf_capture` (transform feedback) runs the compiler's IR evaluator
   directly (`online::{ir, eval, lower, store, arena, fmath}`).
5. **gl -> back ends**: about 25 direct references, each behind a
   `cfg(feature = "gpu-...")`: test knobs (`gc_debug_set_msaa`,
   `pvr_debug_set_narrow_la`), limits (`vivante::backend::LINE_WIDTH_RANGE`,
   `mali::backend::POINT_SIZE_MAX`), the PowerVR's target-key and MRT layout
   helpers, the GC7000's 128-bit texture companions. Everything else goes
   through `g_backend`, the C-ABI table.
6. **back ends -> gl**: a dozen uses of `gl::context` limits, `gl::srgb`,
   `gl::texture`, `gl::framebuffer`, `gl::native_vol`.
7. **back ends -> shaderc**: `release_shader`, `ShcShader` and the `SHC_*`
   constants; the Mali back end uses `online::mali` (15 files), the V3D
   `online::v3d`.
8. **inside the compiler**: `online::mali` and `online::v3d` use
   `online::powervr::{unroll, abi}`; every code generator uses the front end
   (`online::{ir, arena, codegen, lower, ...}`), and the front end calls each
   code generator (`online::backend`).

### 3.3 The cycles that block a cut

- **shaderc <-> gl** (edges 1 and 4). Breaking it needs the GL enums, the
  GL limits and the extension list moved below both (a `core` crate), and
  `gl::tf_capture`'s use of the evaluator either kept (gl above shaderc,
  serial) or put behind the `ShcBackend` table.
- **shaderc <-> back ends** (edges 2 and 7). The compiler reads the GC7000
  back end's register limits and test knobs; the back ends read the shader
  ABI. Breaking it needs the shader ABI (`ShcShader`, `SHC_*`, `release_shader`)
  and the per-GPU limits moved into `core`.
- **backend.rs <-> back ends** (edge 3). `g_backend`'s initialiser names the
  GPU's table. It has to move to the crate at the top (the facade), which
  is the only crate that knows the GPU; the per-GPU constants the contract
  re-exports go to `core`.
- **gl <-> back ends** (edges 5 and 6): small, but the 25 direct uses have to
  become `YakoglBackend` table entries or `core` constants.
- **The GPU features cross every layer.** This is the larger obstacle. Code
  that is shared in source is not shared in the build: the GL core has about
  270 `cfg(feature = "gpu-...")`, the compiler's front end about 220, the
  table and link code about 50, `backend.rs` about 45. A crate that reads
  `gpu-*` is compiled once per GPU whatever its place in the graph, and so is
  every crate above it.

### 3.4 Cut lines that are one-way today

Searched per directory (no `crate::` path out of the directory, `super::`
only into it):

- `src/shaderc/online/mali/isa/` (the Valhall instruction tables and the
  encoder; 16,540 lines): no path out at all, no feature.
- `src/mali/genxml/` (the descriptor packers generated from Mesa's v10.xml;
  23,001 lines): only its board-trace test reads `crate::mali::trace`; no
  feature.
- Nothing else of size: every other directory reaches `crate::shaderc`,
  `crate::gl` or `crate::backend`.

## 4. The candidates

Feature sets: the 36 distinct `host-test,...` sets that the full plan of
`tools/check.sh` (`YAKOGL_CHECK_PLAN=1`) builds the library in (12 PowerVR,
12 GC7000, 8 V3D, 4 Mali). A crate is compiled once per distinct value of
the features it reads plus those of the crates below it (cargo's unit hash).
Which features each group reads is the `grep` of its `cfg(feature = ...)`.

CPU model: the rlib plus the unit-test binary per feature set as measured
in 2.1 (PowerVR 476 s, GC7000 425 s, V3D 510 s, Mali 1,017 s), divided among
the crates by their share of that build's lines. It ignores the per-crate
fixed cost and the generic code each crate instantiates again (section 2.4),
so it overstates the saving somewhat.

Memory model: a straight-line fit of the measured peaks against the lines a
compile holds (2.1 and 3.1): unit test about 0.75 GiB + 0.72 GiB per 100,000
lines, rlib about 0.18 GiB + 0.69 GiB per 100,000 non-test lines (within 5%
of the four measured unit tests). It is a
rough guide; section 5 checks it on a real cut.

| candidate | crates (bottom to top) | library compiles over the 36 sets | library CPU, model | largest unit-test rustc, model |
| --- | --- | --- | --- | --- |
| today | `yakogl` | 36 | 18,960 s | 4.4 GiB (Mali), 2.6-2.9 GiB (others), measured |
| A: the compiler out | `core`, `shaderc`, `yakogl` | 10 / 22 / 36 | 14,800 s (-22%) | Mali: `shaderc` about 3.3 GiB; others: `yakogl` (gl and the back end) about 1.7 GiB, `shaderc` 1.6 GiB (V3D 1.9) |
| B: by layer | `core`, `shaderc`, `gl`, one crate per back end, `yakogl` (facade: lib.rs, `g_backend`, `g_shaderc`) | 10 / 22 / 30 / 11+11+8+4 / 36 | 13,700 s (-28%) | Mali: `shaderc` about 3.3 GiB; others: `shaderc` 1.6 GiB (V3D 1.9), `gl` 1.5 GiB |
| C: B, and the Mali code generator a crate of its own | as B, plus `shaderc-mali` above `shaderc` | as B, `shaderc-mali` 4 | as B | Mali: `shaderc-mali` about 2.4 GiB; others as B |
| D: C, and no GPU feature below the code generators | as C, with `core` and the compiler's front end GPU-independent (the per-GPU limits and switches passed in as data, not `cfg`) | `core` 4, front end about 6 | 10,400 s (-45%) | as C |

What each costs, in common:

- **The GPU feature in every layer** (3.3). Candidates A to C keep the
  `cfg(feature = "gpu-...")` in the shared code, so `core`, `shaderc` and `gl`
  are still compiled once per GPU and per ES level; the saving comes from
  the features those crates do not read (`test-knobs` in the compiler,
  `msaa-fbo`, `pvr-instance-divisor`, `color-buffer-float`, `vivante-depth-guard`
  outside the back ends). D removes the per-GPU builds of the shared code but
  is a redesign of the front end's 220 GPU switches, not a move of files.
- **Cross-crate inlining and generics.** The test profile has no LTO, so a
  call into another crate is inlined only if the callee is generic or
  `#[inline]`. The compiler's hot paths that `gl` and the back ends call
  (`release_shader`, the `ShcBackend` entries) are behind function pointers
  already; the IR evaluator `gl::tf_capture` calls is not. The release
  archives (`lto = true`, `codegen-units = 1`) inline across crates as today.
  Generic library code is instantiated again in each crate (2.4: a third of
  the IR), so the sum of the crates' CPU is above the model's.
- **`pub(crate)` becomes `pub`.** `gl` has 112 `pub(crate)` items,
  `shaderc` 79, `mali` 21; the ones used across a new boundary become `pub`
  (doc-hidden or not). The C ABI is unchanged: the `#[no_mangle]` entry points
  keep their names wherever they live.
- **Features in a workspace.** Each GPU feature has to be forwarded through
  every crate that reads it (`yakogl/gpu-mali = ["yakogl-core/gpu-mali",
  "yakogl-shaderc/gpu-mali", ...]`). Feature unification is per build, and
  every build that matters names one package (`-p yakogl-capi`, the C and
  Zephyr builds; the host tests build the facade), so a host tool's features
  do not leak into the no_std archive, as the workspace header in `Cargo.toml`
  already arranges.
- **`host-test` and the mocks.** `testutil` (the mock back ends) and the
  `host-test` switch (std, null `g_backend`) are used by the tests of `gl`,
  every back end and the compiler. They become a `core` feature and a
  test-support crate (a dev-dependency of each crate). Tests of `gl` that use
  a real back end (`gl -> vivante` in 5 test files, `-> pvr` in 2) move to the
  facade's unit tests or to `tests/`.
- **no_std and the C archive.** Each crate repeats
  `#![cfg_attr(any(not(feature = "host-test"), target_os = "none"), no_std)]`.
  `yakogl-capi` depends on the facade only; LTO in `release` and `dev-lto`
  still produces the one object `capi/assemble.cmake` needs.
- **build.rs.** It compiles Mesa's QPU packer for `gpu-v3d` and the csbgen
  wrappers for `gpu-powervr`, and sets `cfg(mesa_reference)`. The C parts go
  with their back-end crates (each gets the part of build.rs it needs); the
  `mesa_reference` cfg has to be set in every crate that reads it (`shaderc`,
  `pvr`, `vivante`), or become a feature.
- **Zephyr and the C builds** go through `yakogl-capi` with `-p` and
  forward features to it (`capi/Cargo.toml`); they see no change beyond
  the feature plumbing. `driver/zephyr/CMakeLists.txt` names only the driver
  crate.
- **The gate.** The library's rows of `tools/check.sh` build the default
  member (`-p` appears only for the other packages: `yakogl-capi`,
  `yakogl-drivers`, the tools). A split adds the new crates to `members` and, for their
  unit tests, `cargo test --workspace` or `-p` per crate in the rows; the
  scope map (`check.rows`) would map each crate's directory to its rows,
  which is also what lets a pull request that touches one crate rebuild
  only the crates above it from the runner's warm cache (docs/ci.md, 3.6).

What each gives beyond the table:

- **Memory slots.** Today a library rustc is booked at 3 GiB and the Mali
  unit test needs 4.4. With B the largest rustc of the PowerVR, GC7000 and V3D
  sets is about 1.6-1.9 GiB; with C the Mali's is about 2.4. On a 12 GB machine
  that is 5 compilers at once instead of 3 for those sets, if
  `YAKOGL_CHECK_MEM_PER_COMPILER_MB` follows the measured peaks; B alone
  leaves the Mali's `shaderc` at about 3.3 GiB, so C is what brings the Mali
  rows under the present 3 GiB slot.
- **Parallelism in one feature set.** Today the unit test is one rustc whose
  front end runs on one core for about half its wall time (2.3), and the
  integration tests wait for the rlib. With B, `gl` and each back end compile
  in parallel once `shaderc` is done (if `gl::tf_capture` stops using the
  evaluator directly, `gl` and `shaderc` overlap too), and each crate's unit
  test is its own rustc, started as soon as that crate's dependencies have
  their metadata.
- **Unit tests split per crate.** The unit tests of a feature set (3,351
  in the GC7000 online set, docs/ci.md 6.1) are in one binary today; after B they are in five, built in parallel, and a
  change to one crate relinks the test binaries of that crate and the ones
  above it only. The gate's skip of unchanged test binaries (docs/ci.md,
  3.2) then skips the others.

## 5. The prototype: the two one-way directories as crates

The two cut lines of 3.4 were made crates in the worktree, measured and
reverted (nothing of it is in the tree):

- `src/shaderc/online/mali/isa/Cargo.toml` and `src/mali/genxml/Cargo.toml`
  (packages `yakogl-mali-isa`, `yakogl-mali-genxml`, `[lib] path = "mod.rs"`, no
  features, `#![cfg_attr(not(test), no_std)]`), workspace members, optional
  dependencies of `yakogl` turned on by `gpu-mali`;
- the parents re-export them under the old names (`pub use yakogl_mali_isa as
  isa;`, `pub use yakogl_mali_genxml as genxml;`), so no use site changed;
- the genxml board-trace test, which reads `crate::mali::trace`, stayed in
  `yakogl` as a test module of `mali` (one `use` line changed).

That was 13 changed lines and two new manifests; `cargo check --lib --tests`
of the Mali set and of the two crates was clean. The genxml tests that find
the repository through `CARGO_MANIFEST_DIR` would need their path adjusted
before they could run from the new crate; only the build was measured.

`host-test,gpu-mali,shaderc-online,no-shader-table`, two cold builds of each
arm back to back, under the load of section 1 (so the CPU seconds are noisy):

| | `yakogl` rlib peak | `yakogl` rlib CPU | `yakogl` unit test peak | `yakogl` unit test CPU |
| --- | --- | --- | --- | --- |
| before | 2,596 MiB, 2,590 MiB | 426 s, 420 s | 4,545 MiB, 4,572 MiB | 897 s, 966 s |
| after | 2,356 MiB, 2,348 MiB | 446 s, 421 s | 4,201 MiB, 4,204 MiB | 890 s, 904 s |
| change | -241 MiB (-9%) | within the noise | -356 MiB (-8%) | within the noise |

The two new crates: rlibs about 245 MiB and 260 MiB peak, 3-5 s and 14-20 s
of CPU; their own unit tests 317 MiB and 388 MiB, 16 s and 35 s of CPU. Built once for
the four Mali feature sets instead of four times, since they read no
feature.

What it shows:

- The memory model of section 4 holds at this scale: it predicted -0.18 GiB
  (rlib) and -0.28 GiB (unit test) for the 26,000 non-test and 39,000 total
  lines moved; the measurement is -0.24 and -0.35 GiB.
- Moving about 8% of the Mali build's lines takes 8-9% off its peaks; a cut
  that is clean in the graph is cheap to make, with no visibility, feature
  or build-script change.
- On its own it does not change a slot: 4.2 GiB is still above the 3 GiB
  booking. The Mali unit test fits a 3 GiB slot only when the Mali code
  generator (`shaderc::online::mali`, 235,000 lines) leaves the crate, which
  is candidate C, and that one is not clean: it uses the front end in 50
  files and the front end calls it back.

## 6. Recommendation

1. **Do not change the profile to save memory.** No knob of `[profile.test]`
   moves the peak by more than 13% except debug information, which is
   already off; the peak is the front end's state (2.2, 2.3). An
   `opt-level` or LTO change is a build-versus-run trade to judge on its
   own merits, not a fix for the slot.
2. **The memory and the serial front end come from the crate's size, and
   only a split addresses them.** Of the candidates, B (core, shaderc, gl,
   one crate per back end, a thin facade) gives the most per unit of work
   that keeps the code's form: about 28% of the library's compile CPU across
   the gate's feature sets, the largest rustc of the PowerVR, GC7000 and V3D
   sets at about 1.6-1.9 GiB instead of 2.6-2.9, five unit-test binaries
   built in parallel instead of one, and per-crate rebuilds on a warm cache.
   Its prerequisite is the `core` crate that breaks the cycles of 3.3:
   the GL enums and limits, the shader ABI (`ShcShader`, `SHC_*`,
   `release_shader`), the per-GPU constants `backend.rs` re-exports, and
   `g_backend`/`g_shaderc` assigned in the facade.
3. **For the Mali rows add C**: the Mali code generator as a crate above
   the front end, which first needs the front end's calls into it
   (`online::backend` names each code generator directly today) turned into
   calls through a table or trait the code generator's crate provides.
4. **D (no GPU feature in the shared layers) is the large saving (about
   45%) and a redesign**: the 220 GPU switches of the front end and the 270
   of the GL core become data passed in by the GPU's crate. It should be
   judged as a design change of its own, after B.
5. **The two clean cuts of 3.4** can be made at any time, independently of
   the rest; they are worth doing as part of B, not as a stopgap on their own
   (section 5: they do not change a slot).
