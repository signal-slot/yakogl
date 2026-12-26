<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Splitting the `yakogl` crate into a workspace: the stages, each one pull request that keeps every gate build green

The owner decided on 2026-12-10 to split the library along candidates B and
C of `docs/notes/crate-split-study.md`: a `core` crate that breaks the
cycles, then `shaderc`, `gl`, one crate per back end and a facade that keeps
the name `yakogl`, and the Mali code generator as a crate of its own.
Candidate D (no GPU feature in the shared layers) is not approved and is not
part of any stage. This note fixes the conventions every stage follows and
the order of the stages: what each moves, what becomes `pub`, how features,
`host-test`, the mocks, build.rs and `cfg(mesa_reference)` are carried, what
the gate needs, the memory and CPU each is expected to give, and the risks.

## 1. Conventions for every stage

### 1.1 A crate is the directory its code is in today

Each new package's `Cargo.toml` is put in the directory that already holds
the code (`src/mali/genxml/Cargo.toml`, later `src/gl/Cargo.toml`,
`src/shaderc/Cargo.toml`, `src/pvr/Cargo.toml`, ...), with `[lib] path` set
to the existing file. Files do not move, with three exceptions: the `core`
crate, which collects files from several places (stages 2 and 3), a test
that has to stay with another crate (stage 1's genxml board test), and the
host tests' rig, which joins `gl` (stage 6: `src/gl/testutil.rs`). So:

- the generated files (`src/pvr/internal.rs`, `src/vivante/internal.rs`,
  `src/mali/genxml/v10.rs`, `src/shaderc/online/mali/isa/v10.rs`, the snir
  tables) keep their paths, and the gate's regenerate-and-compare rows do not
  change;
- an open pull request on a moved crate's file rebases with no conflict when
  the file itself is unchanged;
- every path that documents, comments, `include_str!`s and tools name stays
  valid.

`Cargo.toml` at the root stays the facade's manifest and the workspace's. A
parent package never builds a nested package's files: its `mod` line is
replaced by a re-export (`pub use yakogl_mali_genxml as genxml;`).

### 1.2 Module paths and test names

- A leaf crate (one whose files name nothing outside their directory, only
  `super::`) has its `mod.rs` as the crate root. Its unit tests lose the
  module prefix they had in the library binary (`mali::genxml::tests::x`
  becomes `tests::x` in `yakogl-mali-genxml`); each stage that does this
  lists the renames.
- A layer crate (`gl`, `shaderc`, the back ends) gets a new `lib.rs` next to
  its `mod.rs` that declares the old module, `#[path = "mod.rs"] pub mod gl;`,
  and imports the other crates under the names its files use
  (`pub use yakogl_core::{util, backend, osal};`,
  `pub use yakogl_shaderc::shaderc;`). The files keep their `crate::gl::...`,
  `crate::util::...` paths byte for byte, and the unit tests keep their full
  names (`gl::draw::tests::x`); only the binary they are in changes. This was
  checked on a scratch workspace with cargo 1.100.1: a test in
  `inner/gl/draw.rs` of such a crate lists as `gl::draw::tests::t`, and
  `crate::gl::draw::one()` resolves inside it.
- The facade re-exports every old top-level module (`pub use
  yakogl_gl::gl;`, ...), so `yakogl::gl::...`, `yakogl::mali::genxml::...`
  and the C symbols are what they were for `capi/`, `tests/`, the examples
  and the tools.

### 1.3 Visibility

An item used across a new boundary becomes `pub`; nothing else changes
visibility. Each stage's pull request lists them. An item that is internal
(used by another crate of the library, not meant for an application) is
marked `#[doc(hidden)]`; where a group of them is internal, it goes into a
`#[doc(hidden)] pub mod __private` of the crate rather than widening the
module it lives in. The list is the compiler's: a stage makes the move,
builds every feature set, and makes `pub` exactly what the errors name.

### 1.4 Features

Each crate declares the features its code reads (the `cfg(feature = ...)`
grep of its directory), with the same names, and the facade forwards each
of its features to every crate that reads it:

```toml
gpu-mali = ["yakogl-core/gpu-mali", "yakogl-shaderc/gpu-mali", "yakogl-gl/gpu-mali",
            "dep:yakogl-mali", "dep:yakogl-shaderc-mali"]
```

A crate that reads no feature is a `dep:` of the feature that needs it (stage
1). The back-end crates are optional dependencies of the facade, taken by
their GPU's feature. The rules of `src/lib.rs` (exactly one GPU, a shader
back end, the V3D and Mali refusals) move to `core`, the lowest crate that
reads every feature they name, so every build still stops with the same
sentence. Feature unification is per build and every product build names one
package (`-p yakogl-capi`), as the workspace header of `Cargo.toml` already
arranges.

### 1.5 `host-test`, the mocks, build.rs, `cfg(mesa_reference)`

- `host-test` is a feature of every crate that reads it, forwarded by the
  facade. Each crate root repeats
  `#![cfg_attr(any(not(feature = "host-test"), target_os = "none"), no_std)]`
  (a leaf crate that reads no feature: `#![cfg_attr(not(test), no_std)]`).
  The compile-time refusals (`host-test` on a bare-metal target, unit tests
  without `host-test`) go to `core`.
- `g_backend`: declared in `core`, defined where the GPU is known. Under
  `host-test` it is defined in `core`, null, as today; in every other build
  `core` declares it `extern` (`unsafe extern "C" { static mut g_backend:
  *const YakoglBackend; }`) and the facade defines it `#[no_mangle]` with the
  GPU's table, which is the symbol C code already reads. `g_shaderc` is
  defined in `shaderc` (`src/shaderc/mod.rs`), where its three candidates
  (offline, online, precompiled) are: it needs no declaration elsewhere.
- `testutil` (2,838 lines: the mock back ends, `TestGl`): its mocks name
  `GlContext`, so it cannot be a crate below `gl`, and a test-support crate
  above `gl` that `gl`'s own tests use would put two copies of `gl` in one
  unit-test binary (a dev-dependency cycle: two sets of globals, two
  `GlContext` types). It stays a module of `gl`, compiled under
  `cfg(any(test, feature = "testutil"))` as `#[doc(hidden)] pub mod
  testutil`; a back-end crate's tests take `yakogl-gl` as a dev-dependency
  with `features = ["testutil"]`. The few mocks that need only `core` types
  (the heap constants, the recorded memory events) move to `core` under the
  same pattern if `shaderc`'s tests need them (they need none: stage 4).
- Test support one crate's tests take from a lower crate cannot be
  `cfg(test)` there (`cfg(test)` is the crate being tested only). It is
  compiled under `feature = "host-test"` and is `#[doc(hidden)] pub`: no
  feature of its own, because `host-test` already is "this build is a host
  test" and is refused on a bare-metal target.
- build.rs: each part goes to the crate that compiles the code it serves.
  The V3D's QPU packer (Mesa's C) to `src/shaderc/build.rs`: the code that
  calls it (`online::v3d::ffi`, with the adapter `qpu_mesa.c`) is the
  compiler's, not the back end's. The PowerVR's csbgen wrappers to
  `src/pvr/build.rs`, `precompiled_table()` to `src/shaderc/build.rs` (it
  writes `shaderc::precompiled::table`; a relative
  `YAKOGL_PRECOMPILED_TABLE` is read from the repository root, as when the
  root's script read it). The `cargo:rustc-link-lib` lines then come from
  those crates, and the final link takes them as before.
- `cfg(mesa_reference)` is read in `src/lib.rs`, `gl` (one test module's
  condition), `pvr`, `shaderc`,
  `shaderc::online`, `online::powervr`, `online::vivante` and `vivante`. It
  is a build-script cfg (`mesa-reference-table`, or `host-test` without
  `no-shader-table`), so each crate that reads it needs the same build-script
  function. It is one shared file that each of those build scripts
  `include!`s (`src/shaderc/mesa_reference_cfg.rs`), so the rule exists
  once; the alternative, a `cfg(any(...))`
  written out at each use, repeats the rule about 40 times and is not
  proposed.

### 1.6 The gate

- `cargo test --features F` in the root builds the default member only (the
  facade). A crate's unit tests run only in a row that names it (`-p`). Each
  stage adds the rows for its crates' unit tests in the scopes of the
  directories it moves, and their clippy rows (nightly, like every clippy
  row).
- Per-file machinery: `declared_tests` (tools/check.sh) leaves out the files
  of a directory with its own `Cargo.toml` (stage 1), so a `tests_as_declared`
  row names one binary's tests. `tools/check_live_tests.py` reads the root
  `Cargo.toml`'s features; a `dep:` entry turns on no feature (stage 1), and
  a crate's own tests are under `src/`, never a `tests/` target, so its
  reading of `tests/` is unchanged. `tools/check_tests_reach.py` reads only
  `tests/`. The reads record (`tools/check_reads.py`)
  takes the dep-info of every `path+` package and treats any new
  `Cargo.toml` as a wide path, so it needs no change.
- From stage 4 on, a crate that reads GPU features has unit tests that
  differ per feature set, as the library's do today. Their rows are the
  whole-suite rows' companions: one row per feature set that today has a
  `--lib` row, running `cargo test -p <crate>... --lib` with the facade's
  feature set spelled per crate. They are rows of their own
  (`src/shaderc/check.rows`), not part of the whole-suite row's cargo
  invocation: `cargo_build` puts a different `-p` list in a different
  target directory, so `core` and the crate are compiled again there, and
  that is the price of leaving the whole-suite rows, `live_test_targets`
  (which gives up on any row with `-p`) and the test cache's keys as they
  are. The rows whose verdict is about the unit tests as one population
  name both packages in one invocation (`-p yakogl -p yakogl-shaderc
  --lib`): the Mali rows (declared sources, known failures), the V3D row's
  minimum count and ignored list, the compiler-less images' row. What the
  second compile costs on the gate's hosts is not measured yet: one build
  of each form on a development machine that other builds shared gave no
  usable difference (stage 4's commit message has the numbers), so the
  choice rests on the machinery it leaves alone and is open to the gate's
  own timings.
- Compiler slots: `tools/check_rustc_slot.py` books each rustc by its
  class, the measured peak of a kind of compile with a quarter on top. Until
  the split the library's classes were the crate `yakogl` (its unit-test
  binary 3.0 GiB, the Mali's 4.4 GiB). Stage 8 measured the peaks per crate
  and kind and set the classes per crate of the library (the wrapper knows
  the crate name): the crates whose compiles are larger than the catch-all
  class have a class each, the rest book the catch-all's 640 MB.

### 1.7 The expected effect, read against the gate's directories

The study's memory model (section 4 there) holds for one rustc and is used
below. Its CPU model counted a crate once per distinct value of the features
it reads, across the 36 feature sets. The gate does not share units across
feature sets: `cargo_build` in tools/check.sh gives every build (kind,
profile, features, packages, target) its own target directory (issue
#25313), so a crate that reads fewer features is still compiled once per
directory. In the gate as it is configured the split therefore gives:

- memory: the largest rustc of each feature set falls (the numbers below),
  which is what lets more compilers run at once on a runner;
- wall time: the crates of one feature set compile in parallel where today
  one rustc's serial front end holds about half the build's wall time (study,
  2.3), and each crate's unit-test binary starts when its dependencies have
  their metadata;
- CPU on a cold build: about the same as today, a little more for the
  generic code each crate instantiates again (study, 2.4);
- CPU on a warm cache (a pull request on a runner whose cache has main's
  units): only the changed crate and the crates above it are compiled, so a
  change under `src/mali/` no longer recompiles the compiler's front end or
  `gl`.

The study's -22% to -28% of compile CPU comes only with target directories
shared across feature sets, which cargo's per-directory lock is why the
gate stopped doing (section 4).

## 2. The stages

Each stage is one pull request. It keeps every build of the gate green and
every test: a test that moves keeps its name or the pull request lists the
rename, and the test-name lists (`cargo test -- --list`) of every feature set
before and after are compared in the pull request. The order makes each
stage useful on its own and keeps the later ones cheap to rebase: the moves
that touch many files (the `core` cycle-breakers) come before the crates
that only add a manifest and a `lib.rs`.

### Stage 1: the workspace's first library crates, the two clean cuts

- Moves: `src/shaderc/online/mali/isa/` becomes `yakogl-mali-isa`,
  `src/mali/genxml/` becomes `yakogl-mali-genxml` (study 3.4: no path out of
  either, no feature). Their manifests are in place, `[lib] path = "mod.rs"`,
  `#![cfg_attr(not(test), no_std)]` at the root; `gpu-mali` takes them
  (`dep:`); the parents re-export them under the old names. The genxml board
  test reads `crate::mali::trace`, so it moves to
  `src/mali/genxml_board_tests.rs`, a test module of `mali` in the library.
  The genxml tests that read the vendored XML and run the generator found
  the repository through `CARGO_MANIFEST_DIR`; they take the root three
  levels up (`repo_root()`).
- `pub`: none. Test renames: `shaderc::online::mali::isa::tests::*` to
  `tests::*` of `yakogl-mali-isa`, `mali::genxml::{tests, mesa_tests}::*` to
  `{tests, mesa_tests}::*` of `yakogl-mali-genxml`,
  `mali::genxml::board_tests::*` to `mali::genxml_board_tests::*`.
- Features: `gpu-mali = ["dep:yakogl-mali-isa", "dep:yakogl-mali-genxml"]`.
- host-test, mocks, build.rs, `mesa_reference`: none read by these crates.
- Gate: the Mali lib row (`mali_lib_tests`) also runs each package found
  under `MALI_TEST_SOURCES` (`-p <name> --lib`), its tests declared by the
  package's directory; `declared_tests` leaves nested packages out of a
  directory source; a clippy row for the two crates;
  `tools/check_live_tests.py` reads a `dep:` entry as no feature (before, a
  feature with a `dep:` made it unable to tell, which would have built all
  907 empty `tests/` targets in every Mali row).
- Effect: the study's prototype of exactly this cut, on the Mali set: rlib
  peak -241 MiB (-9%), unit test -356 MiB (-8%), CPU within the noise; the
  two crates' unit tests are 317 and 388 MiB. No slot changes (4.2 GiB is
  still above 3 GiB). Its value is the conventions and the gate machinery
  every later stage needs, on a cut with no `pub` and no feature change.

### Stage 2: `yakogl-core`, the leaves

- Moves (into `src/core/`, a new directory, `git mv`): `gl/consts.rs` to
  `gl_consts.rs`, `gl/types.rs` to `gl_types.rs`, `util.rs`,
  `msaa_store.rs`, `osal/render.rs` to `osal_render.rs` (none names
  anything outside itself), with `core`'s `lib.rs`
  (`#![cfg_attr(not(test), no_std)]`, and the library's
  `allow(non_upper_case_globals)` for the extension tokens). The library
  re-exports them under their old paths (`pub use yakogl_core::util;`;
  `gl/mod.rs`'s `pub mod consts;` becomes `pub use yakogl_core::gl_consts
  as consts;`, `osal/mod.rs`'s `pub mod render;` `pub use
  yakogl_core::osal_render as render;`). `util.rs`'s `#[path]` to
  driver/rust/src/errno_numbers.rs gains one `../`. `yakogl-tools
  gl-consts` writes `src/core/gl_consts.rs` and `abi-layout` reads
  `src/core/osal_render.rs`.
- `pub`: none (the five files had no `pub(crate)` item). Test renames:
  none; `util::tests::*`, `util::errno_numbers::tests::*` and
  `msaa_store::tests::*` keep their names and are in `yakogl-core`'s
  binary instead of the library's.
- Features: `osal-zephyr` only (`util::ERRNO`), forwarded
  (`osal-zephyr = ["yakogl-core/osal-zephyr"]`); `yakogl-core` is a
  dependency of every build, not optional.
- Gate: `core` reads no GPU feature, so its unit tests do not differ per
  feature set and run once, in a row of their own (`cargo test -p
  yakogl-core`, with a clippy row, `src/core/check.rows`) instead of a
  companion of each whole-suite row; the scope map gives `src/core/` to
  every row, as the moved files had. `tools/check_live_tests.py` cannot
  tell the features of a set that names `osal-zephyr` now (an `x/y`
  entry), which costs nothing today: no test row names it. Stage 3
  forwards the GPU features the same way and has to teach the tool that
  `x/y` on a dependency that is not optional turns on no feature of the
  library.
- Effect: under 0.1 GiB per rustc; the value is that every later crate can
  depend on `core` and the enums are no longer part of the cycle.

### Stage 3: `yakogl-core`, the cycle-breakers

- Moves, into `core` (`git mv` where the whole file moves): the backend
  contract (`backend.rs`: `YakoglBackend`, `GlesDraw`, the per-GPU constants
  it re-exports: `FRAGMENT_HIGHP`, `GLES_VS_TEX_UNITS`, `GLES_MAX_TARGETS`,
  ...), the shader interface (`src/core/shaderc.rs`, cut from
  `shaderc/mod.rs`: the `SHC_*` constants and blend keys, `ShcShader` with
  its per-GPU halves, `ShcProgram`, `ShcUniform`, `ShcBlocks`,
  `ShcBackend`), the GL limits of `gl::context` that the compiler and the
  back ends read (`src/core/gl_limits.rs`: `MAX_VERTEX_ATTRIBS`,
  `MAX_UNIFORM_DWORDS`, `MAX_VARYING_VECTORS`, `MAX_*_UNIFORM_VECTORS`,
  `CAP_SAMPLERS`, `CAP_TEXTURE_UNITS`, `max_draw_buffers`, ...), the
  extension list of `gl::state` (`src/core/gl_extensions.rs`:
  `EXTENSION_NAMES`, `advertises`, the string), the OSAL's Rust half
  (`osal/mod.rs`, `osal/mali.rs`; the C files stay in `src/osal/`),
  `draw_steps`, `ds_retention`, `target_key`, `msaa_hw`. The constants and
  test knobs the compiler, `gl` and the contract read from the back ends
  (study 3.2, edges 2 and 5) are `core::gpu::<gpu>` (`src/core/gpu/`): the
  GC7000's `GC_NUM_CONSTANTS`, `GC_MAX_VERTEX_ELEMENTS`, `GC_MAX_SAMPLERS`,
  integer render target masks, `READS_LANE_Z_LITERALS`, `LINE_WIDTH_RANGE`,
  `constant_registers`, `constant_files_fit`, the 128-bit companions
  (`is_wide128`, `wide128_sampled`, `companion_slot`) and the files
  `profile.rs` and `knobs_lane_z.rs`; the PowerVR's `RGBA32F_LANES`,
  `raw_layout`, `surf_out_dwords`, `rt_class` and the files `target_keys.rs`
  and `mrt_layout.rs`; the Mali's `SAMPLED_TEXFMTS`, `INTEGER_RT_FORMATS`,
  `DRAW_TARGETS`, `VS_TEX_UNITS`, `POINT_SIZE_MAX`; every back end's
  `DRAWS_WITHOUT_COLOUR`. The back ends re-export them, so every old path
  keeps working (`vivante::profile`, `pvr::target_keys`,
  `vivante::backend::LINE_WIDTH_RANGE`, ...). `GC_NUM_CONSTANTS` is in both
  `core::gpu::vivante` and `vivante::regs`, because tests compile regs.rs on
  its own in every GPU's build (`#[path]`); src/vivante/shader.rs refuses a
  build where the two differ.
- What stays in the library, with the reason:
  - `src/backend.rs` is now the library's: `pub use
    yakogl_core::backend::*;`, the definition of `g_backend` (1.5: declared
    in `core`, defined here, where the back ends' tables are visible) and
    the four questions the GL core asks a back end outside the table
    (`narrow_la_texels`, `samples_rendered_depth`, `defers_depth_storage`,
    `storage_current`), which call back-end functions directly. Since
    stage 6 they are entries of a table of hooks the GL core declares and
    this file defines (`gl::hooks::BackendHooks`): `gl` names no back end.
  - `release_shader` and `retain_shader`, `g_shaderc` and `backend()`, the
    compile knobs and the precompiled records stay in `shaderc/mod.rs`:
    they call `online::backend` directly, not through `ShcBackend`. They
    move with stage 4.
  - `abi_layout.rs` (generated) stays: it names structs of `gl::context`
    and of the V3D and GC7000 back ends beside `core`'s, and every path in
    it resolves through the library's re-exports. `yakogl-tools abi-layout`
    reads the moved structs from `src/core/`.
  - `vivante::state::GC_MAX_VARYINGS`, the kick knobs, `msaa_on` and the
    Mali's `renderer()` stay in their back ends: `core` reads none of them.
- The OSAL's `#[macro_export]` macros (`glog!`, `glog_once!`) name
  `$crate::util` and `$crate::osal`, which are `core`'s; the library
  re-exports them (`pub use yakogl_core::{glog, glog_once};`) for the
  `crate::glog!` calls and has `#[macro_use] extern crate yakogl_core;` for
  the calls without a path.
- `pub`: `MipChain::from_answer`, `gpu::vivante::int_rt_bit`,
  `gpu::pvr::unorm_halves`, and of the extension list `EXTENSION_NAMES`,
  `ALL_EXTENSION_NAMES`, `UNLISTED_NAMES`, `EXTENSION_COUNT`,
  `EXTENSION_STRING`, `NPOT_EXTENSION`, `DEPTH_TEXTURE_EXTENSIONS`,
  `extension_listed`, `advertises`; doc-hidden.
- Test renames: the tests of the two PowerVR files under `gpu/` gain that
  prefix (`pvr::target_keys::tests::*` is
  `gpu::pvr::target_keys::tests::*`, `pvr::mrt_layout::tests::*` is
  `gpu::pvr::mrt_layout::tests::*`); the two GC7000 files have none. Every
  other moved test keeps its name and is in `yakogl-core`'s binary.
- Features: `core` reads `gpu-powervr`, `gpu-vivante`, `gpu-v3d`,
  `gpu-mali`, `vivante-st`, `report-es2`, `test-knobs`,
  `color-buffer-float`, `host-test` and the three OSAL features, each
  forwarded (`gpu-mali = ["yakogl-core/gpu-mali", ...]`). It does not read
  `gpu-v3d71` (which implies `gpu-v3d`), `msaa-fbo` or
  `pvr-instance-divisor`: nothing that moved names them.
  `tools/check_live_tests.py` reads an `x/y` entry on a dependency that is
  not optional as no feature of the library.
- host-test: the null `g_backend` and the compile-time refusals that are
  about `core`'s own features (LP64, one OSAL, one GPU, host-test on a bare
  target) are `core`'s; the library keeps the ones about its own (the
  shader back end, the V3D and Mali rules).
- Gate: `core`'s unit tests differ per GPU now, so `src/core/check.rows` has
  a test row and a clippy row per GPU (`cargo test -p yakogl-core --features
  host-test,gpu-...`), and a test row per GPU with `report-es2` and one
  with `vivante-st`, the sets the library's unit tests run under that
  change what `core`'s tests read; `src/core/gpu/pvr*` and `src/core/gpu/vivante*` are
  their GPU's scope, the rest of `src/core/` every row's. The Mali row's
  list (`tools/mali/gate.env`) loses `osal/mali.rs` and `msaa_hw/mali.rs`,
  whose tests `core`'s Mali row runs.
- Effect: `core` is small in every set: its library peaks at 0.2 GiB and
  its unit-test binary at 0.3 GiB (stage 8's measurement). What this stage
  alone took off the other crates' peaks was not measured apart; the plan's
  estimate was 20,000 to 30,000 lines out of every library rustc, about
  0.15 to 0.2 GiB off each peak.

### Stage 4: `yakogl-shaderc`

- Moves: `src/shaderc/` (the table, link, record keys, the precompiled tier,
  the online compiler with every code generator) is a crate in place, with
  `src/shaderc/lib.rs` (1.2: `#[path = "mod.rs"] pub mod shaderc;`, so
  every item and every test keeps its path) and `src/shaderc/build.rs`
  (`precompiled_table`, `mesa_reference`, and the V3D's QPU packer: 1.5).
  The library names it by its old path (`pub use yakogl_shaderc::shaderc;`).
  With it move `g_shaderc` and `backend()`, `release_shader` and
  `retain_shader`, the compile knobs and the precompiled records (all of
  `shaderc/mod.rs`), and the compile-time rules about the shader back end
  (a build with none, the V3D and Mali rules, `mesa-reference-table` with
  the wrong GPU), which `src/shaderc/lib.rs` now states: it is the lowest
  crate that reads every feature they name.
- The crate reads `yakogl-core` only. Its files name `core`'s items by the
  library's paths (`crate::gl::consts`, `crate::gl::context::MAX_*`,
  `crate::gl::state::advertises`, `crate::vivante::profile`,
  `crate::vivante::regs::GC_NUM_CONSTANTS`, ...), and `lib.rs` gives those
  paths as doc-hidden modules of re-exports, so no file's `use` lines
  change and a later stage that makes `gl` or a back end a crate changes
  nothing here.
- The two Mali functions the compiler's tests share with the frame builder
  (`fb_wpos_y_transform`, `f32_to_f16`) are `core::gpu::mali`'s;
  `mali::frame` re-exports them.
- Tests that are not the compiler's alone are the library's:
  - `shaderc::precompiled::tests::a_gl_client_sees_the_refusal` (it calls
    the GL entry points) is `gl::precompiled_tests::a_gl_client_sees_the_refusal`
    (`src/gl/precompiled_tests.rs`).
  - The assertions of `shaderc::online::mali::tests` about
    `mali::program::StageMeta` (what the frame builder takes from a record)
    are tests of `src/mali/program_tests.rs` (`mali::program::tests::`):
    `the_record_meets_the_frame_builder_s_meta` (moved whole) and four that
    were the last lines of compiler tests
    (`the_varying_population_s_bytes_are_mesa_s_varying_allocation`,
    `case_19_s_stored_varyings_are_six_words`,
    `a_program_that_reads_no_varying_stores_none`,
    `a_varying_of_constants_only_is_in_neither_stage_s_meta`). The compiler
    tests keep their assertions on the record itself.
  - Three compiler tests took the GL rig's lock (`testutil::serial`) though
    they call no GL entry point; in a binary with no rig they do not.
- Test data the compiler's tests share with the library (the GC7000 clear
  shader of `tests/reference/gc_clear_shader.rs`, the PowerVR's own programs
  of `src/pvr/internal.rs` and `tests/reference/pvr_internal.rs`) is
  compiled into `shaderc`'s unit-test binary by `#[path]`; the files stay
  where their generators write them. Paths the tests read at run time start
  at the repository root (`repo_root!()`: two directories above the crate).
- `pub`: nothing the library names was `pub(crate)` except the test
  support, which is `host-test` now (1.5): `online::store::{test_lock,
  Serial}` and the lock itself, taken by `with_scratch`, `begin_keep_at`
  and each entry point of `online::backend`, `test_keep` and the keep
  region's poison, `online::backend::{holders, owned_bytes,
  v3d_sampler_variants_add}`. What stays `cfg(test)` guards `shaderc`'s own
  unit tests only: the arena's poison, the refusal of a compile on the
  ambient keep region, the lowering's and the unroller's counters. The
  library's unit tests and `tests/` now serialise on the compiler's lock
  as `shaderc`'s own do.
- Features: `shaderc` reads the four GPU features, `gpu-v3d71`,
  `mali-shader-nir`, `vivante-st`, `report-es2`, `shaderc-online`,
  `precompiled-shaders`, `no-shader-table`, `mesa-reference-table`,
  `host-test` and `osal-linux` (the compile knobs read the environment
  there), each forwarded by the library. It does not read
  `color-buffer-float` or `test-knobs`. `yakogl-mali-isa` is its
  dependency, no longer the library's.
- Gate: `src/shaderc/check.rows` has the package's test row and clippy row
  for each feature set the library's unit tests run under (1.6). In
  `tools/check.sh`: the tier sets' rows of the package (they read the tier
  tables); the compiler-less images' row runs `shaderc::precompiled` and
  `gl::precompiled_tests` of both packages; the V3D row counts both
  binaries; the bare-metal lint names the package; the Mali row groups
  `MALI_TEST_SOURCES` by the package that holds each entry (the nearest
  `Cargo.toml` above it) and runs one `--lib` binary per package with that
  package's entries, which generalises stage 1's rule (packages below an
  entry), and the other Mali unit-test rows name both packages.
  `tools/mali/known-failures.txt`'s lines name the new binary
  (`yakogl_shaderc`), and `tools/mali/known-failures.sh` reads cargo's
  lines for several packages.
- Effect (stage 8's measurement, with every later stage in): `shaderc`'s
  unit test is the largest rustc of the PowerVR and V3D sets at 1.5 GiB,
  of the GC7000's at 1.2 GiB (`gl`'s unit test, 1.3 GiB, is larger there),
  and 0.9 GiB in the Mali set, where the code generator is a crate of its
  own (stage 5); its library at 0.5 to 1.0 GiB. The study's estimate
  (candidate A) was 1.6 GiB (V3D 1.9). `gl` and the back end compile in
  parallel with `shaderc`'s unit test.

### Stage 5: `yakogl-shaderc-mali` (candidate C)

- Moves: `src/shaderc/online/mali/` (`snir` included; the `isa` crate of
  stage 1 becomes its dependency, no longer `shaderc`'s) is a crate in
  place above `shaderc`, with `src/shaderc/online/mali/lib.rs`. Its files
  name the front end by the paths they had as a module of `shaderc`
  (`super::ir`, `crate::shaderc::online::arena`, `crate::util`): `lib.rs`
  declares `shaderc` as `yakogl-shaderc`'s module re-exported whole, and in
  its `online` the code generator as `mali`, so no `use` line of the code
  generator and no test name changes. The library takes its `shaderc` from
  this crate in a Mali build and from `yakogl-shaderc` in every other, so
  `yakogl::shaderc::online::mali::...` resolves as before.
- The table: the front end's calls into the code generator go through
  `shaderc::online::mali_codegen::MaliCodegen`, a table of function
  pointers that `shaderc` declares (`extern "Rust" { static
  yakogl_shaderc_mali_codegen }`) and the Mali crate defines
  (`mali/entry.rs`), the same pattern as `g_backend` (1.5). Not generics: a
  generic entry instantiated in the facade would compile the code generator
  in the facade's rustc and undo the cut (risk 3.2). Its entries are the
  stage compiles (`compile_linked_blocks`, `compile_vs_for_reads`,
  `compile_fs_for_vs`, `compile_vs_mapped_blocks`), the constants a stage
  hands the other (`vs_constants`, `fs_constants`), the link (`link`), what
  a fragment stage reads (`fragment_reads`, `program_reads`,
  `reads_at_vertex_locations`), with `mali-shader-nir` the program compile
  and its refusal (`compile_program_stage`, `awaits_program`), and with
  `host-test` the code generator's libm (`libm`), which the front end's
  constant-folding oracle compares against.
- What this plan had wrong: `MAT_TIMES_VEC_ORDER` is not a table entry. It
  is a constant the front end's lowering reads at compile time, so it is
  `shaderc`'s (`mali_codegen`), and the code generator re-exports it. The
  same holds for every type that crosses the table: the types of the
  table's signatures and of the records the back end keeps (`MaliError`,
  `Defect`, `VaryingConsts`, `FsConsts`, `ProgramReads`, `Sources`, the
  lane tags, `MAX_VARYINGS`, `MAX_CONSTS`, `MAX_MOVED_BYTES`) are declared
  in `mali_codegen` and re-exported at their old paths in the code
  generator.
- `pub`: the front end's IR and passes were `pub` already, so the list is
  short (1.3: the compiler's errors), all doc-hidden: the modules
  `online::fold` and `online::mesa_fold` with `fold_float`, `fold_glsl`,
  `Libm`, `fma32`, `f32_to_f16`, `f16_to_f32`;
  `online::codegen::{lower_source, lower_source_nir, deferred_record}`;
  `shaderc::link::{reject_duplicate, reject_truncated_names,
  duplicate_name}` (gone since issue #29187, with the refusal they made). `online::powervr::{unroll, abi}` needed nothing.
- Tests. `shaderc`'s unit-test binary cannot hold the code generator: a
  dev-dependency on the crate above would be a second copy of `shaderc`
  with its own compile cache and its own table. So in a Mali build the
  front end's tests that compile or link a shader are compiled into the
  Mali crate's test binary, from the same files by `#[path]` and under the
  same module paths: `shaderc::online::backend::tests`
  (`online/backend_tests.rs`, a file of its own for this) and
  `shaderc::online::triangle_sample_tests`. `shaderc` declares them for the
  other GPUs only. In `shaderc`'s own test binary the table is a function
  that panics with that sentence, so a test that reaches the code generator
  from there fails by name. What those tests name of `online::backend`
  is `pub`, doc-hidden: the six entry points (`online_compile`,
  `online_link`, `online_blend_variant`, `online_sampler_variant`,
  `online_compile_vs_linked`, `online_lod_sensitivity`), `base_of` and the
  fields of `Base` they read, `Compiled::shader`, `Kept`, `LinkConsts`,
  `SAMPLE_KILL_VARIANTS`, and under `host-test` `publish`, `cache_clear`
  and `Kept::EMPTY`. Two tests renamed, on every GPU, by that rule: the
  cache's overflow test builds a record by hand and compiles nothing, so it
  stays beside the cache as `shaderc::online::backend::cache_tests::
  the_cache_reports_its_overflow_instead_of_evicting_silently` (it was in
  `backend::tests`); the compiler-run counter's test compiles a shader, so
  it is `shaderc::online::backend::tests::
  the_compiler_run_count_counts_compiles_not_cache_hits` (it was in
  `online::store::lend_tests`). The scan of the varyings' use
  (`online/varying_use.rs`) folds a built-in with the code generator's libm
  port through the table in a `host-test` build; in `shaderc`'s own unit
  tests it has none and folds as on the other GPUs (one front-end test
  reaches the scan there, and asserts no folded value); the values with
  the port are pinned by the code generator's tests.
- Features: `gpu-mali` takes the crate (`dep:`); `mali-shader-nir`,
  `report-es2` and `host-test` are forwarded to it (`yakogl-shaderc-mali?/`,
  which names no feature of the library: `tools/check_live_tests.py` reads
  the entry so). The crate has `gpu-mali`, `shaderc-online` and
  `no-shader-table` as well, forwarded to `shaderc`, so a build of the
  package alone names the library's feature set. A build of another GPU
  does not take the crate.
- Gate: `src/shaderc/online/mali/check.rows` has the crate's clippy rows
  (the Mali set, and with `mali-shader-nir`). The Mali unit-test rows and
  the bare-metal lint of `src/mali/check.rows` name the three packages.
  `MALI_TEST_SOURCES`' `src/shaderc/online/mali` entry is the package's
  directory; the two front-end files its binary compiles are written
  `<package directory>:<source>` (`tools/mali/gate.env`), which
  `mali_lib_tests` reads. The known-failures list names the binary
  (`yakogl_shaderc_mali`).
- Effect (stage 8's measurement): the Mali's largest rustc is the code
  generator's unit test at 2.1 GiB (with `mali-shader-nir` too), under the
  3 GiB slot, where the Mali library's unit test was 4.4 GiB before the
  split; the code generator's library is 1.5 GiB in the test profile and
  1.9 GiB in the host's release build with `mali-shader-nir`. The study's
  estimate (candidate C) was about 2.4 GiB.

### After stage 5: `yakogl-shaderc-nir`, the shader NIR (issue #30694)

- Why: the owner decided on 2026-12-21 that the shader NIR becomes the one
  middle end of every GPU. Step 1 takes its GPU-independent part out of the
  Mali crate with no change of behaviour; the later steps move the
  Vivante, the V3D and the PowerVR onto it.
- Moves: the files of `src/shaderc/online/mali/snir/` that reach nothing of
  the Mali go to `src/shaderc/online/nir/` (`git mv`; the contents change
  in paths and visibility only), a crate above `shaderc` with its own
  `lib.rs` in the pattern of stage 5 (`shaderc` re-exported whole, the
  crate's module as `online::nir`). The IR and its builder, `from_ir`,
  Mesa's generic passes, the rule engine with the generic tables and the
  analyses are there. `mali/glsl.rs` (Mesa's GLSL passes on the front
  end's IR, which `from_ir` runs) goes to `shaderc` as `online::glsl`,
  with `mesa_invariant` that it reads.
- Stays in the Mali crate (`mali/snir/`, whose module file `mali/snir.rs`
  re-exports the new crate whole, so its files keep their `super::` paths):
  `rules_bifrost.rs` and the pass driver on it, `pan_lower_tex.rs`,
  `pipeline/`, the selection (`select.rs`, `rows.rs`), the product
  (`product.rs`), the loop counter (`loop_cap.rs`, which reads the Mali
  selector's cap) and the tests that reach any of them.
- Features: the Mali crate takes the new one where the shader NIR was
  built (`host-test` or `mali-shader-nir`), and forwards its features to
  it. The passes' error is still `mali_codegen::MaliError`, so the crate
  builds in a Mali build only, until step 2.
- Tests: the new crate's test binary has no code generator, but the front
  end reads the table's `libm` while it lowers a shader; the binary
  defines the table with that entry (the same functions as
  `mali/entry.rs`) and every other entry a panic (`test_codegen.rs`). The
  test helpers the Mali's tests read (`parse`, `tests`, `from_ir_tests`,
  `link_varyings_tests`) are built under `host-test` (1.5).
- Gate: `src/shaderc/online/nir/check.rows` has the crate's clippy rows;
  `MALI_TEST_SOURCES` names its directory, so the Mali test row runs its
  binary whole; the report-es2 row and the bare-metal lint with the shader
  NIR path name it; the memory classes `shaderc-nir` and
  `shaderc-nir-unit-test` book it (`tools/check_rustc_slot.py`).

### Stage 6: `yakogl-gl`

- Moves: `src/gl/` is a crate in place, with `src/gl/lib.rs` (1.2: `#[path
  = "mod.rs"] pub mod gl;`, so every item and every test keeps its path),
  `src/gl/build.rs` (`cfg(mesa_reference)`, 1.5) and `testutil`
  (`src/testutil.rs` is `src/gl/testutil.rs`, `crate::testutil` there and,
  in a test build, in the library). The library names it by its old path
  (`pub use yakogl_gl::gl;`).
- The crate reads `yakogl-core` and the shader back ends. Its files name
  `core`'s items by the library's paths (`crate::backend`, `crate::osal`,
  `crate::vivante::profile`, `crate::vivante::backend::LINE_WIDTH_RANGE`,
  `crate::vivante::texture::wide128_sampled`, `crate::pvr::target_keys`,
  `crate::pvr::backend::rt_class`, `crate::mali::backend::POINT_SIZE_MAX`,
  ...), and `lib.rs` gives those paths as doc-hidden modules of re-exports,
  as `shaderc`'s does, so no `use` line changed.
- The hooks. What the GL core asked a back end by a direct call is a table
  of function pointers, `gl::hooks::BackendHooks`, which `gl` declares
  (`extern "Rust" { static yakogl_gl_backend_hooks }`) and the library
  defines (`src/backend.rs`), the pattern of `g_backend` and of stage 5's
  table (no generics, 3.2). Its entries: the four questions of stage 3
  (`narrow_la_texels`, `samples_rendered_depth`, `defers_depth_storage`,
  `storage_current`), `window_msaa` (EGL's 4x config: the V3D's and the
  GC7000's `msaa_on`), with `gpu-mali` `renderer` (GL_RENDERER is the model
  the back end found), and with `host-test` `rig_reset` (the rig puts the
  back ends' narrow luminance/alpha knob back). They are hooks and not
  entries of `YakoglBackend`, which stage 3 left open: each is answered by
  the build's back end whatever table is installed, and under a mock table
  (the unit tests, every table literal under `tests/`) an uninitialised
  back end answers and the narrow store is the GPU's; an entry of the table
  would have changed what every mock answers. `gl::hooks` has a function per
  entry, and `backend::narrow_la_texels()` and the others resolve to them in
  `gl` and in the library.
- What else named a back end, and where it went: `gc_kick_diff_arm_target`
  (a C entry of `gl::framebuffer` that called `vivante::kick::diff`) is the
  back end's, with `gl::framebuffer::read_target_words` for the GL core's
  half.
- The Mali's code generator is `gl`'s dependency in a `gpu-mali` build
  (`dep:yakogl-shaderc-mali`), and `crate::shaderc` there is the code
  generator's re-export, as in the library. The GL suite compiles and links
  shaders, so its test binary needs the code generator's table in the link,
  and a dev-dependency cannot be optional. The cost: in a Mali build `gl`
  waits for the code generator's metadata, as the back end does.
- Tests. This plan had "its tests that use a real back end (`gl -> vivante`
  in 5 test files, `-> pvr` in 2) move to the back end's crate, or to the
  facade's". Most of those references were to items that are `core`'s since
  stage 3 and stay. What was left:
  - two moved with what they test:
    `gl::draw::tests::the_powervr_lays_a_npot_chain_out_as_its_power_of_two_extent`
    (it reads the PowerVR's table) is `pvr::backend::tests::` of the same
    name, and
    `gl::framebuffer::tests::kick_diff_arm_target_sees_a_late_write_through_the_cpu_cache`
    is `vivante::kick::diff::tests::` of the same name;
  - five stay in `gl` under their names, and that is where the plan was
    wrong: they test what the GL core does with an answer, not the back
    end (`gl::egl::tests::the_gc7000_offers_the_multisampled_config_while_msaa_is_on`,
    `the_v3d_offers_the_multisampled_config_while_msaa_is_on`,
    `gl::texture::tests::teximage_uploads::tex_image_alpha_and_luminance_rows`,
    `narrow_off_keeps_luminance_in_rgba8`,
    `the_gc7000_narrow_la_knob_selects_the_rgba8_store`). They turned a
    back end's switch; in `gl`'s test binary, which holds no back end, the
    table is `gl::hooks::stand_in` (what an uninitialised back end answers,
    with those two switches settable), and they turn its switch. That the
    real answers follow the back ends' switches is held by four tests of
    the library, `backend::tests::` (`the_narrow_la_answer_is_the_powervr_s_knob_and_a_rig_puts_it_back`,
    the same for the GC7000, `the_window_msaa_answer_is_the_gc7000_s_switch`,
    `the_window_msaa_answer_is_the_v3d_s_switch`).
  - Every other test of `gl::` and `testutil::` keeps its name and is in
    `yakogl-gl`'s binary; the library's binary keeps the back ends' tests.
- `testutil` (1.5) is `#[doc(hidden)] pub mod testutil` of `gl` under
  `cfg(any(test, feature = "testutil"))`; the library's unit tests take it
  through a dev-dependency (`yakogl-gl` with `features = ["testutil"]`),
  which a back-end crate will repeat. The `reset_for_tests` functions the
  rig calls, and `gl::texture::chain_layout`, are compiled under the same
  condition (they were `cfg(test)`).
- `pub`: five items, doc-hidden (this plan expected a long list from the
  112 `pub(crate)` of `gl`; the back ends name five of them):
  `gl::texture::{chain_layout_npot, chain_layout, default_slot,
  srgb_decode_for_unit}` and `gl::draw::texture_bind_2d`.
  `gl::framebuffer::read_target_words` is new.
- Features: `gl` reads the four GPU features, `gpu-v3d71`, `report-es2`,
  `test-knobs`, `host-test`, `shaderc-online`, `precompiled-shaders`,
  `no-shader-table` and, for `cfg(mesa_reference)`, `mesa-reference-table`,
  each forwarded by the library; not `msaa-fbo` or `color-buffer-float`,
  which this plan listed (the capability is the back end's table's and
  `core`'s). It has `vivante-st` and `mali-shader-nir` too, forwarded to
  the crates below, so that a build of the package alone names the
  library's feature set.
- `abi_layout.rs` stays the library's: its paths resolve through the
  re-export, and the generator writes the same file.
- Gate: `src/gl/check.rows` has the package's test row and clippy row for
  each feature set the library's unit tests run under (1.6), and the lint
  of the two `test-knobs` sets. The tier sets' rows of the package and the
  compiler-less images' rows are in `tools/check.sh`; the V3D row
  (`tools/gate/rows/v3d-lib-tests.sh`), the knob rows
  (`pvr-knob-tests.sh`, `vivante-knob-tests.sh`), the Mali rows and the
  bare-metal lints (`src/*/check.rows`) name the package beside the
  library. `tools/mali/known-failures.txt`'s GL test names the binary
  (`yakogl_gl`).
- Effect (stage 8's measurement): `gl`'s unit test peaks at 1.2 to
  1.3 GiB in every set, its library at 0.5 GiB; the study's estimate
  (candidate B) was about 1.5 GiB. `gl` and each back end compile in
  parallel.

### Stage 7: one crate per back end (7a PowerVR, 7b GC7000, 7c V3D, 7d Mali)

The pattern, the same for the four:

- Moves: the directory is a crate in place, with `lib.rs` (1.2: `#[path =
  "mod.rs"] pub mod pvr;`, so every item and every test keeps its path) and
  no file renamed. `lib.rs` re-exports what the files read under the
  library's names: `yakogl-core`'s modules and macros, and `gl`, `shaderc`
  and, in the crate's own unit tests, `testutil` from `yakogl-gl`. The
  library names the crate by its old path (`#[cfg(feature = "gpu-powervr")]
  pub use yakogl_pvr::pvr;`); without its GPU's feature the crate is empty
  (`#![cfg(feature = ...)]` at its root), and the library takes it as an
  optional dependency of that feature.
- The hooks. `gl::hooks::BackendHooks` (stage 6) is defined by the back
  end's crate, not by the library: `hooks.rs`, which is the crate's
  `backend` module (`crate::backend` in its files: `yakogl-gl`'s `backend`
  whole, and the table). A build links one back end's crate, so the symbol
  `yakogl_gl_backend_hooks` is defined once, and the crate's own unit-test
  binary, which the library is not part of, has it. The tests of the answers
  (`backend::tests::`, stage 6) are in that module and keep their names;
  they are in the back end's binary. This plan had the library define the
  table; it could not stay there, because a back end's test binary has no
  library in it, and stage 8 leaves the library with `g_backend` alone.
- Upward references: none had to be broken. No back end names another
  (three doc comments did), and what a back end read of the library
  (`crate::backend::g_backend`, the hook functions, `crate::testutil`) is
  `yakogl-core`'s and `yakogl-gl`'s since stages 3 and 6.
- `pub`: nothing. What the library, `tests/` and the tools name of a back
  end was `pub` already; the `#[no_mangle]` tables and entry points keep
  their names.
- Features: the crate has its GPU's feature, the features its files read
  and, for `cfg(mesa_reference)` in its build script, `host-test`,
  `mesa-reference-table` and `no-shader-table`; the library forwards each
  (`yakogl-pvr?/x`). It also has the features of the sets its unit tests run
  under that it does not read (`report-es2`, `precompiled-shaders` on the
  PowerVR), forwarded to `yakogl-gl`, so that `-p yakogl-pvr --features <the
  library's set>` is whole.
- Gate: the crate's `check.rows` has a test row and a clippy row of the
  package for each feature set the library's rows run under (CONFIGS and
  the directory's own rows), as `src/gl/check.rows`. The tier sets' rows are
  in `tools/check.sh` (the package joins the loop over `yakogl-shaderc` and
  `yakogl-gl`, and the compiler-less image's lint names it). The rows that
  named the library for its unit tests name the package: the knob rows, the
  V3D row, the Mali rows, each directory's `--lib` rows, the bare-metal
  lints. The C archive rows are unchanged.
- Effect: each back end's rustc is its own: its unit-test binary peaks at
  0.5 GiB (the Mali's 0.7 GiB) and its library under 0.3 GiB (stage 8's
  measurement); the facade's compiles are under 0.2 GiB.

7a, the PowerVR (`yakogl-pvr`):

- `src/pvr/build.rs` compiles the csbgen wrappers (the library's script
  keeps `cfg(mesa_reference)` alone, which `vivante` and `tests/` read) and
  sets `cfg(mesa_reference)` for `pvr::mesa_internal`.
- Features: `gpu-powervr`, `host-test`, `shaderc-online`, `test-knobs`,
  `msaa-fbo`, `pvr-instance-divisor`, `mesa-reference-table`,
  `no-shader-table`; `report-es2` and `precompiled-shaders` for the sets.
  `backend.rs` had `not(feature = "gpu-mali")` beside `shaderc-online` in
  one condition; the crate is the PowerVR's alone and the condition is
  `shaderc-online`.
- Tests: `backend::tests::the_narrow_la_answer_is_the_powervr_s_knob_and_a_rig_puts_it_back`
  moved from the library's binary to `yakogl-pvr`'s with its name (from
  `src/backend.rs` to `src/pvr/hooks.rs`); every `pvr::` test keeps its name
  and is in `yakogl-pvr`'s binary. The library's binary holds no test in a
  PowerVR build.
- Gate: `src/pvr/check.rows` (four test rows, seven clippy rows, the
  `pvr-instance-divisor` test row and the bare-metal lint name the
  package), `tools/gate/rows/pvr-knob-tests.sh` (`-p yakogl-pvr -p
  yakogl-gl`), `tools/check.sh` (the tier loop, the compiler-less lint),
  `tools/check_tree_key_scan.py` (the build script is not a test's read).

7b, the GC7000 (`yakogl-vivante`):

- `src/vivante/build.rs` sets `cfg(mesa_reference)` for
  `vivante::mesa_clear_shader`; the crate compiles no C. The library's
  script keeps the cfg for `tests/` alone.
- Features: `gpu-vivante`, `vivante-st`, `vivante-depth-guard`, `host-test`,
  `test-knobs`, `msaa-fbo`, `report-es2` and `shaderc-online` (the last two
  decide which of its unit tests are compiled), `mesa-reference-table`,
  `no-shader-table`; `precompiled-shaders` for the tier set.
- One change to a test's code: the two tests of `regs.rs` that hold the
  constants to the driver's headers
  (`vivante::regs::mesa_header::tex_format_consts_match_mesa` and
  `ts_rs_consts_match_state_3d`) read the headers by a path from
  `CARGO_MANIFEST_DIR`, which is the crate's directory now and still the
  root's where `tests/gc_*.rs` compile the same file through `#[path]`.
  They take the headers with `include_str!` from the file's own place,
  which is the same in both.
- Tests: `backend::tests::the_narrow_la_answer_is_the_gc7000_s_knob_and_a_rig_puts_it_back`
  and `backend::tests::the_window_msaa_answer_is_the_gc7000_s_switch` moved
  from the library's binary to `yakogl-vivante`'s with their names (from
  `src/backend.rs` to `src/vivante/hooks.rs`); every `vivante::` test keeps
  its name and is in `yakogl-vivante`'s binary. The library's binary holds
  no test in a GC7000 build.
- Gate: `src/vivante/check.rows` (three test rows, six clippy rows, the
  `vivante-st` test row and the bare-metal lint name the package),
  `tools/gate/rows/vivante-knob-tests.sh` (`-p yakogl-vivante -p
  yakogl-gl`), `tools/check.sh` (the tier loop, the compiler-less lint),
  `tools/check_tree_key_scan.py`. `tools/vivante/resolve-asm-check.sh`
  builds the package (`cargo rustc -p yakogl-vivante`, without
  `osal-zephyr`, which the back end's crate does not have) and reads its
  `.s` file: `ds_cache::resolve_row` is compiled there.

7c, the V3D (`yakogl-v3d`):

- No build script: the crate sets no cfg and compiles no C.
- Features: `gpu-v3d`, `gpu-v3d71` (which implies it), `host-test`,
  `test-knobs`, `msaa-fbo`, `report-es2` and `shaderc-online` (the last two
  decide which of its unit tests are compiled), `color-buffer-float`,
  `no-shader-table`.
- Tests: `backend::tests::the_window_msaa_answer_is_the_v3d_s_switch` moved from
  the library's binary to `yakogl-v3d`'s with its name (from
  `src/backend.rs` to `src/v3d/hooks.rs`); every `v3d::` test keeps its
  name and is in `yakogl-v3d`'s binary. The library's binary holds no test
  in a V3D build.
- Gate: `src/v3d/check.rows` (the three `--lib` test rows run the package,
  four clippy rows lint it in the V3D's sets, the bare-metal lints name
  it), `tools/gate/rows/v3d-lib-tests.sh`
  (`-p yakogl-v3d -p yakogl-gl -p yakogl-shaderc`; its floor and its lists
  of names are unchanged: the same tests, counted over three binaries).
  `tools/check.sh` is not changed.

7d, the Mali (`yakogl-mali`):

- No build script. The crate reads `yakogl-mali-genxml` (`mali::genxml`,
  src/mali/genxml/), which the library no longer names.
- Features: `gpu-mali`, `host-test`, `report-es2`, `msaa-fbo`, and
  `shaderc-online`, `no-shader-table` and `mali-shader-nir`, which it does
  not read and forwards to `yakogl-gl` for the sets its tests run under.
- One change to tests' code: the two tests of `frame_blend_tests.rs` that
  read Mesa's reference vectors (`tools/mali/testdata/pan_blend_ref`) took
  the path from `CARGO_MANIFEST_DIR`, which was the root. They take it from
  `repo_root!()` (lib.rs, test builds only), the crate's directory and two
  levels up.
- Tests: every `mali::` test keeps its name and is in `yakogl-mali`'s
  binary, which holds nothing else (the Mali's hooks have no test).
- Gate: `src/mali/check.rows` (the `report-es2` row runs `-p yakogl-mali`
  where it ran the library; the row of every test but `mali::` drops the
  library, whose binary is empty; the bare-metal lints name the package;
  three clippy rows lint it). `tools/check.sh` is not changed: its row of
  the declared Mali tests (`mali_lib_tests`) groups `MALI_TEST_SOURCES` by
  the nearest `Cargo.toml`, so the entry `src/mali` is the package
  `yakogl-mali` now and its binary runs whole. `tools/mali/gate.env` and
  `tools/mali/known-failures.txt` list the same sources and the same
  binaries (no listed failure was in the library's binary).

After 7d the library (`src/lib.rs`, `src/backend.rs`, `build.rs`) holds:
the re-exports of the crates under the library's module paths;
`g_backend`, one definition per GPU, and `v3d_table`, the pick between the
V3D's two tables; `abi_layout` (the generated layout assertions of the C
ABI); `cfg(mesa_reference)` in `build.rs`, for `tests/internal_programs.rs`
alone; and the features, each forwarded to the crate that reads it. It has
no unit test of its own, no `macro_use` of `yakogl-core` and no
dev-dependency.

### Stage 8: the facade, and the booking (done)

- The facade (`src/lib.rs`, `src/backend.rs`) holds the re-exports, the
  definitions of `g_backend` and nothing else of a crate below it:
  `v3d_table`, the pick between the V3D's two tables, is the V3D crate's
  (`yakogl::v3d::v3d_table`, src/v3d/mod.rs; `yakogl::backend::v3d_table`
  names it too), and the lint allowances for code the facade no longer has
  are gone. Beside them stay what is the package's own: the generated
  layout assertions of the C ABI (`src/abi_layout.rs`, where
  `yakogl-tools abi-layout` writes them), the refusal of its unit tests
  without `host-test`, and `cfg(mesa_reference)` for `tests/` (build.rs).
  `g_shaderc` stays in `shaderc` (question 1 of section 4).
- The booking (1.6): the peaks were measured per crate and kind, from cold
  builds through the wrapper itself, for every library package's unit-test
  build in the four GPU sets, the `tests/` binaries of one set, clippy of
  each set's largest package and the release archives
  (`tools/check_rustc_slot.py` names the builds). The classes are per
  crate of the library and kind, with the file's headroom rule (a quarter on
  top, whole units): the Mali code generator's unit test and library, the
  shader back ends' unit test and library, `gl`'s unit test and library,
  each back end's unit test, the archive. The facade, `core`, the Mali's
  instruction set and descriptor packers and a back end's library are under
  the catch-all class. No class has a GPU feature: a class books its
  crate's largest compile over the sets, and one per GPU would save a few
  units for a longer table. A clippy compile is about two thirds of its
  crate's test build and has no class of its own. The largest booking of a
  test row falls from 3.75 GiB (5.5 GiB on the Mali) to 2 GiB (2.75 GiB on
  the Mali), so more compilers fit the budget at once. The measurement was
  on a development machine with 6 jobs, the gate's runners give 8 tokens: a
  compile above its class is named there (`over_class`: the summary, and a
  notice in the CI; a failed row until 2026-12-26), and the class is
  measured again from that run's compilers table.

## 3. Risks

### 3.1 Cross-crate inlining in the test profile

`[profile.test]` has no LTO, so a call into another crate is inlined only
when the callee is generic or `#[inline]`. The hot calls between layers are
already through function pointers (`g_backend`, `g_shaderc`, the
`ShcBackend` entries) and are not inlined today either. The ones that are
not: `gl::tf_capture` into the evaluator (stage 4), the small accessors of
`core` the back ends call per draw (`util`, `backend` helpers; stage 3). The
test run times of the compiler-heavy rows (docs/ci.md, 3.4) are compared
before and after stages 3 and 4; a measured slowdown is fixed by `#[inline]`
on the named function, not by a profile change. The release archives
(`lto = true`, `codegen-units = 1`) inline across crates as today.

### 3.2 Generics

A generic function is compiled in the crate that instantiates it. A third of
today's LLVM IR is library generics over yakogl types (study 2.4); after the
split each crate instantiates its own, so the sum of the crates' CPU is
above today's single crate. A generic entry point of a low crate
instantiated by a high one moves that compile up (stage 5 uses function
pointers for this reason).

### 3.3 Compile time

Each crate adds a fixed cost (metadata, its own codegen units, its own LTO
step in the test profile's thin local LTO), and the per-directory target
layout of the gate means no unit is shared across feature sets (1.7). Each
stage's pull request reports the Mali set's and one other set's rlib and
unit-test CPU and peak before and after, by the study's method.

### 3.4 no_std and the C ABI

- Each crate root carries the no_std attribute (1.5); the bare-metal rows
  (`cargo clippy -p yakogl --target aarch64-unknown-none`, the five
  `(aarch64-unknown-none, no host-test)` rows of the `src/<gpu>/check.rows`
  files) check every crate a product build takes.
- `yakogl-capi` depends on the facade only. The C symbols are
  `#[no_mangle]` items wherever they live; a staticlib exports those of
  every crate it links. Each stage compares the global symbol list of a
  release `yakogl-capi` archive for its GPU before and after (stage 1: the
  Mali archive for `aarch64-unknown-none`).
- `capi/assemble.cmake` needs one LTO object (`release`, `dev-lto`); the
  number of crates does not change that.
- Zephyr builds go through `yakogl-capi` with `-p` (driver/zephyr names only
  the driver crate), so they see the feature plumbing and nothing else.
  `Cargo.lock` gains each new path package and is committed with it.

## 4. Open questions for the owner

1. `g_shaderc` is defined in `shaderc`, where its three candidates are
   (1.5, stage 4); the decision's wording put it in the facade with
   `g_backend`. Moving it there needs an `extern` declaration in `shaderc`
   and nothing else.
2. The test renames of leaf crates (1.2, stage 1): acceptable as listed in
   each stage, or should a leaf crate also rebuild its old module path in a
   `lib.rs`, as the layer crates do, so its tests keep their full names?
3. Sharing units across feature sets (1.7): the study's CPU saving needs
   target directories shared by builds whose lower crates have the same
   features. The gate split them because cargo locks a directory per build.
   Whether cargo's newer build-directory layout or locking allows sharing
   again is outside this plan; it decides whether the split also saves gate
   CPU or only memory and wall time.
4. The unit-test rows of the feature-reading crates (1.6) are rows of
   their own since stage 4; joining the whole-suite row's cargo invocation
   stays possible if the second compile of the lower crates costs more than
   the rows' machinery is worth.
5. `core`'s directory: `src/core/` (stage 2) is proposed here; it is the one
   new directory of the plan.
