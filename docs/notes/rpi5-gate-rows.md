<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Raspberry Pi 5: the gate's rows (P12 design)

P12 of `docs/notes/pre-study-rpi5.md` section 8 asks that every piece of the Pi 5 (BCM2712, V3D 7.1.10, back end feature `gpu-v3d71`) that can be checked without the board is checked by a row of the gate, and that the gate on a prepared host reports 0 gaps for them. This note says which pieces the gate checks now and through which declared row, which pieces have no row, where each missing row is declared, and what the gate host needs. It holds no count, score or run commit: a run is its slice under `tools/cts/log/`, and the gate's own log is the place for a row's cost.

## 1. How rows are declared, and what a gap is

* **Where a row lives.** Never in `tools/check.sh`. A Rust test declares its own row in its header (`//! gate: test <features> [every-declared] [also <scope>...]`). A script of `tools/gate/rows/` declares its row in `# gate-row:` lines. Anything else goes into the `check.rows` file of the directory it checks (`tools/check_rows.py` documents the keys: `row:`, `run:`, `scope:`, `needs:`, `gap-unless:`, `uses:`, `rowkey:`). A block with only `paths:` and `scope:` says which rows a change of those files reaches. `tools/check_rows.py --blocks` prints the declared rows.
* **Self-tests.** A tracked file named `*selftest.sh` or `*selftest.py` that no declared row names gets a row from `tools/check_selftests.py` (`--blocks`), A new Pi 5 self-test therefore needs no row of its own; an explicit row would run it twice. A self-test that needs an argument, a lane or a host input does need its own row.
* **Gap.** A row that cannot run for want of an input is a `gap`, which makes the gate red; it is never a pass. Ways a Pi 5 row gaps: a `needs:` file that is absent (for the Zephyr rows, `$ZEPHYR_WS/zephyr/VERSION`), a `gap-unless:` probe that fails, a script that calls `row_gap` or exits 77 (`tools/gate/rows/v3d71-checks.sh`: any script of `tools/v3d/check71.d` that prints `gap: <names>` and exits 77 makes the one v3d71 row a gap, and a failure hides a gap), or a host tool that is not installed (`dtc`, `mtools`).
* **Reach.** A pull request's gate runs `--no-clippy --changed <merge base>`: a row runs when the change touches a path the reads record of main says it reads (`tools/check_reads.py`, `docs/ci.md`), when the change touches its own definition, or when the record has no entry for it (a new row). Clippy rows run only in the nightly gate on main.

## 2. What the gate checks of the Pi 5 now

| Piece | Declared row | Where it is declared |
|---|---|---|
| The 7.1 back end and GL core on the `gpu-v3d71` feature set: clippy and `--lib` tests of the library, with and without `report-es2` | `clippy`/`test host-test,gpu-v3d71,shaderc-online,no-shader-table[,report-es2]` | `src/v3d/check.rows` |
| The same feature set on the GL crate and on the shader crate | `yakogl-gl` and `yakogl-shaderc` test and clippy rows | `src/gl/check.rows`, `src/shaderc/check.rows` |
| The 7.1 integration tests (`tests/v3d71_*.rs`, `tests/shaderc71_*.rs`, `tests/gl_offscreen_depth24.rs`, and the others that name V3D 7.1) | `test <features> [also v3d71]` | each test's own `//! gate:` header |
| The 7.1 shader front end's reach | scope `v3d v3d71 pvr vivante` for the V3D shader compiler, `v3d v3d71` for the V3D tool data | `src/shaderc/online/v3d/check.rows`, `tools/v3d/check.rows` |
| The V3D 7.1 host checks (`tools/v3d/check71.sh`, one line per script of `check71.d`) | `run v3d71 host checks`, scope `v3d71`, in the Mesa-reference lane | `tools/gate/rows/v3d71-checks.sh` |
| Clippy of the 7.1 library as the images build it (N5a): `osal-zephyr,gpu-v3d71,shaderc-online,no-shader-table` on `aarch64-unknown-none`, `--lib`, no `host-test` | `clippy osal-zephyr,gpu-v3d71,shaderc-online,no-shader-table (aarch64-unknown-none, no host-test)`, scope `v3d` | `src/v3d/check.rows`, beside the `gpu-v3d` row of the same target |
| The Mesa and glmark2 corpus checks through the 7.1 compiler (three rows, each with its own `--probe`) | `tools/gate/rows/v3d71-corpus.sh <glmark2\|es2\|programs>` | the script's `gate-row:` lines |
| The `gl_test` Zephyr image for `rpi_5`, built `-Werror` on our C files | `zephyr rpi_5 gl_test image, -Werror on our C files`, scope `v3d v3d71 gltest drivers samples` | `driver/samples/check.rows` |
| Every probe image under `tools/probes/rpi_5/`, built `-Werror` (a new probe with a `CMakeLists.txt` and `prj.conf` is in the row at once) | `zephyr rpi_5 probe images` | `tools/probes/rpi_5/check.rows` |
| The probes' host self-tests (`rpi5_gl_scanout` log reader and frame layout, `rpi5_scanout16`, `rpi5_scanout32`, `rpi5_clear`, `rpi5_dispregs`, `rpi5_dlmap`, `rpi5_dtb`, `rpi5_hello`, `rpi5_ident`, `rpi5_mbox`) | one named `tools` row each | `tools/probes/rpi_5/check.rows` |
| The FDT walker of the probes, with `dtc` | `test rpi_5 fdt_walk host test (ASan/UBSan, dtc-built tree)`, a gap without `dtc` | `tools/gate/rows/drivers-rpi5-fdt-walk.sh` |
| The standalone boot partition builder (`tools/rpi5/boot-partition.sh`), which builds a FAT image with `mtools` and `dosfstools` | `tools rpi5 boot-partition.sh (config.txt, file list, pin, refusals; offline)`; a missing `mtools` is a gap, not a pass | the `# gate-row:` header of `tools/rpi5/boot-partition-selftest.sh` |
| The dEQP tree for the Pi 5: its list, its image builder dry run and the expected refusals | `tools/cts/pi5-images-selftest.sh`, `pi5-gltest-verdicts-selftest.sh`, `pi5-refusals-selftest.sh` (the last has its own row), and the tree list read by `tests/v3d71_pi5_tree.rs` | `tools/cts/check.rows`, the test's header |
| `board-stage.sh pi5 common\|deqp` dry runs, the `rpi_5` image builder arm, and `board.sh pi5` run and tryboot sequences | inside the existing `cts-selftest.sh` row and the `tools/board/selftest/` rows | the self-tests themselves; no separate row, a second one would run the same file twice |
| The board-side self-tests that a Pi 5 tool adds | the automatic rows of `check_selftests.py` | none to write |
| Data files that the 7.1 tests read at run time (`tools/v3d/pi5/*`, the `rpi_5` Zephyr board files, `rpi5-v3d71-facts.md`) | a change reaches the tests that read them | `paths:` blocks of `tools/v3d/check.rows`, `driver/samples/check.rows`, `tools/gate/tests.sh` |

## 3. What has no row

Each missing row is a separate pull request. None goes into `tools/check.sh`.

**Done since the first draft of this note.** M1 (the `rpi_5` glmark2 image built `-Werror`) is declared in `driver/samples/check.rows`, beside the other glmark2 image row, with a `needs:` on `$GLMARK2_SRC` so a missing glmark2 tree is one gap naming it. M4 (no test knob in the 7.1 artefact) is the `v3d71` line of `knob_sets` in `check_knobs_absent` of `tools/gate/artefact.sh`. M6 (GL_RENDERER names V3D 7.1 on a `gpu-v3d71` build) is declared in `tests/gl_renderer_string.rs`: its header carries two `//! gate: test` lines, one for the `gpu-v3d` set and one for the `gpu-v3d71` set. M5 (the `tests/v3d71_*` targets under `report-es2`, issue #25445) is done for the targets whose gate line names `gpu-v3d71`, with one exception named below. Each of them that passes under `gpu-v3d71` + `report-es2` and has no test compiled out for it declares its own row in its header (`//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2`), with no line in `tools/check.sh` or a `check.rows` file; `v3d71_gl_cube_mip` asserts the ES 2.0 value of the sampler's wrap R there. The tests that need ES 3.0 are compiled out under `report-es2`; the crate has no `es3` feature. Compiled out whole file (an empty target under `report-es2`, so no `report-es2` row), by `#![cfg(not(feature = "report-es2"))]` as an attribute of its own: `v3d71_case106_mrt3`, `v3d71_data_spill`, `v3d71_depth_seed`, `v3d71_gl_cube`, `v3d71_gl_texfmt`, `v3d71_refusal_names` and `v3d71_srgb_decode`. Compiled out per test with `#[cfg(not(feature = "report-es2"))]`, the ES 2.0 remainder running: `v3d71_gl_table`, `v3d71_gl_texcases`, `v3d71_table_tex` and `v3d71_tmu_cfg2`, which also declare a `report-es2` row for that remainder, and `v3d71_case163_drawbuf0` and `v3d71_case163_rtmap`, which declare none. The exception is `v3d71_case163_rtmap`: its `the_drawbuf0_variant_writes_rt1_only` links GLSL ES 3.00 and is not compiled out, so it fails under `report-es2`. The `tests/v3d71_*` targets that declare only `gpu-v3d` rows are outside M5; the corpus targets `v3d71_alloc_corpus`, `v3d71_gltest_tex_shaders`, `v3d71_online_corpus` and `v3d71_select_corpus` expect GLSL ES 3.00 sources to compile and fail when built with `gpu-v3d71` + `report-es2`. `v3d71_depth_seed` could be ported later: it needs an `OES_depth_texture` depth texture where it now uses `GL_DEPTH_COMPONENT32F`.

| Missing | Declared in | Why it is missing, what decides it |
|---|---|---|
| **M2** the `deqp` Zephyr image for `rpi_5` | **decided 2026-12-17: closed, no row.** The images stay a board-path build: built from one origin/main commit at board time by `tools/cts/pi5-deqp-images.sh` and `tools/cts/board-stage.sh pi5 deqp`, as with the other boards' dEQP images, which have no gate row either | The gate runners carry no `rpi_5` stage-1 dEQP tree (`DEQP_WORK`), and a full-tree build in CI would add hours of machine time against the owner's aim of a short CI. The compile path of the 7.1 back end the images use is already gated: `zephyr rpi_5 probe images` (`tools/probes/rpi_5/check.rows`), `run v3d71 host checks` (`tools/gate/rows/v3d71-checks.sh`) and the N5a clippy row (`src/v3d/check.rows`). The gate does not claim the image |

One thing not to add: a second explicit row for `tools/cts/pi5-gltest-verdicts-selftest.sh`. `tools/check_selftests.py` already makes one for it, and a second would run the file twice.

### 3.1 Order of the pull requests

M5 was done test by test, each in its own pull request and each reviewable and revertable alone; the exception in `v3d71_case163_rtmap` (above) is left. `src/v3d/check.rows` still says that the `report-es2` `tests/` targets wait for issue #25445; that comment is left to whoever closes the issue. M2 needs no pull request. Before a row lands, confirm that main is green.

## 4. What the gate host needs

`tools/setup-gate-host.sh --check` lists the inputs and `--install` installs what a package manager can; a missing input is a gap in the row that needs it. For the Pi 5 rows:

| Input | Needed by | Without it |
|---|---|---|
| `ZEPHYR_WS` (a west workspace with the Zephyr SDK, `ZEPHYR_SDK_INSTALL_DIR`) | the `rpi_5` gl_test image row, the probe image row and, and the glmark2 image row | the Zephyr images' gap |
| `GLMARK2_SRC` (a glmark2 checkout, `tools/cts/deps-env.sh --build GLMARK2_SRC`) | the glmark2 image row | one gap naming `GLMARK2_SRC` |
| the `rpi_5` stage-1 dEQP tree (`DEQP_WORK`, `DEQP_SRC`) | board-time dEQP image builds only; no gate row | none in the gate |
| an aarch64 C compiler (`aarch64-zephyr-elf-gcc`, or `clang --target=aarch64-none-elf` with a C library, or `aarch64-linux-gnu-gcc`) | `tools/v3d/check71.d/xbuild71.sh`, so the one v3d71 row | the v3d71 row is one gap naming it |
| `dtc` | the FDT walker row | that row is a gap |
| `mtools` and `dosfstools` (`mkfs.vfat`, `mcopy`, `mdir`) | the boot partition self-test of `tools/rpi5` | that self-test reports a gap |
| `V3D_SHC` (the Mesa V3D shader compiler tree) and the Mesa V3D reference tree | the 7.1 corpus rows and the Mesa-reference scripts; the host script warns what `gltest_mesa71` does without the compiler | those rows gap on the input they name |
| rustup targets `aarch64-unknown-none` and its softfloat sibling, clippy, rustfmt | the N5a clippy row and the other aarch64 rows | the row fails or gaps as for every row of its kind |

A prepared host is one where `setup-gate-host.sh --check` names none of these as missing. P12 is closed when a full nightly on such a host reports 0 failed and 0 gaps for every row of section 2 and the rows of section 3 that have landed; M2 stays out of the gate by the decision in section 3.

## 5. What this note does not do

It adds no row and edits no script. It does not state how long a row takes or how many rows there are: the gate's log, the nightly's per-row times and `tools/check_rows.py --blocks` are the places for that. A Pi 5 board result is a slice under `tools/cts/log/` and appears in no document.
