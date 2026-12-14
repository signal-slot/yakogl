<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Raspberry Pi 5: the gate's rows (P12 plan)

Plan #384, P12 of `docs/notes/pre-study-rpi5.md` section 8: the Pi 5's rows in
`tools/check.sh` at **0 gaps**. This note lists the rows that exist on the tip
(24995f2e), the rows P9 to P13 still need, and the order in which the open
items add them. All `tools/check.sh:N` citations are lines of that file at
2c4e802f (re-read for plan #404; the other facts are those of 24995f2e), except
section 3's rows N5 and N6 and their section 3.1, whose `check.sh:N` lines are
those of e5985431 (read again for item `gaterows71`; `check.sh` is unchanged from 82326463 to e5985431); `docs/notes/v3d71-gl-table.md` (cited as `gl-table`) holds the build
selection. Nothing here edits a script: the rows are added by the items named in
section 4, each in the commit that adds what the row runs
(`docs/notes/v3d71-gl-table.md:150`: "one row per feature").

## 1. How a row is selected, and what a gap is

* **Gap.** `gap()` (`check.sh:355-364`) prints the row, counts it and makes the
  gate red. A skipped step is never a pass. Three ways a Pi 5 row gaps:
  1. a missing environment value (`ZEPHYR_WS`, `MESA_V3D_TREE`, `V3D_SHC`,
     `ZEPHYR_SDK_INSTALL_DIR`, `dtc`, a C compiler);
  2. a `needs <file> <how>` row (`check.sh:664`) whose file is absent;
  3. exit 77 of `tools/v3d/check71.sh` (`check.sh:3161-3167`): any script of
     `check71.d` that prints `gap: <names>` and exits 77 makes the **one**
     v3d71 row a gap (`tools/v3d/check71.sh:42-48`), and a failure hides a
     gap (`:36-41`).
* **`--changed <base>`** (the pull request's gate, `gate.yml` header, `CLAUDE.md`)
  maps each path to scopes with `scope_of_path` (`check.sh:185-190`, its map `path_scopes` at `:210-262`); a row runs
  when one of its `scope` words (`check.sh:455`, `wanted` at `:473-492`) is
  reached. A path that no pattern names is `all` (`:260`). Nothing runs
  `--changed` for the nightly: it runs every row, clippy included.
* **Feature sets and scopes.** `config_scopes` (`check.sh:412-417`) maps any
  feature set containing `gpu-v3d` to scope `v3d`. `*gpu-v3d*` also matches
  `gpu-v3d71`, so a `gpu-v3d71` feature-set row needs no change there.
* **Environment.** `tools/setup-gate-host.sh` installs packages and `--check`s
  them; it does not install the workspaces (`setup-gate-host.sh:45-47`:
  `ZEPHYR_WS`, `HAL_NXP_DIR`, `PCO_SHC`, `MESA_PAN_TREE`, `MESA_V3D_TREE` are
  "workspaces, not packages"; `tools/cts/deps-env.sh --layout` places them).
  `dtc` is checked at `setup-gate-host.sh:319-327`. `gate.yml` runs the gate on a
  self-hosted runner whose layout comes from `deps-env.sh`; no Pi 5 value is
  special there.
* **No board in the gate.** Nothing in `check.sh` reaches a board: the Pi 5
  board sessions (`tools/board.sh pi5 run`, `tools/cts/board-stage.sh`) run by
  hand, and the gate covers what they use: their images build, their verdict
  parsers and replays pass (`tools/board/selftest/`, `cts-selftest`). So "board-stage
  rows" below are **host rows of the board tooling**, never a row that waits for
  a board, and none can gap for lack of one.

## 2. Pi 5 rows that exist on the tip

| # | Row (label, `check.sh` line) | Runs | Env, and why it can gap | `--changed` reach |
|---|---|---|---|---|
| E1 | `run     v3d71 host checks (tools/v3d/check71.sh)`, `:3170-3172` | every `tools/v3d/check71.d/*.sh` (59 scripts on the tip), one line each; `check71.sh` is **bash-only** (`sh` is dash on the farm and exits 2) | **Yes, one cause measured.** A script exits 77 for a missing input: no C compiler; a `MESA_V3D_TREE` that has no `build-v3d` (`gltest_mesa71.sh:55-57`); a `V3D_SHC` that is not an executable (`:63-65`); no aarch64 C compiler (`xbuild71.sh:137`, named `ZEPHYR_SDK_INSTALL_DIR`). One 77 makes the whole row a gap; a failure outranks it. **Measured 2026-11-24** on a stock farm machine, `MESA_V3D_TREE` and `ZEPHYR_WS` unset, `bash tools/v3d/check71.sh` (or run directly): exit 77 after about 55 s, `check71: 58 ok, 0 failed, 1 gap(s)`; the only gap is `xbuild71`. `gltest_mesa71` and `gltest_mesa71_tex` pass on the vendored reference build, so neither `MESA_V3D_TREE` nor `V3D_SHC` is needed for 0 gaps (unset is right; a tree without `build-v3d` is the gap). `check71_selftest.sh` passes (5 of 5); `common/tri_check` passes (47 checks) and runs in the gate as `check71.d/tri_check.sh` | scope `v3d71`: `src/shaderc/online/v3d/*`, `driver/src/v3d/*`, `tools/v3d/*` (`:229`). **Not** reached by `src/v3d/*` (`:233`, scope `v3d` only), nor by `driver/zephyr/*` or `src/osal/*` (the scripts that read `src/osal/zephyr_v3d71.c` or `driver/zephyr/lib/board/rpi5` then run only when `tools/v3d/*` or an `all` path moves) |
| E2 | `tests/v3d71_*.rs` (48 files), in the row `test    $V3D_CONFIG (every tests/ target)`, `:1903-1905` | `cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --tests` (`V3D_CONFIG`, `:1859`); the 7.1 tests carry that set in their headers (e.g. `tests/v3d71_compose.rs`, `v3d71_texfill.rs`) | No. Cargo only. Four tests read `V3D_SHC` or `MESA_V3D_TREE` and then skip *inside* the test (`v3d71_verify_corpus.rs`, `v3d71_mesa_corpus.rs`, `v3d71_mesa_shapes.rs`, `v3d71_shapes.rs`): the cargo row stays green, the same input is checked by E1 | `tests/v3d71_*` matches `tests/*` (`:258`) → scope `tests`, narrowed by `check_tests_reach.py` to the targets a path reaches (`:431-444`); `src/v3d/*` → scope `v3d` (the whole row). Files a test *reads* are in `TEST_TREE_PATHS` (`:1111-1138`, the 7.1 entries `:1133-1137`: `tools/v3d/pi5`, `tools/v3d/gltest-shaders71`, `driver/docs/rpi5-v3d71-facts.md`, `docs/notes/pre-study-rpi5.md`, `src/v3d/zskeep71.rs`, `backend.rs`, `ffi.rs`, `select.rs`). A new tree a test reads **must be added there** (the tree key row, `tools/check_tree_key_scan.py`, fails on a path outside it) |
| E3 | `clippy  $V3D_CONFIG` and `test    $V3D_CONFIG (--lib ...)`, `:1895-1897` | clippy and the lib tests, which include the unit tests of `src/v3d/*71.rs` once those modules are in `src/v3d/mod.rs` (today only `#[path]`-included by `tests/`) | No. Clippy is left to the nightly in a PR gate (`CLAUDE.md`); `ci71fix` (`eq_op` in `tests/v3d71_compose.rs`) exists because this row fails there | `v3d` |
| E4 | `zephyr  rpi_5 probe images (tools/probes/rpi_5/*)`, `:5044-5046` via `zephyr_rpi5_probe_images` (`:4579-4589`) | one `zephyr_werror_image rpi_5 <probe> rpi_5-<name>` (`:4533-4571`: `west build -p always -b rpi_5 ... -DYAKOGL_WERROR=ON`) for **every** directory under `tools/probes/rpi_5/` with a `CMakeLists.txt` and a `prj.conf`: today `rpi5_clear`, `rpi5_dispregs`, `rpi5_dtb`, `rpi5_hello`, `rpi5_ident`, `rpi5_mbox`, `rpi5_scanout16`, `rpi5_scanout32`, `rpi5_tex`, `rpi5_tfu`, `rpi5_triangle`, `rpi5_triangle_ours`, `rpi5_wdog` (13 on the tip; `common/` has neither file) | **Yes.** The whole `if` is guarded by `ZEPHYR_WS` with a `west` workspace (`:4917-4918`); else one gap `zephyr images: no west workspace at ZEPHYR_WS` (`:5054`). **Not measured on 2026-11-24** (it needs `ZEPHYR_WS`, which was unset); with it unset the row is that one gap. The probes' host selftests pass (same date): dispregs 37, mbox 70, scanout16 frame16 70 / hold_check 62 / verdicts, scanout32 io_filter 51 / swap_check 151 / verdicts 147. An image is built one after another in one row, so one probe that does not build fails the row. The comment at `:4575-4578` lists five probes: it is stale, the loop is not | `scope drivers samples` (`:5044`): `tools/probes/*` and `driver/samples/*` → `samples` (`:253`), `driver/*` → `drivers` (`:254`). A probe's own C is in `tools/probes/`; the library it links (`src/osal/zephyr_v3d71.c`, `src/*`) is `all` |
| E5 | `test    rpi_5 fdt_walk host test`, `:5060-5065` | `sh tools/probes/rpi_5/common/fdt/test/run.sh`, ASan/UBSan, needs `dtc` (`fdt_walk_test`, `:4595-4601`) | **Yes**: no `dtc` → `gap` (`:5064`); a `SKIPPED` line is a failure (`:4599-4600`). **Measured 2026-11-24:** with `dtc` on the machine `common/fdt/test/run.sh` passes (`fdt_walk: 528 checks, 0 failed`); `dtc` is the only input this row needs, and it was present | `drivers samples` |
| E6 | `tools   board.sh dry-run matrix and replays`, `:4258` (`tools/board/selftest/tryboot_selftest.sh`: pi5 `run` against `pi5-fake` and the pi5 tryboot sequence; the probe verdict parser, `:46`) | host only, `no_board_env` (`:383-394`) strips `PI5_*`, `BOARD_*`, `ZEPHYR_*` from the environment | No | `tools` (`:259`: `tools/board.sh`, `tools/board/`, `tools/cts/*`) |
| E7 | `tools   cts-selftest.sh (... images-selftest included)`, `:3631`; its images check asserts that `deqp-tree-images.sh rpi_5` is refused with rc 2 (`tools/cts/images-selftest.sh:380-381`) | host only | No. **The line is a pin that P13 must change** (a Pi 5 dEQP arm) | `tools` |
| E8 | `tools/v3d/pi5/*.clif` and the `gltest-shaders71`, `gltest-mesa71` data | no row of their own: read by E1 and E2 | as E1/E2 | `tools/v3d/*` → `v3d v3d71` (`:229`) |

What is **not** in the gate on the tip: any `gpu-v3d71` feature row (the feature
exists since `9f286b5e` — `Cargo.toml:109` — but `check.sh` has no row that
uses it); an `rpi_5` **gl_test** image row (the board files `rpi_5.conf` and
`rpi_5.overlay` exist since 1bb98759 and the image links `-Werror` since
`85afd0cf`, but `check.sh` has no row that builds it); any Pi 5 stage of
`board-stage.sh` (`board-stage.sh:67`, `:175`, `:182`: `pi4` is the only Pi
board). The dEQP image arm for `rpi_5` exists since `e4001734`.

The Pi 4 row to copy is `check.sh:4955-4956`:
`scope v3d gltest drivers samples` /
`step "zephyr  rpi4 gl_test image, -Werror on our C files" zephyr_werror_image rpi_4b gl_test rpi4`.

## 3. Rows P9 to P13 need

Feature sets and commands are as `docs/notes/v3d71-gl-table.md` section 4 decided
(`gpu-v3d71 = ["gpu-v3d"]`, next to `Cargo.toml:96`; Kconfig
`CONFIG_YAKOGL_GPU_V3D71`, which `zephyr/CMakeLists.txt` already reads, and
`src/osal/zephyr_v3d71.c` already builds).

| # | Row (proposed label) | Feature set or command | Env, can it gap, why | `--changed` mapping | Added by |
|---|---|---|---|---|---|
| N1 | `clippy  $V3D71_CONFIG` | `V3D71_CONFIG="host-test,gpu-v3d71,shaderc-online,no-shader-table"`; `cargo clippy --no-default-features --features "$V3D71_CONFIG" --all-targets` next to `:1895-1896` | No (cargo). PR gate leaves it out; the nightly runs it | `config_scopes` gives `v3d` already (`:414`); add `scope v3d local` like `:1895`. **Add `src/v3d/*71*.rs`, `ffi71*` and `tests/v3d71_*` to the `v3d71cfg` reach** only if a separate scope word is wanted; otherwise `v3d` suffices and costs a second v3d build on every Pi 4 change (~the row's time, see `:1895-1897`) | `backend71` (in the commit that adds the feature to `Cargo.toml`) |
| N2 | `test    $V3D71_CONFIG (--lib)` | `cargo_test --libtest --no-fail-fast --no-default-features --features "$V3D71_CONFIG" --lib`, like `v3d_lib_tests` (`:1862-1897`) with its own ignored list file (`build/check/v3d71-ignored.txt`) | No | `v3d`; the unit tests of `src/v3d/*71.rs` and `backend71.rs` | `backend71` |
| N3 | `test    $V3D71_CONFIG (tests/v3d71_backend.rs, ...)` | one `cargo_test --test <name>` per new integration test that needs `gpu-v3d71` (the existing `tests/v3d71_*.rs` need only `gpu-v3d` and stay in E2). Named rows, as `:1919-1989` do, each with `tests_row`/`--test` so `check_tests_reach.py` narrows them | No. Tests that need `V3D_SHC`/`MESA_V3D_TREE` skip inside the test and their input is E1's | tests: `tests` narrowed (`:255-258`); `src/v3d/*` → `v3d` | `backend71`, `cases71`, `mip71` (each adds its own target in its own commit) |
| N4 | `test    $V3D71_CONFIG (every tests/ target)` | `cargo_test --no-fail-fast --no-default-features --features "$V3D71_CONFIG" --tests`, as `:1903-1905`: runs `v3d71_*.rs` on the 7.1 selection too | No | `scope v3d tests` | `backend71` |
| N5 | `clippy  osal-zephyr,gpu-v3d71,shaderc-online,no-shader-table (aarch64-unknown-none, no host-test)`, and a `v3d71` line in the "no test knob in the artefact" row | the 7.1 library as the images link it, in two edits and no new `step` line: one entry of `TARGET_CONFIGS` (`:3915-3920`; the loop at `:3929-3934` makes the clippy row) and one `knob_sets v3d71` line in `check_knobs_absent` (`:4676-4680`). Exact text in section 3.1 | No (cargo; without the `aarch64-unknown-none` target the whole block is already red, `:3943-3946`) | `v3d`, from `config_scopes` (`:486-491`: `*gpu-v3d*` matches `gpu-v3d71`) for the clippy row; the knob row's own `scope pvr vivante v3d` (`:4682`) | `#387` (the `check.sh` holder) pastes section 3.1 |
| N6 | `zephyr  rpi5 gl_test image, -Werror on our C files` (and an optional N6b, `zephyr  rpi5 deqp image (dEQP-GLES2), -Werror on our C files`) | `zephyr_werror_image rpi_5 gl_test rpi5` after the Pi 4 row (`:5503-5504`), inside the `ZEPHYR_WS` block (`:5466`). No `-D`: `boards/rpi_5.conf` sets `CONFIG_YAKOGL_GPU_V3D=y` and `CONFIG_YAKOGL_GPU_V3D71=y`, as the Pi 4 row takes `rpi_4b.conf` with none. Exact text in section 3.1 | **Yes**, `ZEPHYR_WS`, the one gap of `:5613`. No firmware (`needs_pvr_fw_blob`, `needs_mali_csffw` not needed). N6b also needs the rpi_5 dEQP stage-1 tree and gaps without it | `scope v3d v3d71 gltest drivers samples`: `src/v3d/*` → `v3d`; `driver/src/v3d/*`, `tools/v3d/*`, `src/shaderc/online/v3d/*` → `v3d v3d71` (`:240`); `driver/tools/pvrlab/*` → `gltest`; `driver/samples/*`, `driver/zephyr/*` → `samples`, `drivers`; `src/osal/*`, `src/gl/*` are `all` | `#387` pastes section 3.1; the files the rows build exist since `gltest71` (`85afd0cf`) and `deqp-rpi5` (`35c98f25`) |
| N7 | `zephyr  rpi_5 probe images`: **no new row** | new probes land in E4's loop automatically (`:4579-4589`). `texprobe71`'s `rpi5_tex` and any later probe need a `CMakeLists.txt` and `prj.conf` and nothing else | as E4 | `tools/probes/*` → `samples` | `texprobe71` (and every later probe), no check.sh edit |
| N8 | `tools   board.sh pi5 gl_test verdicts (rpi5_gl_test replay)` | extend `tools/board/selftest/tryboot_selftest.sh` (so row `:4258` carries it): replays of a recorded `gl_test` image's `v3d_gl_test` record end and verdict lines on `pi5-fake` (`boardprep71` did the record-end part; `texverdict71` adds `v3d_tex`/`v3d_cube`). The verdict reader is `tools/cts/pi5-gltest-verdicts.sh` (six lines, a FAIL named by its `draw refused:` line, exit 1 on a missing case, an unnamed FAIL or no record end); until the first board record it is proven on a synthetic console by `pi5-gltest-verdicts-selftest.sh`, a `tools` row of its own (`tools/check_selftests.py`) | No (host replay) | `tools` | `boardprep71` (done), `texverdict71`, `board71` for the six cases' recorded replay |
| N9 | `tools   board-stage.sh pi5 common` self-test | a `board-stage.sh pi5 common` arm (the Pi 5 `layout`/`key` pair, `board-stage.sh:182`, usage `:175`) with its dry-run checked in `tools/cts/cts-selftest.sh` or `tools/board/selftest/tryboot_selftest.sh`, the way `pi4 common` is (`images-selftest.sh:456-465` loop `am62p imx8mp rpi_4b`: add `rpi_5`) | No. The stage needs `PI5_*` values only at run time; the dry run needs none | `tools` | `stage71` |
| N10 | `docs / tools` rows touched by results | a Pi 5 result is its slice under `tools/cts/log/`; no new row | No | `docs`, `tools` | `board71`, `board71-tex` (their commit message and slice; not check.sh) |
| N11 | P12 gate: the v3d71 row (E1) at 0 gaps | not a new row: E1 must pass with an aarch64 C compiler on the runner (see section 5) | **Yes**: that compiler only (measured 2026-11-24). `MESA_V3D_TREE` and `V3D_SHC` are **not** needed: unset `MESA_V3D_TREE` means the vendored reference build, and `gltest_mesa71*` pass on it; set to a tree without `build-v3d` it is a gap, so leave it unset or point it at a built tree | `v3d71` | the P12 closer (no item yet; see section 5) |
| N12 | P13: `dEQP-GLES2` and `glmark2` rows for the Pi 5 | image builders for `rpi_5` (`deqp-tree-images.sh rpi_5`, `images-selftest.sh:380-381` and `:456-465`) and a `board-stage.sh pi5 deqp\|ms4` stage | No in the gate (host rows only); real runs are board sessions | `tools` | P13 items (`deqp71plan` designs them) |

### 3.1 N5 and N6 as lines to paste into `tools/check.sh` (read at e5cae672d)

`tools/check.sh` was read at e5cae672d (2026-11-30) for this subsection and
re-checked at the tip 02df5b0c0: its last commit is f03d7d0c8, which is before
e5cae672d, so every `:N` below is a line of that file at both. The row text is unchanged from 82326463;
only the loop lines moved by one (`:3929-3934`, an entry was added to the
list above it) and the `zephyr_werror_image` end (`:5098`). The rows use the syntax of the rows next to
them: a `scope` line, then `step "<label>" <function> <args>`, with a
`needs <file> <how>` line before a row whose input may be absent (as
`:5597-5599` do for `GLMARK2_SRC`). Nothing here has been run; what each row is
expected to do and what is unmeasured is said under it.

**The feature lists the images take.** `capi/yakogl_capi.cmake` builds the
archive's features from the image's Kconfig (`report-es2` `:202`, `test-knobs`
`:207`, `gl-test-runner` `:241`; the build prints them in its `YakoGL: GPU=...`
line, `zephyr/CMakeLists.txt:301`). The rpi_5 **gl_test** image takes
`osal-zephyr,gpu-v3d71,shaderc-online,no-shader-table,gl-test-runner`:
`GL_TEST_RUNNER` is `default y` (`gl_test/Kconfig:10-14`); `GL_TEST_KNOBS` is
`default y if YAKOGL_GPU_POWERVR || YAKOGL_GPU_VIVANTE` (`:24-26`), so a V3D
image has **no** `test-knobs`; `prj.conf:27` sets `CONFIG_YAKOGL_REPORT_ES2=n`.
`gl-test-runner` is a `yakogl-capi` feature (`capi/Cargo.toml:95`). The rpi_5
**deqp** image takes
`osal-zephyr,gpu-v3d71,shaderc-online,no-shader-table,report-es2,test-knobs`
(`DEQP_REPORT_ES2` and `DEQP_TEST_KNOBS`, both `default y`, `deqp/Kconfig:38-41`
and `:68-71`). Both images get `gpu-v3d71` from `boards/rpi_5.conf`
(`CONFIG_YAKOGL_GPU_V3D71=y`, `zephyr/CMakeLists.txt:98-118`), so no row passes a
`-D` for it.

This subsection replaces the draft of b014a655b, which was wrong in two places.
That draft said the gl_test Kconfig selects `YAKOGL_TEST_KNOBS` on the Pi 5. It
does not: `GL_TEST_KNOBS` is PowerVR and Vivante only (`gl_test/Kconfig:24-26`).
So its extra `clippy  yakogl-capi ...,test-knobs,gl-test-runner` step linted a
library that no image links. The draft also said the rpi_5 image has
`CONFIG_YAKOGL_BOARD=y`. Neither `boards/rpi_5.conf` nor the sample's
`prj.conf` sets it, so the `yakogl_zephyr_present` check reads 0 and 0 (N6
below). The runner part already has its own aarch64 row (`:3936-3939`), and
N5a covers the GPU part. No `yakogl-capi` step is proposed.

**N5a, the 7.1 library on the images' target.** One row beside the `gpu-v3d` one in
`src/v3d/check.rows` (`clippy  osal-zephyr,gpu-v3d,... (aarch64-unknown-none,
no host-test)`), with this feature set:

```sh
  "osal-zephyr,gpu-v3d71,shaderc-online,no-shader-table"
```

The row is
`clippy  osal-zephyr,gpu-v3d71,shaderc-online,no-shader-table (aarch64-unknown-none, no host-test)`,
scope `v3d`, as the `gpu-v3d` block's. The runner part of
the gl_test archive (`gl-test-runner`) is GPU-independent and already has its
row, `clippy  yakogl-gltest-runner (aarch64-unknown-none)` (`:3936-3939`).
Unmeasured: clippy of a product `gpu-v3d71` build on `aarch64-unknown-none` at
the tip. The build compiles (the images link, `85afd0cf`, `link71chk`), but no
one has run clippy on it.

**N5b, the knob-list addition.** One line in `check_knobs_absent`
(`:4676-4680`), after the `knob_sets v3d` line at `:4679`:

```sh
  knob_sets v3d71 '^(v3d_debug_|gl_test_)' "$KNOB_V3D_SYMBOLS" "$KNOB_V3D_PRODUCT" || return 1
```

`knob_sets` (`:4655-4672`) builds `osal-zephyr,gpu-$gpu,shaderc-online,no-shader-table`,
so `v3d71` gives the 7.1 product archive and its `test-knobs` twin, which is
what the rpi_5 deqp image links. The expected sets are the 4.2 ones
(`KNOB_V3D_SYMBOLS`, `KNOB_V3D_PRODUCT`, `:4340-4341`), because a `gpu-v3d71`
build implies `gpu-v3d` and compiles the same `src/v3d/debug.rs`
(`#![cfg(feature = "test-knobs")]`, `mod.rs:37`) and `backend.rs`
(`v3d_debug_set_msaa`, `mod.rs:34`). This is not measured: the first run's
`v3d71: ... symbols:` line states it. If a 7.1 knob is ever added, it goes in a
`KNOB_V3D71_SYMBOLS` next to `:4340`, in the release key's block, and replaces
`$KNOB_V3D_SYMBOLS` in this line. No new `step` line: the row
`no test knob in the artefact` (`:4682-4685`, `scope pvr vivante v3d`) carries
it. The comment at `:4630` ("what gl_test links on the i.MX8MP, the AM62P and
the Pi 4") may gain "and what the Pi 5's deqp image links". That is a comment
edit only.

**N6, the rpi_5 gl_test image.** Two lines inside the `ZEPHYR_WS` block, after
the Pi 4 gl_test row (`:5503-5504`). The next row (`:5508`) sets its own
`scope`, so the rows after it keep theirs:

```sh
    scope v3d v3d71 gltest drivers samples
    step "zephyr  rpi5 gl_test image, -Werror on our C files" zephyr_werror_image rpi_5 gl_test rpi5
```

`zephyr_werror_image` (`:5059-5098`) passes `-DYAKOGL_WERROR=ON`, builds in
`build/zephyr-werror/rpi5`, then checks that `yakogl_zephyr_present` is defined
exactly when `CONFIG_YAKOGL=y` and `CONFIG_YAKOGL_BOARD=y`. The rpi_5 gl_test
image leaves `YAKOGL_BOARD` off: its watchdog and mailbox
(`YAKOGL_RPI5_WDOG`, `YAKOGL_RPI5_MBOX`, selected by `YAKOGL_GPU_V3D71`,
`zephyr/Kconfig:109-110`) are outside `if YAKOGL_BOARD`
(`driver/zephyr/lib/board/Kconfig:10-42` against `:86-349`), and it has no
screen. So the check is expected to read 0 and 0. Unmeasured: the link is
(`85afd0cf`, `link71chk`), the `nm` check is not. The earlier draft's
`-DCONFIG_YAKOGL_GPU_V3D71=y` is dropped: `rpi_5.conf` sets the symbol. The row
gaps only through the block's single `ZEPHYR_WS` gap (`:5613`).

**N6b (optional), the rpi_5 deqp image.** No board has a deqp image row in
`check.sh` at e5985431 (the Pi 4's deqp image is built only by
`tools/cts/deqp-tree-images.sh` and the board stages). This row would be the
first. It needs the rpi_5 dEQP stage-1 tree, the `DEQP_WORK` entry of
`tools/cts/deps.toml` for `--board rpi_5` (about 1.9 GB, the entry's
note). The gate runner's board-less set does not carry it, so the row
**gaps on the runner** until its environment names one. Same block, after N6:

```sh
    scope v3d v3d71 drivers samples
    if [ ! -d "${DEQP_WORK_RPI5-}/build" ]; then
      needs "${DEQP_WORK_RPI5-}/build" "no rpi_5 dEQP stage-1 tree at DEQP_WORK_RPI5='${DEQP_WORK_RPI5-}' (tools/cts/deps-env.sh --build DEQP_WORK --board rpi_5; DEQP_WORK of tools/cts/deps-env.sh rpi_5)"
    fi
    step "zephyr  rpi5 deqp image (dEQP-GLES2), -Werror on our C files" zephyr_werror_image \
      rpi_5 deqp rpi5-deqp "-DDEQP_SRC=${DEQP_WORK_RPI5-}/cts" "-DDEQP_BUILD=${DEQP_WORK_RPI5-}/build"
```

The `-DDEQP_SRC`/`-DDEQP_BUILD` pair is the one `deqp-tree-images.sh:163` and
`am62p-deqp-images.sh:182` pass. `DEQP_WORK_RPI5` is a new environment name
(`DEQP_WORK` is per board). If it is adopted, it joins the gate's environment
lists in the same commit. That is the `setup-gate-host.sh --check` line.
`no_board_env` (`:457-467`) already strips `DEQP_*` and needs no edit.
If the planner does not want a gap on the runner, leave N6b out: the deqp image is then built by the board-stage path
(`stage71`, `pi5-deqp-images.sh`), as the Pi 4's is.

**What waits for `mod71open`.** None of N5a, N5b or N6 waits to be *pasted*.
At e5985431 they build the product `gpu-v3d71` library with the table skeleton,
which records nothing (board71's six named FAILs, section 4 item 4), and that
library links. `mod71open` puts the recording modules (`table71` with
`backend71`, `fill71`, `glue71`) into the product library. Only after it do N5a
and N6 check the library that board71b runs. Its pull request reaches `v3d`,
and `v3d71` for `driver/src/v3d/*`, so it runs N5a, N5b and N6 if they are in
`check.sh` by then. `img71link` is the measurement of that link (gl_test, deqp,
glmark2) and must pass before `board71b`. N6b waits for the runner's stage-1
tree, not for `mod71open`.

## 4. Order of the open items

1. **`backend71`** (done as `feat71`, `9f286b5e`: `gpu-v3d71 = ["gpu-v3d"]` is
   in `Cargo.toml` (`:109`) and `table71` is the `gpu-v3d71` build's
   `g_backend`; the zephyr 7.1 library build passes the feature to cargo
   (`79c8e4f2`). The N1, N2 and N4 rows themselves are still open, they wait
   for `check.sh`'s holder): adds `gpu-v3d71 = ["gpu-v3d"]` to `Cargo.toml` and
   `V3D71_CONFIG` plus N1, N2, N4 (and N3/N5 for its own tests) in the same
   commit, because a new feature joins `check.sh`'s lists then
   (`CLAUDE.md`, "Common failures"). Its `lib.rs` "exactly one GPU feature" and
   `shaderc-online` rules are in `gl-table:92-93`. It also adds `ffi71`'s
   layout check as a row-less cargo test. The cargo rows have no env; the first
   ones to go red are the 4.2 rows if `src/v3d/mod.rs` changes, so the hook is a
   `mod` line or a cfg only (the plan's rule). No N3 row is needed for the 7.1
   tests merged so far: every `tests/v3d71_*.rs` header names the 4.2
   `V3D_CONFIG` feature set, so E2 runs them.
2. **`gltest71`** (done: the `V3D71` branch and `main_rpi5.c` `dec352ac`, the
   image links `-Werror` `85afd0cf`): N6 (the rpi_5 gl_test image, `-Werror`) and N5. Both need
   `ZEPHYR_WS`. N6 can only be green after `backend71` (the Kconfig help names
   the feature, `gl-table:114-118`) and `werrdry71` (the trial build) listed what
   to fix — both happened (`9f286b5e`, `85afd0cf`); the board `.conf`/`.overlay`
   have merged (1bb98759), so the only thing left for N5 and N6 is `check.sh`
   itself (its holder has the row texts).
3. **`stage71`**: N9 (and N8's `board-stage` side). Reaches `tools` only, so a
   PR of it runs no cargo or Zephyr row: it can land alone.
4. **`board71`** (after 1 to 3; **ran 2026-11-27, `d2dbaa7e`**: all six cases
   FAIL for the one named cause of the product table recording nothing —
   `docs/notes/rpi5-deqp-glmark2.md` section 2 — so it produced no pass to
   record; its replay of the recorded console is in `tools/board/selftest/tryboot_selftest.sh`, the
   row `:4258`'s file, and a re-run waits for a product-form 7.1 table): the
   board session; RESULTS and STATUS rows
   (N10). Adds no row.
5. **`mip71`, `cases71`, `board71-tex`, `texprobe71`, `texverdict71`**: N3 rows
   for their tests; N7 for the probe; N8 for `texverdict71`.
6. **P12 closer** (no item yet): N11, the aarch64 compiler on the runner (and `ZEPHYR_WS` for E4), and a
   check that every Pi 5 row of sections 2 and 3 prints `ok` with `0 gap(s)` in
   one nightly. See section 5.
7. **P13**: N12.

## 5. What 0 gaps still needs (decisions for the planner)

* **Measured 2026-11-24** on a stock farm machine with `MESA_V3D_TREE` and
  `ZEPHYR_WS` unset, per Pi 5 row input:

  | Input | Result | What closes it |
  |---|---|---|
  | `check71.sh` (E1) | gap (exit 77, 58 ok, 0 failed, 1 gap; only `xbuild71`) | an aarch64 C compiler, an environment step on the runner (below) |
  | `gltest_mesa71`, `gltest_mesa71_tex` | pass on the vendored reference build | nothing; keep `MESA_V3D_TREE` unset or pointing at a built tree |
  | `check71_selftest.sh`, `common/tri_check` | pass (5 of 5; 47 checks) | nothing |
  | `common/fdt/test/run.sh` (E5) | pass with `dtc` (528 checks, 0 failed) | nothing on this machine; `dtc` must stay installed |
  | Pi 5 probe host selftests | pass (dispregs 37, mbox 70, scanout16 70 / 62 / verdicts, scanout32 51 / 151 / 147) | nothing |
  | Zephyr `rpi_5` probe images (E4) | not measured; one gap without `ZEPHYR_WS` | an environment step: a west workspace at `ZEPHYR_WS` (`tools/cts/deps-env.sh --layout`) |
  | `setup-gate-host.sh --check` | reports `aarch64-cc`, `GLMARK2_SRC` and `pvr_fw_blob.h` missing | only `aarch64-cc` and `dtc` matter for the Pi 5 rows; `GLMARK2_SRC` and `pvr_fw_blob.h` belong to other boards and P13 |

* **The aarch64 compiler.** `xbuild71.sh` (`:46-53`, `:114-138`) takes
  `aarch64-zephyr-elf-gcc` from `ZEPHYR_SDK_INSTALL_DIR`, else
  `clang --target=aarch64-none-elf` if it finds a C library for the target,
  else `aarch64-linux-gnu-gcc`. It must accept `-mcpu=cortex-a72` and
  `-mcpu=cortex-a76`. Stock clang without a target C library is not enough.
  Installing `gcc-aarch64-linux-gnu` or the Zephyr SDK on the runner closes the
  one measured E1 gap: an environment step, no repository change.
* **`--check` lines.** `setup-gate-host.sh --check` does not name the aarch64
  compiler for `xbuild71`, `dtc` for E5, `V3D_SHC` or `ZEPHYR_SDK_INSTALL_DIR`
  as Pi 5 inputs. Item `p12-hostcheck` adds the lines (the compiler and `dtc`
  matter; `V3D_SHC` is optional, see above). It is a script edit, not part of
  this note.
* **`check71.sh` is bash-only.** `sh tools/v3d/check71.sh` exits 2 under dash.
  Run it directly or with `bash`; a doc or script that says `sh check71.sh` is
  wrong. A run takes about 55 s, mostly the Mesa-based scripts.
* **One row, many gaps.** E1 collapses every check71 gap into one row, and its
  exit code is 77 for any one of them. To read which, use the printed `gap:`
  names (`check71.sh:42-48`). A row per input would be clearer but changes the
  row count the nightly's `seen` step compares; leave E1 as is.
* **Scope reach.** `src/v3d/*71.rs` reaches `v3d` but not `v3d71`; a change
  there does not re-run E1, whose scripts read `src/osal/zephyr_v3d71.c` and the C
  builders, not `src/v3d` (`ffi71_layout_check.c` is under `src/v3d/`: its check
  is run from `tests/v3d71_ffi.rs`, E2). If a check71.d script starts reading
  `src/v3d/*71*`, add `src/v3d/*71*` to `:229` in that commit.
* **Stale comment.** `check.sh:4575-4578` lists five probes; the loop takes
  thirteen. A comment-only fix for whoever next touches `:4579`.
* **`-Werror` of N6.** Not yet established on the tip for gl_test (`werrdry71`
  trial listed what to fix; the probes are the E4 evidence, not measured on
  2026-11-24).
* **PR gate versus nightly.** On a PR only the rows the diff reaches run, so a
  Pi 5 change that reaches only `scope v3d71` leaves N6 unrun and vice versa; the
  nightly runs all. A PR that adds N6 reaches `gltest drivers samples v3d`
  itself, so its first run shows the row.

## 6. Where the rows stand at 5dde124aa, and the rows that remain

Sections 1 to 5 were written before `stage71`, `glm71b` and the dEQP image
work merged. This section is read against `tools/check.sh` at 5dde124aa (line
numbers are that file's; the main-green check of this item could not be run
from the work machine, `gh` being refused, so main's state is the plan's:
green after `glm71b`). It is design only: no row is added by this note, and
`tools/check.sh` belongs to plan #384.

**Costs.** No CI log of a Pi 5 row was available to this item, so every cost
below is an **estimate**, built from `docs/ci.md`'s measured figures (four
Zephyr images: 75 s on runner A, 112 s on runner B, about 20 to 30 s each
with a warm cargo and west cache; a cold `gpu-v3d71` cargo build of the
library is the larger part of the first image). Replace each with the `[Ns]`
the row prints in the first nightly after it lands.

### 6.1 Already in `check.sh` (no new row needed)

| Row | Line | Reach (`scope`) | Cost | Gap without `ZEPHYR_WS`? |
|---|---|---|---|---|
| `test host-test,gpu-v3d71,... (tests/v3d71_gl_table.rs)` and `(tests/v3d71_table_tex.rs)` | 2250-2255 | `v3d v3d71` | estimate 1 to 3 min each (cargo build of the 7.1 set, plus a host C tiler build) | No |
| `run v3d71 host checks (tools/v3d/check71.sh)` | 4001-4012 | `v3d71` | measured 55 s (2026-11-24) | No, but exit 77 (no aarch64 C compiler) is one gap (E1) |
| `tools   tools/cts/pi5-images-selftest.sh` | 4760 | `tools` (`tools/cts/*`, line 289) | estimate under 10 s: a dry run over `pi5-full-tree.txt`, builds nothing | No: it unsets `ZEPHYR_WS` itself |
| `tools   tools/cts/pi5-gltest-verdicts-selftest.sh` | 4759 | `tools` | estimate under 10 s | No |
| `tools   cts-selftest.sh` (carries `images-selftest.sh` 7h, the `rpi_5` builder, and its `board-stage.sh pi5 common\|deqp` dry-run checks, `images-selftest.sh:620-650`) | 4532 | `tools` | already in the row's time; the Pi 5 checks add seconds | No |
| `zephyr  rpi_5 probe images` | 6286 | `drivers samples` | 13+ images, estimate 5 to 8 min cold | **Yes**: the block's one `ZEPHYR_WS` gap (6295) |
| `test    rpi_5 fdt_walk host test` | 6303 | `drivers samples` | seconds | gap only without `dtc` |

So the **selftests of `pi5-deqp-images.sh` and `board-stage.sh pi5` need no
further row**: the first has its own, the second rides `cts-selftest.sh`. A
separate row for the second would run the same file twice and reach only
`tools`, which it already reaches. Do not add one.

### 6.2 Rows still missing, one pull request each

Reach: `scope_of_path` sends `driver/src/v3d/*`, `src/shaderc/online/v3d/*`
and `tools/v3d/*` to `v3d v3d71` (line 240), `src/v3d/*` to `v3d`,
`driver/samples/*` and `tools/probes/*` to `samples`, `driver/*` to `drivers`
(lines 253-254), `tools/cts/*` to `tools`, and `src/gl/*`, `src/osal/*`,
`Cargo.toml` to `all`. Every path that reaches `v3d71` also reaches `v3d`, so
a row that names `v3d71` beside `v3d` gains nothing: **section 3's N6 scope
`v3d v3d71 gltest drivers samples` should read `v3d gltest drivers samples`**,
the Pi 4 row's own (6185). The new image rows therefore add no reach beyond
the Pi 4 rows already beside them; an `all` path runs the whole gate whatever
is added.

| Row | Concern, command | Scope paths that should reach it | Cost (estimate) | Gap on a host without `ZEPHYR_WS`? |
|---|---|---|---|---|
| R1 (N6) `zephyr  rpi5 gl_test image, -Werror on our C files` | `zephyr_werror_image rpi_5 gl_test rpi5`, after 6186. The image builds `-Werror` (`85afd0cf`); the `yakogl_zephyr_present` check is expected to read 0 and 0 (section 3.1) and is unmeasured | `scope v3d gltest drivers samples`: `src/v3d/*`, `driver/src/v3d/*`, `src/shaderc/online/v3d/*`, `tools/v3d/*`, `driver/tools/pvrlab/*`, `driver/samples/*`, `driver/zephyr/*` | 1 to 3 min (first, cold 7.1 library) | **Yes**, the block's single gap; no new gap line |
| R2 `zephyr  rpi5 glmark2 image, -Werror on our C files` | `zephyr_werror_image rpi_5 glmark2 rpi5-glmark2 "-DGLMARK2_SRC=$GLMARK2_SRC"`, with the `needs GLMARK2_SRC/src/default-benchmarks.h` guard the imx95 glmark2 row uses (6280-6282). `glm71b` proved the image builds `-Werror` | `scope v3d drivers samples` (no `gltest`: the glmark2 sample is not `pvrlab`) | 1 to 3 min | **Yes**, and a second gap without `GLMARK2_SRC` (the glmark2 tree wins, as at 6276) |
| R3 (N6b) `zephyr  rpi5 deqp image (dEQP-GLES2), -Werror on our C files` | one image of `pi5-full-tree.txt` (the smallest block, e.g. SMALL), through `zephyr_werror_image rpi_5 deqp rpi5-deqp -DDEQP_SRC=... -DDEQP_BUILD=...` | `scope v3d drivers samples` | 2 to 4 min (dEQP's code compiles beside the library) | **Yes**, and a gap without the rpi_5 stage-1 tree (`DEQP_WORK`, about 1.9 GB). **Decide before adding**: the runner's layout carries no such tree, so R3 turns the nightly red until it does. Leave it out and let the board-stage path build the 31 images (the Pi 4's deqp image is not in the gate either) unless the planner adds the tree to the runner |
| R4 (N1, N2) `clippy` and `--lib` of `$V3D71_CONFIG` | one `V3D71_CONFIG` entry in the clippy and `--lib` rows near 1895-1897 (cargo only) | `v3d` (via `config_scopes`, `*gpu-v3d*`); clippy is nightly-only on pull requests | clippy estimate 1 to 2 min, nightly only; `--lib` 1 to 2 min | No |
| R5 (N5a) clippy of `osal-zephyr,gpu-v3d71,...` on `aarch64-unknown-none` | one row block beside the `gpu-v3d` one in `src/v3d/check.rows` | `v3d`; nightly only | under 1 min, nightly only | No (red only if the aarch64 target is missing, as for every row of that block) |
| R6 (N5b) knob list `v3d71` | one `knob_sets v3d71` line in `check_knobs_absent` (about 4676-4680), inside the existing `no test knob in the artefact` row | `pvr vivante v3d` (that row's own scope; no new reach) | adds two release builds of the 7.1 archive to a row that already takes minutes: estimate 2 to 4 min | No |
| R7 host check lines | `setup-gate-host.sh --check` names the aarch64 C compiler, `dtc`, and (optional) `V3D_SHC` as Pi 5 inputs | `tools` (`tools/setup-gate-host.sh`) | seconds | No |
| R8 runner environment | an aarch64 C compiler on the runner closes E1's one measured gap (`xbuild71`); not a repository change | none | none | n/a |

### 6.3 Order of the pull requests

Each step is one `check.sh` (or script) change of a few lines, so each is
reviewable alone and each later step can be reverted without the others.

1. **R7** (`tools/setup-gate-host.sh` only; reaches `tools`, runs no cargo or
   Zephyr row) and **R8** (environment): make E1 reach 0 gaps first, so a
   later red is not a gap in disguise.
2. **R1**: the first Pi 5 image row. It is the cheapest and proves the
   `present` check (0 and 0) once; if that check reads otherwise, fix it here.
3. **R2**: the glmark2 image row, same shape as R1 plus the `GLMARK2_SRC`
   guard.
4. **R4**: the 7.1 clippy and `--lib` rows, once `table71`/`backend71` are in
   `src/v3d/mod.rs` (plan #384); a cargo-only change, nightly for clippy.
5. **R5** then **R6**: the aarch64 clippy entry, then the knob line; the knob
   line last because it is the costliest and its expected symbol sets are
   unmeasured (section 3.1, N5b).
6. **R3**, only on a planner decision about the stage-1 tree on the runner.

No step adds a `full`-scope path or an `all` path; none touches `.github/**`.
After each step, the next nightly's `[Ns]` figures replace the estimates
above, and a nightly with "0 failed, 0 gap(s)" on a runner that has
`ZEPHYR_WS`, `GLMARK2_SRC`, `dtc` and an aarch64 compiler is P12's close.

### 6.4 Where each row of 6.2 lives under the rule of 2026-12-07

A new row goes into the `check.rows` file of the directory it checks
(`tools/check_rows.py --blocks`), and `tools/check.sh` is not edited to add a
row. Read against that rule, the rows of 6.2 stand as follows. This part
only places them; it adds no row.

| Row | Where it lives | Why |
|---|---|---|
| R1, R2 (the gl_test and glmark2 image rows) | **Not a `check.rows` row yet.** They belong beside the Pi 4 rows in the `ZEPHYR_WS` block of `tools/check.sh` (the `zephyr_werror_image` calls beside `zephyr_rpi5_probe_images`), with `scope v3d gltest drivers samples` (R1) and `scope v3d drivers samples` (R2) | A block row runs its command at the point where `check.sh` reads the block rows, and `zephyr_werror_image` is a function defined further down the script, so the row would not find it. The block rows also cannot name a directory input: `needs:` is a file, and without `ZEPHYR_WS` the row would fail where the Zephyr block says gap. `selftest_row` drops `ZEPHYR_*`, so a script run through it cannot build either. The missing mechanism is a gap for a missing `ZEPHYR_WS` that a block row can declare; moving it is a change of `tools/check.sh`, plan #384's holder, and is not made here |
| R3 | none | Left out on purpose: it needs the rpi_5 dEQP stage-1 tree (`DEQP_WORK`) on the runner, which the runner's layout does not carry. Adding the tree to the runner (`tools/env/yakogl-gate.yaml`) or leaving the dEQP images to the board-stage path is a planner decision |
| R4, R6 | `tools/check.sh` (`V3D71_CONFIG` and the clippy and `--lib` rows, `check_knobs_absent`) | Each is one entry in a table the script owns, not a row of its own; there is no block to declare |
| R5 | `src/v3d/check.rows` | The rows of the library on the images' target are declared, one block per GPU |
| R7 | `tools/setup-gate-host.sh` (reached as `tools` by `tools/check.rows`) | Not a gate row: a host check line |
| R8 | the runner's environment | Not a repository change |
