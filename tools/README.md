<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# YakoGL host tools

`tools/yakogl-tools` is one Rust program (a workspace member; the library build
never compiles it or its dependencies) with a subcommand per generator:

| Command | Writes |
|---|---|
| `yakogl-tools glsl2usc [options] inputs...` | the offline shader table `tests/reference/blobs.rs` |
| `yakogl-tools usc-blob <src> <file> <SYMBOL> [VARIANT]` | one of Mesa's internal programs in `tests/reference/pvr_internal.rs` (reference) |
| `yakogl-tools femtovg-shaders [<femtovg dir> [outdir]]` | the FemtoVG 0.26 sources in `tools/shaders/femtovg/` |
| `yakogl-tools gl-consts` | `src/core/gl_consts.rs`, `src/gl/egl_consts.rs` |
| `yakogl-tools abi-layout <driver src>` | `src/abi_layout.rs`, `src/abi_layout_check.c` |
| `yakogl-tools shader-check [--codegen]` | nothing; answers JSON compile/link requests on stdin |

`tools/precompile` is a second, separate program, `yakogl-precompile`: the source
list compiled with our own compiler ("The source list and the precompiler" below).

Run it with `cargo run -p yakogl-tools -- <command> ...` (or build it once with
`cargo build -p yakogl-tools` and call `target/debug/yakogl-tools`); its tests are
`cargo test -p yakogl-tools`. The tools find their default inputs and outputs
relative to the repository they were built from (`YAKOGL_TOOLS_ROOT` points them at
another checkout).

They replaced Python scripts (`glsl2usc.py`, `gen_usc_header.py`,
`gen_femtovg_shaders.py`, which upstream C still carries at `a3b7374`, and this port's
`gen_gl_consts.py` and `gen_abi_layout.py`) and behave identically: the same table
entries, text and messages (the port and how it was verified:
`tools/yakogl-tools/src/glsl.rs`).

# Compiling at run time (dEQP-GLES2)

The offline table can only hold shaders that existed at build time, and the
Khronos CTS writes its shaders as it runs. A build with the cargo feature
`shaderc-online` compiles them in the library itself (`src/shaderc/online/`,
`src/shaderc/SHADERC_NOTES.md`).

# The Mesa reference

`tests/reference/blobs.rs` (PowerVR, `tools/glsl2usc.sh`, pco_shc) and
`tests/reference/vivante_blobs.rs` (GC7000, `tools/vivante/gen_shader_table.py`,
etna_shc) are what Mesa's compilers made of the source list below. They are the
reference our compiler is measured against, compiled as `shaderc::mesa_reference`
into the host tests (`host-test`) and into one kind of product build only: a
measurement image that takes the reference as its shader table (cargo feature
`mesa-reference-table`, which Kconfig `YAKOGL_SHADERC_OFFLINE` and the C builds'
`SHADERC offline` select; the bare-metal build, which has no compiler yet). No
other build links a Mesa-built row: `tools/check.sh` builds the image archive for
every OSAL and GPU with the compiler and counts the reference's symbols ("no Mesa
reference in the artefact"). The precompiled table below will replace the
measurement use.

# The source list and the precompiler

`tools/shaders/precompiled.list` is the one list of the shaders compiled ahead of
time, for every table; its head documents the syntax. A line is one directive:

```text
dir es100 gc7000                      # a directory, and what it is for
src femtovg/fill_color.frag           # an input of the PowerVR table, in row order
blend one,inv_src_alpha               # a variant every fragment shader gets ...
for es300/*.frag one,inv_src_alpha;replace@f16x4  # ... unless a glob picks others
app femtovg                           # the programs an application links:
pair femtovg/main.vert femtovg/fill_color.frag
```

Three generators read it: `tools/glsl2usc.sh` (the PowerVR Mesa reference from
pco_shc: `src`, `blend`, `for`, `skip-failures`, through `yakogl-tools glsl2usc
--sources`, which regenerates the committed `tests/reference/blobs.rs` byte for
byte),
`tools/vivante/gen_shader_table.py` (the GC7000 table from etna_shc: its directory
allowlist is the `dir` lines with the `gc7000` role, and a directory with no line
fails it) and `yakogl-precompile`, which reads all of it. The list's Rust reader
(`tools/precompile/src/list.rs`) and the variant spec parser are compiled into both
Rust tools. The `gl_test` and `gl_test_es100` apps are what `gl_test.c` links,
read out of its text: `tools/precompile/gl_test_pairs.py` prints them and
`--check`s the list against them.

**`yakogl-precompile`** (`tools/precompile`, a workspace member that depends on
nothing but the library) compiles the list with our own compiler, on the host, into
the table an image carries in front of the compiler (the precompiled tier,
below). It links the library as an image does -- `shaderc-online`,
`no-shader-table`, and not `host-test`, which changes code the compiler runs -- and
drives `SHC_ONLINE`, the back end an image installs, through its own entry points
in the GL core's order: each listed program's sources compiled, linked (so the
link's own records are made: a fragment shader compiled again with a varying the
vertex shader never writes read as 0, or for a constant `gl_Position.w`; a vertex
shader laid out with the program's attribute locations), and the variants a draw
asks for asked of the linked fragment shader (the list's specs on the PowerVR; the
opposite winding of a `gl_FrontFacing` reader on the GC7000); each source no
program links compiled alone. Every record the compiler's cache held is a row.

```sh
cargo run -p yakogl-precompile --features gpu-powervr -- [-o OUT] [--app NAME]...
cargo run -p yakogl-precompile --features gpu-vivante,report-es2 -- ...
```

| Option | Default | |
|---|---|---|
| `-o OUT` | `build/precompiled/<gpu>[-es2].rs` | the table (Rust; never committed) |
| `--list LIST` | `tools/shaders/precompiled.list` | |
| `--app NAME` | every app and every listed source | one application's programs only (repeatable) |
| `--refused-steps FILE` | `tests/fixtures/precompile_refused_<gpu>[_es2].txt` | the links and variants it refuses (a program the GL will not link, a blend state whose draws it refuses): the whole list's run must refuse exactly these; `PRECOMPILE_REFUSED_WRITE=1` writes them |
| `--verify TABLE` | | TABLE must be the regeneration, and each of its rows what the compiler makes for that row alone in a fresh cache |
| `--pin COUNTS` | | each source's row count must be the run's file in the directory COUNTS (`tests/fixtures/precompile_counts/<gpu>[_es2]-<app>.txt`, one line per source), byte for byte; `PRECOMPILE_PIN_WRITE=1` writes it |

`--describe VS FS [-D NAME[=VALUE]]...` (a `gpu-vivante` build) makes no table:
it compiles and links one program from two files, as the GL does, and prints
what a draw with it tells the GC7000 -- each stage's instructions and
temporaries, the vertex shader's output rows and `VS_LOAD_BALANCING`, and the
varying rows and counts the draw programs, row by row. It is for an
application's shaders that cannot be committed. `-D` puts a `#define` after
each source's `#version` line. Exit status 3 means the compiler refused the
program; the last line gives its message as it is.

```sh
cargo run -q -p yakogl-precompile --features gpu-vivante -- --describe app.vert app.frag [-D NAME[=VALUE]]...
```

The GPU is a feature, exactly one (`gpu-powervr`, `gpu-vivante`), and
`report-es2` builds the compiler of an image that reports ES 2.0. The table is a
`ShcPrecompiledRow` array with the columns our rows need beside it: the record key
the compiler's cache finds a row by (the source's SHA-256 chained with the zeroed
varyings, the attribute map and the facts), the source as an index into
`SHC_PRECOMPILED_SOURCES`, and the facts (`w_constant`, the sampler-state key, the
attribute map). What a row does not repeat is its compile's reflection -- varyings,
uniforms, uniform blocks, and the facts the compiler derived from the source --
which one `ShcPrecompiledReflection` per compile holds. A compile is a source, its
stage, and whether it left its attribute layout to the link; no variant of one
changes those fields. The attribute layout itself is per row, because a vertex
shader that defers its layout is compiled twice -- once with no layout, once with
the link's map -- and the two records differ exactly there. A compile whose rows
disagree on a field stored once is a refusal, naming every field it sees. The printers
and the idiom are shared with `yakogl-tools`' `emit.rs` (`shc_print.rs`, the
`ShcBlob` table of the Mesa reference and of `internal.rs`), whose rows keep the
whole reflection in their shader. `shc_print.rs` is built into both tools --
`emit.rs`, and `yakogl-precompile` through `#[path]` -- so it holds only what both
print: a printer or a struct field that one of them needs and the other does not is
dead code in the other, and every gate row that builds `yakogl-tools` reports it. Its
header carries the toolchain mark, which says which compiler made it:

```text
// toolchain: yakogl=<crate version> commit=<git sha>[+dirty] gpu=<powervr|gc7000> es2=<0|1>
```

The internal shaders (`tools/shaders/internal/`: fbload, clear; GLSL 450 that the back ends carry
themselves) are out of its scope for now and skipped by count. `tools/check.sh`
lints and tests it per build, and `tools/precompile/prove.sh FEATURES` runs its
proofs: the table made twice is the same bytes, `--verify`, the counts of the whole
list and of the `femtovg` and `gl_test_es100` sublists pinned, and the table
compiled against the library (`rustc -D warnings`).
`tools/precompile/measure-image.sh APP` builds the AM62P gl_test image three ways
-- the tier off, the app's rows in front of the compiler, those rows with no
compiler at all -- and prints the build seconds, zephyr.bin bytes and the `size -A`
split of `.text`, `.rodata` and `.bss`, which is the comparison
step 6 of the precompiled tier turns on.

Beside the rows the table carries every link the generator made, by record key
(`SHC_PRECOMPILED_LINKS`: the verdict a link takes without the front end), every
row's sampler-state sensitivity and, in a GC7000 table, its 128-bit plane
sensitivity (what a program's first draw asks: `SHC_PRECOMPILED_SENSITIVITY`,
`SHC_PRECOMPILED_WIDE128`), and the toolchain mark as constants (`SHC_PRECOMPILED_GPU`, `_ES2`, `_TOOLCHAIN`).

## The precompiled tier

With the crate feature `precompiled-shaders` (Kconfig
`YAKOGL_PRECOMPILED_SHADERS`, CMake `YAKOGL_PRECOMPILED_SHADERS`; off by
default) the library includes a table this tool made and looks every shader up
in it before compiling (`src/shaderc/precompiled.rs`). The order, at each
of the compiler's entry points (compile, a blend variant, a link's substitution,
the vertex shader laid out at link, a sampler-state variant): the keep cache,
then the table, by the same record key and stage and blend key, then the
compiler. A hit runs no compile; a link the table recorded takes its verdict
from it and a row's sensitivities are read, not computed, so a program made only of
rows runs the compiler not once (`shc_precompiled_hits()` against
`shc_online_compiler_runs()`; on the host the gl_test_es100 app's 100 PowerVR
programs replay with 0 runs, against 3240 without the table). The table is
consulted only while the compiler's switches stand at their boot values, and
`shc_precompiled_set_enabled(0)` turns it off for a measurement. The image logs
the table's mark at the first look-up, and a table made for another GPU or ES
level does not build.

```sh
cargo run -p yakogl-precompile --features gpu-powervr -- --app gl_test_es100 -o build/precompiled/t.rs
YAKOGL_PRECOMPILED_TABLE=$PWD/build/precompiled/t.rs \
  cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,precompiled-shaders
```

Without the compiler (`precompiled-shaders` alone; Kconfig
`YAKOGL_SHADERC_PRECOMPILED_ONLY`, CMake `YAKOGL_SHADERC=precompiled`) the table is
the whole back end, `SHC_PRECOMPILED`: a source is its row or a refusal, a
variant is a row or a refusal, and a program links when the table linked that
pair (or when neither stage declares a uniform and the fragment shader reads no
varying, so that no rule of the compiler's link could decide anything), else it
is refused. Each refusal is `-ENOENT` with one line in the info log, and on the
console once per cause:

```text
precompiled shaders: <vertex|fragment> shader sha256=<hex> is not in this image's precompiled shaders and the image has no shader compiler; add it to <list> and rebuild
precompiled shaders: <name> has no variant for blend key <hex>
precompiled shaders: program <vs>/<fs> was not linked at build time
```

(`<list>` is the list the table was made from, `SHC_PRECOMPILED_LIST`.) gl_test's
closing line ends `precompiled hits <n>, compiler runs <n>`.

An image build with the tier on does the first line itself (capi/yakogl_capi.cmake,
`PRECOMPILED`, into its build directory; `YAKOGL_PRECOMPILED_APPS` names the apps
and is required -- empty is a build error, not the whole list); the table is
rewritten only when it changed.

# Building the pco_shc that reproduces the table

`PCO_SHC` must point at a `pco_shc` built by `tools/pco_shc/build_pco_shc.sh`:
Mesa 26.2.1 from the release tarball, `tools/pco_shc/pco_shc.c` dropped in,
`tools/pco_shc/usclib-tex.cl.patch` applied **and the usclib compiled from it in
the same build** (the script builds Mesa's `mesa_clc` for that, so the host needs
clang/LLVM and SPIRV-LLVM-Translator; the package list is in the
script's header):

    tools/pco_shc/build_pco_shc.sh ~/mesa-26.2.1.tar.xz ~/mesa-build
    PCO_SHC=~/mesa-build/mesa-26.2.1/build/src/imagination/vulkan/pco_shc tools/glsl2usc.sh

The script checks the tarball against `third_party/mesa-26.2.1/UPSTREAM`, and
refuses a usclib whose `usclib_tex_state_base_level` does not test the
texture type against `ROGUE_TEXSTATE_TEXTYPE_STRIDE` (it disassembles
`pco_usclib.spv` with `spirv-dis`). It builds with
`-ffile-prefix-map=<tree>=/mesa`, so the binary does not depend on the
directory it was built in: two builds in two directories gave the same bytes.
It prints the path and the content id `yakogl-tools glsl2usc` will report.

The 2026-10-05 build reproduced **every row** `tests/reference/blobs.rs` held
at the time, byte for byte. On 2026-10-07 the same script on a second host
(LLVM/clang 23.1.2, SPIRV-LLVM-Translator 23.1.1, SPIRV-Tools 1.4.357.0, gcc
16.2.1_p20260926, no libclc — this Mesa config builds `mesa_clc` without it)
with the distro `glslangValidator` 16.4.0 regenerated the table with **all
2476 USC rows byte-identical**; only the header line changed. The table names
its toolchain in its header:

    // toolchain: pco_shc=f537fc86b41f glslang=9e007f4bf514

(the landing host's; the second host's build was `pco_shc=01aa62a069bb
glslang=2e8c31daf6b2`, with the same rows, and the table carried that line
from 2026-10-07 to 2026-10-10 while that host ran the gate)

and `glsl2usc` refuses to overwrite the table with a different one unless
`GLSL2USC_NEW_REFERENCE=1` says so. A different compiler or library version
may give a different id for the same output; check the rows with a comparison
before you accept a new reference.

**Never use a `pco_shc` whose usclib was not rebuilt from the patched
`tex.cl`.** History: the patch makes `textureSize()` and
`textureQueryLevels()` skip `baselevel` for a STRIDE (linear) image, whose
word-1 bits 60..63 are `num_mip_levels`; without it every size came out
halved that many times, and YakoGL samples every texture this way. A
development host once had the patched `tex.cl` but could not rebuild the
usclib (no LLVM/libclc for the build graph), so its `pco_shc` carried a stale
`pco_usclib.spv` (md5 `32d677f94ad9`, no `OpIEqual`/`OpBranchConditional` in
that function) and reproduced only 1735 of the 2042 rows the table held then:
the 307 others were exactly the shaders inlining a usclib texture routine
(`samplerCube`, `sampler2DArray`, `sampler3D`, `textureSize`, `texelFetch`),
10..62 dwords shorter. The committed table was verified on silicon (34/34
`gl_test` cases on the AM62P) with the patch; a table from such a binary would
silently bring the `textureSize()` bug back.

# glsl2usc — build-time GLSL-ES → PowerVR USC blob generator

`glsl2usc` compiles GLSL shaders to PowerVR **USC** machine code + the driver
wiring metadata, and emits the Rust table (`tests/reference/blobs.rs`) the *offline*
shader backend (`src/shaderc/offline.rs`) looks shaders up in by source hash. This is the
offline half of the shader strategy in `DESIGN.md` (§ Shaders): on
Zephyr / bare-metal the PCO+glslang toolchain is too big to run on-target, so app
shaders are precompiled here and embedded.

## Pipeline

```
  *.vert / *.frag
        │  GLSL ES: glslangValidator -S <vert|frag>     (the ES rules, on THIS text)
        │  GLSL ES: glslangValidator -E -S <vert|frag>  (the ES preprocessor)
        │  (GLSL ES 1.00 / 3.00: the result rewritten into Vulkan GLSL 450)
        │  glslangValidator -V -S <vert|frag>       (GLSL → SPIR-V)
        ▼
      *.spv
        │  pco_shc <vs|fs> in.spv                   (SPIR-V → NIR → PCO → USC)
        ▼
  USC dwords (stdout) + metadata (stderr)
        │  parse metadata → ShcShader; sha256(source)
        ▼
  tests/reference/blobs.rs   (one entry per shader)
```

The first two steps are the GLSL ES front end (`tools/yakogl-tools/src/es100.rs`):
an ES source is judged by GLSL ES's own rules, on the bytes the application
wrote, before anything rewrites it, and it is the *preprocessed* text that gets
rewritten. Both are skipped for a GLSL 450 source (this project's internal
shaders), and neither changes the table key, which stays the SHA-256 of the
file's original bytes. `src/shaderc/SHADERC_NOTES.md` has the reasoning and the
measurement.

`pco_shc` is the harness built on the production Mesa PCO backend for the
BXS-4-64 (BVNC 36.53.104.796); it runs the same lowering the real PVR Vulkan
driver runs and copies the driver's register-allocation helpers verbatim, so the
vtxin / coefficient / shared-register layout is identical to shipping silicon.

Every table row is built as the library's own `ShcShader` / `ShcVarying` /
`ShcAttrib` / `ShcUniform` values (full struct literals) and printed from them, so
a field added to those structs fails the tool's build until the emitter handles it.

## Requirements

- `glslangValidator` on `PATH` (GLSL → SPIR-V).
- `pco_shc` built from the Mesa tree by `tools/pco_shc/build_pco_shc.sh` (see
  above; `src/imagination/vulkan/pco_shc.c` there is the project's own harness,
  not upstream). Default path points at the scratchpad
  build: `../scratchpad/mesa-build/mesa-26.2.1/build/src/imagination/vulkan/pco_shc`
  relative to the repository (set `PCO_SHC` otherwise).
- A Rust toolchain (the tool is built by cargo).

## Usage

Regenerate `blobs.rs` (and Mesa's internal programs, `tests/reference/pvr_internal.rs`) from the
source list `tools/shaders/precompiled.list` (canonical, deterministic; the list
is below, "The source list and the precompiler"):

```sh
tools/glsl2usc.sh
GLSL2USC_CACHE=~/.cache/glsl2usc tools/glsl2usc.sh   # reruns take seconds
```

Or drive the tool directly:

```sh
cargo run -p yakogl-tools -- glsl2usc -o tests/reference/blobs.rs \
    tools/shaders/uniform_color.frag tools/shaders/passthrough.vert \
    tools/shaders/interp_color.frag tools/shaders/color_uv.vert \
    tools/shaders/color_uv.frag tools/shaders/mvp.vert tools/shaders/texture.frag
```

List each shader's stage and SHA-256 (after compiling it) without emitting the table:

```sh
cargo run -p yakogl-tools -- glsl2usc --list tools/shaders/*.vert tools/shaders/*.frag
```

Options: `-o FILE` (default: stdout), `--list`, `--blend SPEC` (repeatable, see
below), `--for GLOB=SPEC[;SPEC...]` (the variant list for the fragment shaders whose
path matches GLOB, instead of the `--blend` list; first match wins),
`--pco-debug GLOB=FLAGS` (pco_shc runs under `PCO_DEBUG=FLAGS` for every variant of
the shaders whose path matches GLOB, first match wins: `no_pred_cf` builds an `if`
under the execution mask with a branch over each arm instead of predicating it;
the setting is part of the cache key and each such row says so in the table, on
its header line and above its USC), `--skip-failures` (a shader the compiler cannot
build is reported and left out of the table instead of aborting), `--sources LIST`
(the inputs, `--blend`, `--for` and `--skip-failures` read from the list's `src`,
`blend`, `for` and `skip-failures` lines first; inputs are then optional). Long
options may be abbreviated.

### Config (env vars)

| Var | Default | Meaning |
|---|---|---|
| `PCO_SHC` | the first existing of a short built-in list of candidate paths, the first being `../scratchpad/mesa-build/mesa-26.2.1/build/src/imagination/vulkan/pco_shc` (relative to the repository) | pco_shc binary |
| `GLSLANG` | `glslangValidator` (PATH) | GLSL→SPIR-V compiler |
| `GLSL2USC_CACHE` | unset | directory caching the compiler's output, keyed by the compiled text, stage, variant, the pco_shc binary (size, mtime) and the `PCO_DEBUG` it runs under (`--pco-debug`'s or the environment's; only when set). Writes are not atomic: an interrupted run leaves zero-length entries the next run serves as shaders with no code — delete the directory after a kill |
| `GLSL2USC_KEEP` | unset | keep the temporary directories; if it names a directory, the rewritten GLSL (`.es100to450.glsl`) and the metadata (`.meta.txt`) are written there |
| `GLSL2USC_UNROLL` | unset | unroll `for` loops over uniform arrays (the old text; a different table key) |
| `GLSL2USC_OPT` | unset | run glslang's SPIR-V optimiser before pco_shc (unset, empty and `0` are off) |
| `GLSL2USC_NEW_REFERENCE` | unset | allow `glsl2usc` to write a table whose content id differs from the committed reference (any value but empty and `0`) |
| `YAKOGL_TOOLS` | unset | `glsl2usc.sh`: a prebuilt `yakogl-tools` instead of `cargo run` |
| `GLSL2USC_OUT` | unset | `glsl2usc.sh`: write the table here and stop, leaving `src/` alone (the reproduction `tools/check.sh` compares with the committed table) |

## Adding a shader

1. Drop the GLSL in `tools/shaders/<name>.<vert|frag>`.
   - Uniforms → `layout(push_constant) uniform { … };` (→ `sh0..`, DOUTD).
   - Varyings → `layout(location=N) in/out …` (→ `VARYING_SLOT_VAR0+N`).
   - Attributes → `layout(location=N) in …` (→ `vi` regs in order).
2. Add a `src` line for it to `tools/shaders/precompiled.list` (or pass it on the
   command line), and a `pair` line for each program an application links it into.
3. `tools/glsl2usc.sh` — regenerates `tests/reference/blobs.rs`.
4. The app must `glShaderSource()` the **exact same source bytes**; the offline
   backend matches by SHA-256 of that text. The table's copy of the text
   (`SHC_SOURCE_TABLE`) always ends in a newline, so a source must end in one too.
5. Uniform names for `glGetUniformLocation` are read from the GLSL text: the
   push-constant block's members at std430 offsets (float/vecN/ivecN/bvecN/matN,
   arrays) and the sampler declarations with their `binding`. The block must be
   anonymous (`layout(push_constant) uniform U { ... };`); at most 255 uniforms.

### GLSL ES 1.00 / 3.00 sources

Applications written for OpenGL ES 2.0 pass GLSL ES 1.00 (`attribute`,
`varying`, plain `uniform`s, `gl_FragColor`, `texture2D`) to `glShaderSource`,
ES 3.0 applications GLSL ES 3.00.
`glsl2usc` accepts such files unchanged: its front end rewrites them into the
GLSL 450 the PCO pipeline compiles (attributes and varyings get locations in order
of appearance, uniforms — also struct-typed ones, flattened — become the
push-constant block, samplers get bindings, `gl_FragColor` becomes the location-0
output, cube maps and 2D arrays are sampled through stacked 2D textures) and the
table entry is keyed by the original text, so the application's source stays
byte-identical. Fragment varyings are linked to the vertex shader's outputs by
name at `glLinkProgram` (`shc_varying.name`), so a pair may declare them in any
order. Code outside comments must be ASCII (GLSL's character set).

### Blend and render-target variants

Blending and per-channel colour masks are lowered into the fragment shader on
this GPU, so `glsl2usc.sh` also compiles every fragment shader once per
`blend SPEC[:MASK][@RT]` line of `tools/shaders/precompiled.list` (or per spec of
the first `for GLOB ...` line whose glob matches its path). `SPEC` is
`srgb,drgb[,sa,da[,eqrgb[,eqa]]]` (names as `pco_shc`'s `PCO_SHC_BLEND`) or
`replace` (no blending); `MASK` is the channels `glColorMask` leaves on, a
subset of `rgba` (default all), e.g. `src_alpha,inv_src_alpha:rgb` or
`replace:ga`; `RT` packs the colour output for a float render target (`f16x4`,
`f16`, `f32`; `PCO_SHC_OUT`). A variant with a CONSTANT_* factor reads
`glBlendColor` from 4 dwords appended to the uniform block (`blend_consts_off`),
which the GL core fills at draw time. Add a spec there when an app uses another
combination; the runtime logs "no fragment shader variant for blend key 0x..." and
draws with the plain shader otherwise.

### Samplers

`layout(set = 0, binding = N) uniform sampler2D` compiles natively: the shader
reads a 20-dword combined image+sampler descriptor at `sh[20N..]`, which the
backend DMAs (see `SHADERC_NOTES.md`). The push-constant block follows the
descriptors.

### Internal shaders

The back ends bind some programs themselves (not looked up by apps): the
PowerVR's frame-load quad (a frame that does not clear its target copies what is
there, one program per render-target class), its masked clears (glColorMask
lowered into the shader, 14 masks for RGBA8 and RGBA16F) and its background
object's clear-attach programs; the GC7000's clear quad. Our compiler makes all of
them: `shaders/internal/es/` holds GLSL ES twins (`quad.vert`, `clear.frag`, and
`fbload.frag` in ES 3.00 for texelFetch), the list's `internal` lines name each
program, its source and its variant, and

```sh
cargo run -p yakogl-precompile --features gpu-powervr -- --internal   # src/pvr/internal.rs
cargo run -p yakogl-precompile --features gpu-vivante -- --internal   # src/vivante/internal.rs
```

writes them, committed because every image binds them (with a compiler, a
precompiled table, both or neither); `tools/check.sh` makes both again and
requires the committed bytes. The clear-attach programs (`attach:N`) are our USC
encoder's (`assemble::build_clear_attach`): they move packed colour words, which
no GLSL says.

The frame load's twin reads `u_flip`, a uniform the backend sets to
gl_FragCoord.y's own pair: our compiler hands the shader y in GL's orientation,
mirrored on a flipped target, and the load must read the pixel's own memory row,
so the shader applies the pair again (y * s + o twice is y).

Mesa's programs for the same jobs are reference material: `shaders/internal/`
(GLSL 450), which `glsl2usc.sh` compiles with `yakogl-tools usc-blob` into
`tests/reference/pvr_internal.rs` (the tool replaces a symbol's block in place and
leaves the rest of the file alone; with `--after OTHER --title TEXT` a missing
block is added after OTHER's), and etna's clear pair,
`tests/reference/gc_clear_shader.rs`. `tests/internal_programs.rs` runs each of
ours beside Mesa's in the byte model on the inputs the backend gives it (the
PowerVR's: every frame-load class flipped and not, single- and multisampled, at
pixels across the target; every masked clear over several pixels and colours;
the quad's vertex shader) and requires the same output registers; the GC7000's
pair is etna's word for word. No product image compiles the reference
(`cfg(mesa_reference)`, and the "no Mesa reference in the artefact" row).

### Shaders pco_shc can't compile (prebuilt sidecar)

For a shader the compiler cannot build, supply a `<name>.<frag|vert>.prebuilt.json`
sidecar next to the GLSL with known-good USC dwords + metadata; the tool hashes
the source and emits the entry verbatim (with the sidecar `note` as a comment).
No starter shader needs one any more (`texture.frag` used to). Sidecar schema:

```json
{
  "note": "why this is prebuilt",
  "stage": "fs",
  "temps": 32, "uses_w": 0, "uses_discard": 0, "num_outputs": 1,
  "uniform_dwords": 0, "vs_output_size": 0,
  "varyings": [ { "location": 0, "components": 2, "interp": 0, "vtxout_off": 4 } ],
  "attribs":  [],
  "usc": [ "0x....", "..." ]
}
```

A `<name>.<frag|vert>.override` next to a source is compiled in its place (still
keyed by the original bytes). See `src/shaderc/SHADERC_NOTES.md` for the metadata →
`ShcShader` mapping.

## femtovg-shaders — the FemtoVG sources

`yakogl-tools femtovg-shaders <femtovg-0.26.0/src/renderer/opengl> [outdir]`
writes the texts Slint's FemtoVG renderer assembles at run time (the vertex
shader and every `SELECT_SHADER` / glyph / `NO_DISCARD` permutation) byte for byte
into `tools/shaders/femtovg/`. The committed files come from the no_std fork's
patched `main-fs.glsl`.

## gl-consts — GL / EGL tokens for the Rust core

`yakogl-tools gl-consts` (no arguments) regenerates `src/core/gl_consts.rs` (GL tokens,
`u32`) and `src/gl/egl_consts.rs` (EGL tokens, `i32`) from the Khronos headers under
`include/`. Rerun it when those headers change.

## abi-layout — layout pins for the shared structs

`yakogl-tools abi-layout <driver src>` (this repository's `driver/src`) measures every `#[repr(C)]`
struct the C headers share with the crate (26 structs, 366 fields) with the host C
compiler (`CC`, default `cc`) and writes the numbers twice: `src/abi_layout_check.c`
(`_Static_assert`s) and `src/abi_layout.rs` (const assertions). A change to a header
or a Rust struct that is not mirrored on the other side fails the build; re-run the
tool when a shared struct changes. LP64 targets only.

A table length that a build can set (`GL_MAX_PROGRAMS` and `GL_MAX_SHADERS`,
the crate's `YAKOGL_MAX_PROGRAMS` and `YAKOGL_MAX_SHADERS`) moves the numbers
behind the table. The tool measures with each setting at 1 and at 2 and
writes such a pin as `base + step * <setting>`, so the files do not change
with the settings and hold for every value of them.

## hostharness — host differential harness

Runs GL/EGL call streams through a library build on the host with a recording
platform layer (`rec.c`: all 17 OSAL operations, GPU memory hashes at every submit,
free and exit, decoded kicks) and an interposer on all 222 exported entry points
(return values, output parameters, read-back data): `driver/tools/pvrlab/gl_test.c`
(`gltest.c`, 47 cases), API sweeps (`scen.c`) and hostile
sequences (`hostile.c`), each in twelve platform modes (lagging fences, no CPU view,
map_phys, uninitialised pools, a failing wait, the linux OSAL), under AddressSanitizer —
which covers the library itself, not only the harness.
`compare.sh <out> <libA> <libB> <driver checkout>` compares two libraries (dev and
release) and fails on any difference `allow.txt` does not explain; `run.sh` runs one
library; `report.py` evaluates runs. `hostharness/README.md` has the details and the
list of what is not compared. Note that a comparison against a C tree is no longer
expected to be quiet: the port deliberately diverges from upstream C where the C is
wrong (README.md, "Status"). The regression gate is the comparison against the previous
Rust build.

## vivante — the GC7000 shader tool and the command-stream differ

`tools/vivante/` holds two things for the i.MX8MP's Vivante GC7000, and both are
built inside a Mesa 26.2.1 tree with the etnaviv driver, which is not part of this
repository. `tools/vivante/README.md` has the setup and the measured status.

**The offline shaders.** `etna_shc.c` (a host tool in the Mesa tree, added by
`mesa-etna_shc.patch`) turns OpenGL-flavoured SPIR-V into GC7000 instruction words
plus the reflection the shader table needs; `glsl2vivante.py` rewrites GLSL ES 1.00
and 3.00 into the GLSL 4.60 it expects and reports what compiled. Its ES 1.00 parser
pieces live in `tools/vivante/es100.py`, a verbatim copy of the former Python
glsl2usc's. `gen_shader_table.py` turns that output into the generated table
(`tests/reference/vivante_blobs.rs` and `tests/reference/gc_clear_shader.rs`).

**The command-stream differ**: what does a working driver actually tell this part?
Mesa's etnaviv runs on the host against its own drm-shim, patched by
`mesa-cs-golden.patch` to answer as the board's GC7000UL and to write out every
submit and the memory it points at instead of executing it. `cs_golden.c` draws a
shape through that stack and `cs_ours.c` draws the same shape, with the same GL
calls and the same shader sources, through this library; `cs_decode.py` decodes
either dump, naming registers out of Mesa's own `state_3d.xml.h` and following a
texture descriptor into the memory dump. The two decodes are then diffed. No GPU is
involved on either side, so the answer costs a second rather than a board run, and
it is a measurement rather than a fourth guess at a register — it is how the
fragment-uniform bug was found after three guesses had been spent on it.

Because the answer is only worth what its fidelity is worth, nothing here is
restyled: a changed constant or a changed dump format would destroy the diff.

`cs_ours.c` is the one file the port had to adapt, and not its source: in the C tree
the runner compiles the library's `.c` files, and here the library is Rust, so
`build_cs_ours.sh` builds the archive crate with cargo, appends the parts that are
still C with `ar` and links `cs_ours.c` against that — the same way
`tools/hostharness/run.sh` builds its C harnesses. It takes `gl_test_shaders.h` and
`pvr_render.h` from this repository's `driver/` by default.

# yakogl.ver — the shared libraries' exported ABI

`tools/yakogl.ver` is the linker version script of `libGLESv2.so.2` and
`libEGL.so.1`, the pair a Linux application (and the Khronos conformance suite)
links as `-lEGL -lGLESv2`. Only the Khronos entry points and
`gles_offline_shader_source` leave the library; everything else — the GL core,
the GPU backend, the OSAL, the shader table and the driver's command
generators — is `local`, so an application cannot bind to a name that is not
part of the API.

There is one copy of the code, not two. The GL core, EGL, the backend and the
OSAL share one process-wide state, so they all live in `libGLESv2.so.2`, which
exports the `egl*` entry points as well; `libEGL.so.1` is a forwarder that
carries the soname applications look for and holds one relocation into
`libGLESv2.so.2` so `--as-needed` keeps the `DT_NEEDED` entry and
`dlopen("libEGL.so.1")` still resolves `egl*`. Both are linked from the
assembled `libyakogl.a` with `--whole-archive`, so the archive and the shared
objects cannot drift apart.

Build them with `-DYAKOGL_SHARED=ON` for any OSAL (it needs
`YAKOGL_RUST_LINKAGE=staticlib`, the default).
The host `linux` OSAL builds the pair as a `libEGL` that stands in for an
application under ASan:

```sh
cmake -S yakogl -B build/so -DYAKOGL_OSAL=linux -DYAKOGL_SHARED=ON
cmake --build build/so          # → libGLESv2.so.2.0.0, libEGL.so.1.0.0, libyakogl.a
```

A board pair over `/dev/pvrgpu` (`YAKOGL_OSAL=pvrgpu`) is retired with its
kernel module (`driver/tools/pvrlab/README.md`). Conformance on the boards
runs in Zephyr dEQP images (`tools/cts/README.md`). A library built for a
conformance run still wants `-DYAKOGL_REPORT_ES2=ON`: without it dEQP reads
`GL_MAJOR_VERSION=3` and about seventy negative_api cases cannot pass, because
they require an error that an ES 3.0 context does not raise. Check which one a
built library is, rather than trusting the command line:

```sh
strings libGLESv2.so.2.0.0 | grep -E 'OpenGL ES [23]\.0 YakoGL'
```
# shader-check — the front end as a batch service

`yakogl-tools shader-check` answers one JSON request per line on stdin with one
reply per line on stdout:

```json
{"op": "compile", "stage": "vert", "source": "<GLSL ES text>"}
{"op": "link", "vert": "<GLSL ES text>", "frag": "<GLSL ES text>"}
```
```json
{"ok": true}
{"ok": false, "phase": "validate", "error": "ERROR: 0:5: '=' : cannot convert ..."}
{"error": "<the service is broken, not the shader>"}
```

`ok: false` means the application's shader is wrong; a bare `error` means this
tool is. Nothing merges the two: a caller that cannot tell them apart reports a
missing compiler as a conformance failure. `--codegen` also runs `pco_shc` (the
whole offline pipeline); `--legacy` reproduces the pipeline as it was before the
ES front end existed, for measurement only.

# es100_oracle.py — what dEQP-GLES2 expects of the front end

`tools/es100_oracle.py` parses dEQP's own shader cases
(`<VK-GL-CTS>/data/gles2/shaders/*.test`, ~2,800 sub-cases, each stating
`expect compile_fail | link_fail | pass`), asks `shader-check` for a verdict on
each, and reports how many expectations were met, per file, with the mismatches.
No GPU, no `pco_shc` and no dEQP build are involved.

```sh
tools/es100_oracle.py                        # everything, about three minutes
tools/es100_oracle.py --legacy               # the pipeline before the front end
tools/es100_oracle.py linkage --show-mismatches 20
tools/es100_oracle.py --cts ~/VK-GL-CTS --json out.json
```

The numbers, and the six cases that still do not match, are in
`src/shaderc/SHADERC_NOTES.md`.

### The two failure kinds, ruled

A shader the compiler rejected and a host that could not answer are different
replies and must never be confused. A name that does not fit the pool is a
deterministic property of the shader, so it comes back as
`{"ok": false, "error": ...}`, `GL_COMPILE_STATUS` false with the message in the
info log, and it is cached as a refusal; a service error (`{"error": ...}`, no
`"ok"`) is reserved for the host being unable to answer at all (a missing
compiler, an unreachable server) and is never cached.

## release/redaction-scan.py — the redaction classes on a tree or on new commits

`tools/release/redaction-scan.py [REV]` scans REV's tree (default `HEAD`) with
the classes its header lists and prints every hit
masked; the look-alikes are in `tools/release/redaction-scan.allow`, the
private values (logins, lab host names) only in `YAKOGL_REDACTION_PRIVATE` or
the file `YAKOGL_REDACTION_PRIVATE_FILE` names. Exit 0 clean, 1 an H/M
finding, 3 private classes not run. Before a push,
`tools/release/redaction-scan.py --since origin/main HEAD` reads only what the
new commits bring (every new file version, intermediate ones included, and the
commit messages); it reads the whole tree too when the scanner or the allow
file changed, but cannot see a change of the private values. The tree scan is
the release's and the gate's. `--help` has the format, `--self-test`
the fixtures (the gate row `tools   redaction scan`, `tools/release/check.rows`,
runs it, then the scan of `HEAD`).

## uboot_env.py — a U-Boot environment image, byte for byte

`python3 -I tools/uboot_env.py print|set|unset|check|diff ...` reads and edits
a raw U-Boot environment (a little-endian CRC-32, one flag byte in a
redundant copy, `name=value` strings, an extra NUL, 0x00 or 0xff padding) on
the host, for a board whose Linux has `fw_printenv` but no `fw_setenv` (the
STM32MP257F-DK, #1281): the runner reads the `u-boot-env` partition with
`dd`, edits it here and writes it back. `--size` is one copy's size (default
the file's length); `--redundant` takes two copies at `--offset` and
`--offset2` (default 0 and `--size`), `--second FILE` a copy 2 in its own
file. `set` and `unset` write the inactive copy with flags = active + 1, as
U-Boot's `env save` does, and print the copy and byte range they changed;
variables keep their order, new ones go last, nothing outside that copy
moves, so a `set` and an `unset` of a new variable give the input back byte
for byte. A bad CRC, strings that do not fit, or a name with `=` or NUL is
refused with exit 2 and no output file. `python3 -I -B
tools/testdata/uboot-env/test_uboot_env.py` runs the tests on images it
builds itself; it is not a `tools/check.sh` row yet.

## board-stm32mp2.sh — the STM32MP257F-DK one-shot runner

`tools/board-stm32mp2.sh [--dry-run] status|install|uninstall|disarm`,
`probe <logdir>`, `run <image> <logdir> [name]`, `env-edit ...`, `tally
<rundir>`: the STM32MP257F-DK's return trial and later images, booted once
from the board's own U-Boot off the microSD and back in ST's Linux without a
person (`docs/notes/pre-study-stm32mp257f-dk.md` section 6, #1281). It is
self-contained (`tools/board.sh stm32mp257f-dk` reaches it as the DK's
default backend `uboot-sd`, next section) because the board's Linux has no
`fw_setenv`: `install` reads
the card's `u-boot-env` partition with `dd`, puts the standalone-boot hook in
front of `bootcmd` with `uboot_env.py` on the host, writes the two copies'
range back and proves it with the board's `fw_printenv` (the pristine image
goes back on any mismatch; the undo is printed first, the image kept under
`records/stm32mp257f-dk/uboot-env/` and on the card). `run` stages the image
on bootfs (`/boot/yakogl/`), arms `yako_once`, reboots, waits for a new boot
and reads the console (`BOARD_UART`: a serial bridge or a device) for the
layer's `mp2: ...: PSCI SYSTEM_RESET` end line and the probe's `PASS`/`FAIL`
line; the verdict line has board.sh's shape. `tools/board_stm32mp2_selftest.sh`
runs every verb under `--dry-run` with the board tools stubbed, the
environment edits on a synthetic image and synthetic consoles through the
verdict (a `tools/check.sh` row).

## board-stm32mp2-uboot.sh — the STM32MP257F-DK's typed U-Boot one-shot

`tools/board-stm32mp2-uboot.sh [--dry-run] status | stage <image> | run
[--expect-watchdog] <image> <logdir> [name] | disarm`: run one Zephyr image
from ST's own U-Boot (2023.10, after TF-A v2.10 BL2/BL31 and OP-TEE 4.0) and
return the board to ST's Linux. `BOARD_BOOT` picks the route: `uboot-mmc`
stages the script and the image on the bootfs (`/boot/yakogl/`) of the
microSD ST's U-Boot booted from (its default), or `uboot-tftp` serves them
once through `tools/tftp_oneshot.py` on UDP port 69 (ST's U-Boot has no
`CONFIG_TFTP_PORT`: `NETBOOT_SERVER` names no port). Everything U-Boot is
made to do is one line typed at its prompt by `tools/mp2_uboot_console.py`
(autoboot stopped, the script sourced at `${scriptaddr}`, `run bootcmd` at
the end): nothing is armed in the stored U-Boot environment, `bootcmd` is
never written, everything the line sets is `mp2z_*` and RAM-only, and BL2's
IWDG bounds a hang at ~32 s (`docs/notes/stm32mp257f-dk-uboot-boot.md`,
#1281; the scripts and their mkimage step: `driver/tools/uboot-mp2/`).
`tools/board.sh [--dry-run] stm32mp257f-dk run [--expect-watchdog] <image>
<logdir> [name] | probe <logdir> | status | install | uninstall | disarm`
without `BOARD_BOOT`, or with `BOARD_BOOT=uboot-sd` (the DK's default
backend), calls `tools/board-stm32mp2.sh` (the env-armed one-shot runner of
the section above) with the arguments as given (`--dry-run` first), after
taking the board lease (`/var/tmp/yakogl-board.lease` on the board, the
typed route's; its hold is the runner's own `HOLD_MAX` plus 600 s, 2100 s
with the default bounds), and gives the lease back when the runner returns.
The verdict line (`boot=uboot-sd`, a row) and the exit code (0, 2..8) are the
runner's; board.sh prints no line of its own. `MP2_ONESHOT_RUNNER` names
another runner (the self-test's stub). `BOARD_BOOT=standalone`, the old
spelling (run and status only, without the lease), is refused on every board
with a pointer to `uboot-sd`.

`tools/board.sh [--dry-run] stm32mp257f-dk default <image> <1-9|forever>|nodefault`
(with any `BOARD_BOOT`), and `BOARD_BOOT=sd-default tools/board.sh
[--dry-run] stm32mp257f-dk status|install|uninstall`, are `exec`'d to
`tools/board-stm32mp2-standalone.sh` (the counted default;
`--dry-run` and the runner's exit code pass through, the runner owns the
person gate and the locking). With `BOARD_BOOT=uboot-mmc` or `uboot-tftp`
the typed U-Boot one-shot
verbs `run <image> <logdir> [name]`, `probe <logdir>`, `disarm` and
`uboot-status` (the one-shot runner's own `status`; `probe` is the same read)
go to `tools/board-stm32mp2-uboot.sh` with that `BOARD_BOOT`: board.sh adds
the image check against the DK's
0xa0000000..0xb0000000 window and the board lease, takes no board lock (the
runner's board lock would refuse one already held), and exits with the
runner's code; `tree` is refused with a pointer. Every other verb, and a
verb another `BOARD_BOOT` owns (`status`, `install`, `uninstall` with
`uboot-mmc`/`uboot-tftp`, `uboot-status` with `uboot-sd`), exits 2 naming
the three runners and which `BOARD_BOOT` carries what. The runner `stage` verb
is not routed (call the runner). The runner makes its own run directory under the log directory
(`meta.txt`, `console.raw`, `console.ts`, `typed.log`, `env-before.txt` and
`env-after.txt`, `boot-sha256.txt` and `boot-sha256.after.txt`, the two
diffs, `verdict.txt`) and prints board.sh's verdict line in its `row` form,
never DEV; `python3 -I tools/mp2_uboot_record_check.py <rundir>` reads the
record. What goes into the note is the output of
`tools/probes/stm32mp257f_dk/env_read/summarize.py` (`## fw_printenv diff:
empty`, `## /boot files outside yakogl/: unchanged`), the headings
`python3 -I tools/mp2_uboot_note_check.py` checks. Self-tests without the
board: `tools/board_stm32mp2_uboot_selftest.sh` (every verb, the board
tools stubbed, the live refusals on a fake board),
`driver/tools/uboot-mp2/selftest.sh` (script lint and checks),
`driver/tools/uboot-mp2/qemu/run.sh` (both scripts under real U-Boot 2023.10
in QEMU, a skip line where QEMU is absent), and
`python3 -I tools/uboot_env_mp2_selftest.py` (the DK's environment layout
against `uboot_env.py`).

## mp2_tftp_preflight.sh — can this host serve the DK's TFTP route on UDP 69

`tools/mp2_tftp_preflight.sh` answers that for the `uboot-tftp` route of the
section above: ST's U-Boot ignores `tftpdstp`, so the server must own UDP port
69 (`docs/notes/stm32mp257f-dk-uboot-boot.md`), and serving port 69 must work
without root. It reports `net.ipv4.ip_unprivileged_port_start`, binds UDP 69
once with an unprivileged `python3 -I` socket (released at once), and — when
the bind worked — starts `tools/tftp_oneshot.py` on port 69 over a one-file
directory and fetches that file with a localhost client before stopping the
server. Last line `mp2_tftp_preflight: ready` (exit 0) or
`mp2_tftp_preflight: not ready: <why>` (exit 1). It never changes a sysctl or
the firewall and never calls sudo; the firewall cannot be read without root,
so it leaves to the operator that the host's UDP 69 and ephemeral data ports
pass to the board. `tools/mp2_tftp_preflight_selftest.sh` checks both verdicts
through the overrides `MP2_PREFLIGHT_SYSCTL=<number|unreadable>`,
`MP2_PREFLIGHT_BIND=ok|fail` and `MP2_PREFLIGHT_SERVE=ok|fail`, without
binding anything itself. No board.

## mp2_dt_overlap_check.py — memory claimed twice across devicetree files

`python3 -I tools/mp2_dt_overlap_check.py [--range NAME=ADDR:SIZE]...
FILE.dts|.dtsi|.overlay ...` merges the files in the order given as the
devicetree compiler merges a board with its overlays (a quoted `#include` that
resolves next to its file is read first, once; `&label { }` and `&{/path} { }`
merge into the node they name, a node no file defines getting an empty node; a
later `reg` replaces an earlier one; one built `zephyr.dts` works as the input
too), and collects the memory regions they claim: a child of a
reserved-memory node, a node with `device_type = "memory"`, a child of a memory
node (the image's own section), any other node whose name or label contains
`carveout` or `carve-out`/`carve_out`, and each `--range` (hex or decimal
`ADDR:SIZE`, e.g. the DK's go window `--range go=0xa0000000:0x10000000`).
`reg` is read by the parent's `#address-cells` / `#size-cells` (dtc's default
2/1; 1/1 when the parent sets neither and the reg only fits that). An ancestor
and its descendant are never a pair; a reserved or carveout region lying
inside System RAM is how reserved memory is declared, so memory is compared
only with memory, and an extra with reserved, carveout and other extras
(against the image section or System RAM it would always match: the image is
the window). It prints `overlap: <a> <b> <first>-<last>` per pair (hex,
inclusive; names are a node's first label, else its path) and a
`N region(s), M overlap(s)` count line, and exits 1 on any overlap, 0 on none,
2 on a usage or parse error. `tools/mp2_dt_overlap_selftest.sh` runs it on
fixtures it writes at run time: a double claim, adjacent ranges that do not
overlap, a 2/2-cells chain, the go window clear of / one byte into a reserved
region, two overlapping extras, a bad `--range`, a missing file. No board,
python3 standard library only.

## land.sh — land one branch tip on main

main moves through pull requests: a pull request, the full gate on it
(`.github/workflows/gate.yml` runs `tools/check.sh --no-clippy --changed
<merge base>` on every pull request from a branch of this repository, and
every row nightly on main), a review, a merge. Locally
an agent runs only the tests it added or changed (`CONTRIBUTING.md`); the
gate is the CI's job.

`tools/land.sh <name> <tip> <message-file>` is the older direct path, and it
pushes to main itself. It merges the tip `--no-ff` into a detached worktree of
`origin/main`, asserts `HEAD^2 == <tip>` (a merge that did not take the tip is a
refusal, not a landing), and runs `tools/check.sh --local HEAD^1` there: the
rows the merge can reach, or the local set when it reaches a shared layer.
`LAND_GATE=changed` runs `--changed HEAD^1` instead and `LAND_GATE=full` every
row. It pushes only on gate rc 0, then proves the *tip* is an ancestor of
`origin/main` before removing the worktree. Exit codes name what stopped it:
1 gate red, 8 the merge did not take, 2 pushed but not proven, 9 a
precondition. The merge message is a file because `git merge -F -` cannot read
stdin.
