<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali-G610 (Valhall v10) and Mali-G31 (Bifrost v7) shader references: the shim driver and pan_shc

The product path for this GPU is our own compiler (`src/shaderc/online/`, a
Valhall back end to come). Everything here is an instrument. There are two,
and each answers its own question:

| Question | Instrument |
|---|---|
| Which bytes does Mesa's GL driver make for this GLSL ES 1.00 program? | **The shim driver**: Mesa 26.2.1's own gallium panfrost driver on the host, on Mesa's drm-shim, no GPU (`drm_shim_ref.sh`, `gl_ref.py`). It reads the ES 1.00 text YakoGL receives and takes the GLSL path the board's driver takes. This is the byte reference. |
| What does the driver need to run those bytes: the FAU (push uniform) and sysval layout, where each uniform is, the varying layout, attribute records, preload and register counts, the IDVS split and `no_psiz` offsets, the early-ZS table, the FS facts? | **`pan_shc`**: Mesa's compiler called directly, with the driver's preparation transcribed, printing all of that as JSON. The trace prints some of the values (the FAU words, "Register allocation", "Preload", each program's VA); `pan_shc` names them (which uniform or sysval a FAU word is, the layouts, the facts the trace has no field for). |

`pan_shc`'s bytes equal the shim driver's except where its SPIR-V front end
differs from Mesa's GLSL path (the gaps below). So its metadata is the metadata
of the shim driver's program only for a region the case list shows as equal.

## pan_shc

`pan_shc.c` is a C program built inside a Mesa 26.2.1 tree, like
`tools/v3d/v3d_shc.c`. C is allowed here only because it is built in Mesa's tree
and calls Mesa's compiler; nothing of it ships. It reads one GL program as two
OpenGL SPIR-V modules and does what Mesa does for a `GL_ARB_gl_spirv` program
and a draw, each pass cited by Mesa file:line in the source:

1. `_mesa_spirv_to_nir` with panfrost's caps (gl_FragCoord, gl_PointCoord and
   gl_FrontFacing stay system values);
2. the linker: `remove_dead_varyings_pre_linking`, `preprocess_shader`,
   `prelink_lowering`, `nir_lower_io_passes` + `nir_opt_varyings_bulk`;
3. st/mesa: the uniform storage (panfrost packs uniforms: one dword per
   component, `PackedDriverUniformStorage`), `st_nir_lower_wpos_ytransform` (the
   upper-left, integer-centre origin), the 64-bit lowering, `st_finalize_nir`,
   `nir_lower_uniforms_to_ubo` (the uniforms become UBO 0) and the variant;
4. the driver: `panfrost_create_shader_state` (`pan_shader.c:500-633`: fragcolor,
   `pan_preprocess_nir`, IO lowering, the VS varying layout), the link (the FS
   takes the VS's layout), then `panfrost_shader_compile` (`:95-239`:
   resource indices, `pan_postprocess_nir`, sysvals into UBO 1, the FAU push
   settings) and `pan_shader_compile` (`bifrost_compile_shader_nir`), and
   `pan_earlyzs_analyze`.

Three gallium passes (`pan_nir_lower_sysvals.c`, `pan_nir_lower_res_indices.c`,
`pan_nir_remove_fragcolor_stores.c`) are compiled from the driver's own files,
copied unmodified; `pan_shc-shim/` stands in for the `pan_context.h` they
include (its sysval and resource-table part, transcribed).

### Build

```sh
tools/mali/build_pan_shc.sh <mesa-26.2.1.tar.xz> <work dir>   # once: extract, configure, build
tools/mali/build_pan_shc.sh --update <work dir>/mesa-26.2.1   # after a change here
tools/mali/build_pan_shc.sh --out <dir> <work dir>/mesa-26.2.1  # the tree only read
```

The tarball is checked against `third_party/mesa-26.2.1/UPSTREAM`. The tree is
configured with `-Dgallium-drivers=panfrost -Dtools=panfrost` and no GL, EGL or
Vulkan: with no GL, Vulkan or CL user, Mesa builds NIR as a stub
(`src/compiler/nir/meson.build:81-95`), so the gallium driver is there only to
make NIR real. The script prints `PAN_SHC=<binary>`.

### Run

```sh
PAN_SHC=<binary> tools/mali/glsl2pan.py vs.vert fs.frag [--gpu-id HEX] [--gpu-variant N] [--prim triangles|lines|points] > out.json 2> disasm.txt
<binary> vs.spv fs.spv [the same options]                  # on SPIR-V you made yourself
```

`glsl2pan.py` rewrites each ES 1.00 stage as GLSL ES 3.10 with explicit
locations and runs `glslangValidator -G` (GLSLANG). It is
`tools/vivante/glsl2vivante.py`'s rewrite with three changes, each to keep what
Mesa sees for the ES 1.00 source: the target is `310 es` (a `460` source keeps
no RelaxedPrecision), gl_FragColor and gl_FragData[0] are `mediump` outputs
(GLSL ES 1.00 section 7.2), and gl_Position is not moved first. Attribute,
varying and uniform locations are the declaration order; varyings are linked by
name.

stdout is the line `pan_shc: build <git describe of this tree> mesa 26.2.1`,
then one JSON object; stderr has the disassembly of each region
(`pan_disassemble`: `disassemble_valhall` for arch >= 9, `disassemble_bifrost`
for arch 7, with each instruction's or clause's bytes). The JSON:

- `gpu`: `gpu_id` (default 0xa8670005, the board's GPU_ID), arch, model,
  `gpu_variant` (`assumed` 0 unless given: the compiler reads it only to pick
  the model for its statistics, `bifrost_compile.c:4038-4045`), `prim`.
- `attributes`: per attribute, its GL location and per slot the attribute
  record index and, for arch >= 9, its Valhall handle (`table 1 << 24 |
  index`).
- `vs` and `fs`: `work_reg_count`, `preload` (bit n = register n is live at
  entry), `code` (the binary as 64-bit words) and `regions` with their offsets:
  - VS: `position` at 0, `position_no_psiz` at `no_psiz_offset` when the VS
    writes gl_PointSize (packed right after the position program), `varying` at
    `secondary_offset` (packed last), with `secondary_work_reg_count` and
    `secondary_preload`; `idvs`, `writes_point_size`, `needs_extended_fifo`;
    `draw_position_region`, the region a draw of `--prim` runs as its position
    program (the driver packs three program descriptors and a draw that is not
    of points takes the second, which points at `no_psiz_offset`:
    `pan_cmdstream.c:4502-4555`, `pan_cmdstream.h:238-249`);
  - `varying_layout` (VS: the compact layout the FS also uses, per slot its
    location, ALU type, components, section and byte offset) and
    `varying_formats` (FS);
  - `uniforms`: per uniform, its dword in UBO 0 and its size, or a sampler's
    binding, and the state uniform `gl_FbWposYTransform` when the FS reads
    gl_FragCoord;
  - `sysvals`: what UBO 1 holds, one vec4 each (the viewport scale and offset in
    a VS, the blend constants always in an FS);
  - `fau`: every pushed 32-bit word (FAU slot = word / 2): a UBO word with the
    sysval or uniform it is, or a constant the compiler promoted;
  - FS: `reads_*`, `can_discard`, `writes_*`, `can_early_z`, `can_fpk`, the
    `hsr` facts, `blend[rt]` (the type of each colour output and the
    blend-shader return offset), `wait_6`/`wait_7`, `uses_ld_var`,
    `noperspective`, and `earlyzs`, the whole `pan_earlyzs_lut` (update and kill
    per state).

`PAN_SHC_PRINT_NIR=1` prints the NIR each stage hands the driver;
`BIFROST_MESA_DEBUG=shaders` the compiler's own dump.

`--prim`: for GLES 2 the driver's FS key is the same for all three primitives.
Point sprite coordinate replacement is `ctx->Point.CoordReplace`, 0 in GLES 2
(`points.c:235`), and panfrost sets `tgsi_texcoord`, so gl_PointCoord adds
nothing (`st_atom_rasterizer.c:217-223`); `line_smooth` is not GLES state. What
`--prim` changes is `draw_position_region`.

## The shim driver

```sh
tools/mali/drm_shim_ref.sh build <mesa-X.Y.Z.tar.xz> <work dir>
tools/mali/drm_shim_ref.sh run <work dir> vs.vert fs.frag <out prefix> [--gpu g610|g310v1..g310v5|g31] [--prim P] [--size WxH] [--viewport X,Y,W,H] [--depth-range N,F]
tools/mali/pan_ref_diff.py list <out prefix>.trace
tools/mali/pan_ref_diff.py diff out.json disasm.txt <trace> --draw    # pan_shc vs the trace's draw
PAN_SHC=<binary> tools/mali/ref_cases.py <work dir> <out dir>         # the control cases
```

`build` makes gallium panfrost with EGL (surfaceless), GLES 2 and the drm-shim.
`--gpu` picks the GPU the shim reports: `g610` (the default), a
Mali-G310 variant of Mesa's model table, for the i.MX 95 measurement
(`docs/notes/mali-g310-vs-g610.md`), or `g31`, the Mali-G31 of the Orange Pi
Zero 2W (below).
`run` draws once with the program through `gl_ref.py` (an FBO, 64x64 unless
`--size` says otherwise, the viewport and depth range of `--viewport` and
`--depth-range` or the whole FBO and 0,1, attributes bound in declaration
order, six vertices, no read-back) with
`BIFROST_MESA_DEBUG=shaders,shaderdb` and a pandecode trace. With
`--uniform-values` it sets every float uniform the two stages declare,
component c of the k-th declared uniform to 16 (k + 1) + c (an integer fp16
holds), so the trace's FAU table names each pushed uniform word by its
value; the Valhall back end's uniform references (`testdata/sel_u_*`) are
drawn so. The shim reports
GPU_ID 0xa8670000 (revision 0; the board's is 5); pan_shc's output for
0xa8670000 and 0xa8670005 is identical except for the `gpu` line (measured on
tri_varying). `MESA_LOADER_DRIVER_OVERRIDE` is set on every arm: without it
the loader, 25.0 and 26.2.1 alike, takes the PCI id of the host's own render
node and loads that driver. For Mesa 25.0 the script also needs
`mesa-glibc-once_flag.patch` (26.2.1's guard for the glibc that defines
once_flag, applied only to a tree that lacks it; no compiler or driver code).

`pan_ref_diff.py diff --draw` pairs pan_shc's regions with the programs that
the descriptors of the trace's first draw name, and compares the instruction
words, `work_reg_count`, the preload mask, the FAU constants and
`secondary_offset` (the module docstring has the rules). The disassembly text
of two Mesa versions differs (`^r0` / `r0^`, `u1` / `u0.w1`), so only the words
count. `pan_ref_diff.py diff-ref A B` compares two traces or `expect.json` files
with each other, for example a board trace with the 25.0.7 shim's.

## Bifrost v7: the Mali-G31

The Mali-G31 of the Allwinner H618 (Orange Pi Zero 2W) is arch 7, Bifrost,
on the job manager (`docs/notes/pre-study-orange-pi-zero-2w.md`). Its GPU_ID
on the board is 0x70930000: Mesa's `pan_arch()` is 7 and `pan_prod_id()` is
`PAN_PROD_ID(7, 0, 3)`, the "G31" row of `src/panfrost/model/pan_model.c:79`
(the arch revision nibble, 9, is not part of the match).

```sh
tools/mali/drm_shim_ref.sh run <work dir> vs.vert fs.frag <out prefix> --gpu g31
PAN_SHC=<binary> tools/mali/glsl2pan.py vs.vert fs.frag --gpu-id 70930000 > out.json 2> disasm.txt
echo "add src_alpha inv_src_alpha add one zero 15 1" | pan_shc --blend --gpu-id 70930000
```

- **The shim driver** (`--gpu g31`): `PAN_GPU_ID=7093`. `panfrost_noop.c` is
  one shim for both kernels and presents panfrost (not panthor) for an id of
  arch 9 or less (`:303-333`); Mesa picks its kmod back end by that DRM driver
  name (`src/panfrost/lib/kmod/pan_kmod.c:54-72`), so the draw takes
  `panfrost_kmod` and gallium's job-manager path. The loader override is
  `panfrost`. The trace is pandecode's v7 job-manager decoding (an Indexed
  Vertex job for an IDVS draw, then a Fragment job; the Renderer State,
  attribute and varying records, the 192-byte Bifrost Tiler Context, the
  framebuffer descriptor) with the Bifrost clause disassembly of each
  program; `.stderr` has the compiler's own dump (NIR and clauses,
  `BIFROST_MESA_DEBUG=shaders,shaderdb`).
- **`mesa-drm-shim-g31.patch`**: the 26.2.1 shim answers no
  `DRM_PANFROST_PARAM_L2_FEATURES`, which `panfrost_kmod.c:197-198`
  requires, so as shipped it makes no screen for any job-manager id. The
  build form applies this patch to a 26.2.1 tree: for `PAN_GPU_ID=7093` the
  shim answers the four registers Mesa queries with the board's values
  (SHADER_PRESENT 0x1, TILER_FEATURES 0x209, MMU_FEATURES 0x2821,
  L2_FEATURES 0x07100206), so the tile hierarchy and the VA range are the
  board's. The other registers Mesa reads (MEM_FEATURES, the thread limits,
  TEXTURE_FEATURES) are the shim's defaults. The panthor path and every
  other id answer as before, so the g610 and g310vN traces do not change.
- **`pan_shc`** takes `--gpu-id 70930000`: the driver half is the same as
  for arch 10 (`pan_shader.c` forks at arch <= 5 and arch >= 9 only, and the
  screen caps pan_shc fixes are those of arch >= 6), the disassembly is
  `disassemble_bifrost`, the attribute records carry no handle, and
  `--blend` builds with `GENX(pan_blend_create_shader)` of v7. Arch 6 and 8
  are refused (no blend builder linked, no board).
- **Free tools of the same build tree**: `bifrost_compiler disasm <file>`
  (`<tree>/build-pan/src/panfrost/bifrost_compiler`, made by `ninja -C
  <tree>/build-pan src/panfrost/bifrost_compiler`) disassembles a raw Bifrost
  binary with the same text as pan_shc's non-verbose lines (any id below
  arch 9 disassembles as Bifrost, `src/panfrost/compiler/bifrost/cmdline.c:
  50-53`; its default is 0x72120000). pandecode for v7 is
  `libpandecode-arch-v7`, reached through `PAN_MESA_DEBUG=trace` on the
  shim.

- **The clause packer's programs**: `tools/mali/bifrost_programs.py` turns
  pan_shc's arch-7 output into one line per program region (and `blend`
  compiles blend shaders of `blend_deqp_ref.py` keys); the repack test of
  `src/shaderc/online/mali/bifrost_isa/clause_tests.rs` unpacks each and
  packs it again byte for byte. The committed subset,
  `tools/mali/isa-ref/bifrost-programs.mesa-26.2.1.txt`, is checked against
  pan_shc by `tools/gate/rows/mali-bifrost-programs-ref.sh`; a whole corpus
  is repacked with `YAKOGL_BIFROST_PROGRAMS=<lines> cargo test -p
  yakogl-mali-bifrost-isa mesa_programs`.

Known gap on arch 7: pan_shc types a VS varying that only copies an
attribute as uint32 (`alu_type` 0x24 in `varying_layout`, at arch 10 too),
where the shim's GLSL path stores it as fp32. On Valhall the store is
untyped and the words agree; on Bifrost the varying program's
`LEA_ATTR_IMM` carries the register format (`.u32` against `.f32` in
`tri_varying`'s varying program).

`pan_ref_diff.py`, `deqp_ref.sh`, `pan_tex_ref.sh` and `pan_zs_ref.sh` read
CSF traces and Valhall disassembly only (`RUN_IDVS`, `RUN_FRAGMENT`, resource
tables, the shader program descriptors); they take no `--gpu`.

## The product route (route.sh)

The rule of the Mali compiler is: a program's words equal Mesa 26.2.1's, or
the program is refused by name. It is measured on the route the product
takes: each stage through `compile`, then `compile_vs_linked` with no
attribute map and `link`, the back end's entry points in the order the GL
core calls them (glCompileShader, glLinkProgram). A helper that calls the
compiler's inner functions can build another program than the product does
(issue #6509), so every measurement and every linked unit test goes through
the entry points (`link_records` in src/shaderc/online/mali/tests.rs).

```sh
tools/mali/route.sh measure <dir> [--jobs N] > main.tsv   # in main's tree
tools/mali/route.sh measure <dir> [--jobs N] > tip.tsv    # in the tip's tree
tools/mali/route.sh compare main.tsv tip.tsv
```

`measure` takes every `<name>.vert` beside a `<name>.frag` in `<dir>` and its
`<name>.expect.json` (`drm_shim_ref.sh run ... --uniform-values`, then
`pan_ref_diff.py extract --draw`), and prints one TSV row per pair, sorted:
the name, `EQUAL` (both stages are the reference's: words, work registers,
preload, FAU words and the secondary offset; the link itself pairs each
fragment read with its vertex slot by name, or refuses), `DIFFER` (compiled,
not the reference's; also a reference that does not parse), `REFUSED` (with
the step, its return code and the log that names the refusal) or `NOREF`
(compiled, no reference), a digest of the compiled words and facts, and the
detail. A directory with no pair, a pair with no row and a share that fails
end the measure with exit 1; a program that kills the measure's process (a
compiler stack overflow, as the `lanecycle` references of
`tests/mali_deqp_b/mali_deqp_defects.rs` once were) is `REFUSED` with `crash: ...` and
the rest of its share goes on. A reference drawn without
`--uniform-values` has every uniform 0; a stage passes when it matches either
draw. The words are compared as they are: an attribute index other than
Mesa's (`LD_ATTR` of an inactive attribute's neighbour) is a difference. The
comparison is the integration tests' own, `tests/mali_ref/mod.rs`
(`differences`; a uniform word is read by its GL type, `gl_DepthRange` and a
mat3's packed count as the tests read them, issue #8783), and the program is
built the same way (`route`: the same entry points in the same order). It
runs `the_measure_reads_a_list` of `tests/mali_ref_selftest.rs` with
`YAKOGL_MALI_MEASURE_LIST` set, in N processes (default 8); without that
variable the test is the measure's self-test in the Mali reference test row.
A row of the gate runs `measure` over `testdata`, so the command itself is
run on every Mali change. The whole corpus (dEQP-GLES2, glmark2, the
shaders of `tools/shaders`) is `tools/mali/corpus_diff.py`'s, with the same
comparison (`docs/notes/mali-corpus-diff.md`).

`compare` (`route_cells.py`) prints the cells main -> tip and the two landing
rules: rule 1, a program main compiles equal to Mesa is refused or different
on the tip; rule 2, a program main refuses compiles on the tip with words that
are not Mesa's; and a program that moved with no reference on the tip. It
prints the count of programs compiled with words that are not Mesa's on each
side, and exits 1 when a rule is broken. Its self-test is
`test_route_cells.py` (a row of the gate).

## Results (2026-10-18)

The board reference is the board's two programs (`testdata/tri*.vert/.frag`,
verbatim from `tri.c` and `tri_varying.c`) under Debian's Mesa 25.0.7 on the
NanoPC-T6, with traces taken with `PAN_MESA_DEBUG=trace,sync` and
`BIFROST_MESA_DEBUG=shaders`.

| Comparison | Regions | Result |
|---|---|---|
| upstream Mesa 25.0.7 on drm-shim vs the board | tri: position, fragment; tri_varying: position, varying, fragment | 5 of 5 byte-equal (`diff-ref`) |
| pan_shc vs Mesa 26.2.1 on drm-shim | the same 5 | 5 of 5 byte-equal (`diff --expect`, the gate row) |
| pan_shc vs the board | the same 5 | 5 of 5 differ (`diff --draw`) |

Each row is a command on committed data, and `pan_ref_diff.py` compares the
words, `work_reg_count`, the preload mask, the FAU words and
`secondary_offset` (the lines below leave out the per-instruction detail):

```sh
cd tools/mali/testdata
T=../pan_ref_diff.py
# board (Mesa 25.0.7) vs the 25.0.7 shim: board-25.0.7/*.pandecode are the board's traces,
# shim-25.0.7/*.trace the shim driver's (drm_shim_ref.sh run on a Mesa 25.0.7 build)
$T diff-ref board-25.0.7/tri.pandecode shim-25.0.7/tri.trace
```
```text
fs.fragment vs 7fffffffc080: byte-equal, 7 instructions
fs.fragment facts: equal, work_reg_count 32, preload 0x3000000000000000 (fau table printed by neither side, not compared)
vs.position vs 7fffffffc000: byte-equal, 7 instructions
vs.position facts: equal, work_reg_count 32, preload 0x3800000000000000 (6 fau words compared)
pan_ref_diff: 2 region(s) compared, 0 differ or missing
```
and `board-25.0.7/tri_varying.pandecode shim-25.0.7/tri_varying.trace`:
```text
fs.fragment vs 7fffffffc100: byte-equal, 6 instructions
fs.fragment facts: equal, work_reg_count 32, preload 0x3000000000000000 (fau table printed by neither side, not compared)
vs.position vs 7fffffffc000: byte-equal, 7 instructions
vs.position facts: equal, work_reg_count 32, preload 0x3800000000000000 (6 fau words compared)
vs.varying vs 7fffffffc080: byte-equal, 3 instructions
vs.varying facts: equal, work_reg_count 32, preload 0x3800000000000000 (6 fau words compared)
secondary_offset: equal, 128
pan_ref_diff: 3 region(s) compared, 0 differ or missing
```
```sh
# pan_shc (a recorded run, pan_shc-out/) vs the board
$T diff pan_shc-out/tri.json pan_shc-out/tri.disasm board-25.0.7/tri.pandecode --draw
```
```text
fs.fragment vs 7fffffffc080: 3 of 7/7 instructions differ (words sha256 8eb3c005a976)
fs.fragment facts: differ: fau absent in reference
vs.position vs 7fffffffc000: 16 of 19/7 instructions differ (words sha256 41ef03dff988)
vs.position facts: differ: fau word 5 pan_shc 00000004, reference 00000000
pan_ref_diff: 2 region(s) compared, 2 differ or missing
```
and `pan_shc-out/tri_varying.json ... board-25.0.7/tri_varying.pandecode --draw`:
```text
fs.fragment vs 7fffffffc100: 8 of 8/6 instructions differ (words sha256 a2e324f5d090)
fs.fragment facts: differ: fau absent in reference
vs.position vs 7fffffffc000: 16 of 19/7 instructions differ (words sha256 41ef03dff988)
vs.position facts: differ: fau word 5 pan_shc 00000004, reference 00000000
vs.varying vs 7fffffffc080: 11 of 11/3 instructions differ (words sha256 ec221f7f002c)
vs.varying facts: differ: fau word 5 pan_shc 00000004, reference 00000000
secondary_offset differs: pan_shc 256, reference 128
pan_ref_diff: 3 region(s) compared, 4 differ or missing
```

(The board's 25.0.7 trace prints no "Fragment FAU" table; `diff` reports that as
absent, not as equal. `board-25.0.7/*.expect.json` are `extract --draw` of the
board traces; `test_pan_ref_diff.py` checks that.)

So every difference between pan_shc and the board is a change from Mesa 25.0.7
to 26.2.1, and not pan_shc's. The causes, from the two versions' code:

- **VS stores** (both position programs, the varying program). 25.0.7 stores
  each output with one `STORE.i128` / `STORE.i96` from the back end
  (25.0.7: `src/panfrost/compiler/bifrost_compile.c:1194-1196`, `bi_emit_store_vary`). 26.2.1 lowers VS outputs
  in NIR to `store_global` at `lea_buf + offset` (26.2.1:
  `src/panfrost/compiler/pan_nir_lower_vs_outputs.c:95`), whose alignment is
  the builder's default, the first source's bit size over 8: one 32-bit
  component, 4 bytes (26.2.1: `src/compiler/nir/nir_builder_opcodes_h.py:143-145`,
  the generator of `nir_build_store_global`).
  `nir_lower_mem_access_bit_sizes` (26.2.1:
  `src/panfrost/compiler/bifrost/bifrost_nir.c:1009-1017`, with
  `mem_access_size_align_cb` at `:776`) then splits every store into `STORE.i32`, and
  each address after the first is a `SHADDX.s64` by 4, 8 or 12. Those three
  constants are promoted FAU words. tri position: 7 instructions in 25.0.7, 19
  in 26.2.1; tri_varying varying: 3, 11.
- **Constants in the FAU.** 26.2.1 promotes repeated immediates into FAU words
  (26.2.1: `src/panfrost/compiler/bifrost/bifrost_compile.c:4495-4515`, enabled by
  `inputs.fau.promote_immediates`, 26.2.1:
  `src/gallium/drivers/panfrost/pan_shader.c:207`); 25.0.7 has no such pass and keeps them as `IADD_IMM`
  (tri FS: `IADD_IMM 0x3C00` in 25.0.7, `MOV r0, u2.w0` with word 4 =
  0x00003c00 in 26.2.1).
- **ATEST's alpha** (tri FS). 25.0.7's back end takes alpha from the packed
  fp16 colour register (25.0.7: `src/panfrost/compiler/bifrost_compile.c:948-969`: `bi_half(..., true)` at `:963`), so
  it first builds `0x3C000000` in a register. 26.2.1 builds ATEST in NIR
  (26.2.1: `src/panfrost/compiler/pan_nir_lower_fs_outputs.c:138-150`) on the alpha value, which folds to the
  fp32 constant `0x3F800000`, an inline constant of ATEST.
- **The mediump varying load** (tri_varying FS). 25.0.7 loads the mediump vec3
  as fp16 in the load itself (`LD_VAR_BUF_IMM.f16 ... src_f32`;
  25.0.7: `src/panfrost/compiler/bifrost_compile.c:554`, `bi_emit_load_vary`,
  register format F16 for a 16-bit destination at `:577`).
  26.2.1 runs `pan_nir_resize_varying_io`
  (`src/panfrost/compiler/bifrost/bifrost_nir.c:902`) before
  `nir_lower_mediump_io` (`:914`). The VS layout's slot is 32-bit, so the pass
  clears the load's `medium_precision` (26.2.1: `src/panfrost/compiler/pan_nir_resize_varying_io.c:62-82`).
  The load stays `LD_VAR_BUF_IMM.f32` and the conversion is a separate
  `V2F32_TO_V2F16` / `FADD.f32 ... .h0`.

The per-instruction detail is the full output of the commands above.

### Control cases

`testdata/cases.txt`: 73 cases, 208 regions (the 9 below, then the S4-S6 programs of #31: `s4_*`, `fvg_*`, `fvgtest_*`, then the constant-coordinate and run-time-index programs of #32 (b): `tex_coord_const`, `vtl_fs`, `uniidx_d`, `uniidx_i`), each pan_shc region against the shim
driver (26.2.1). `ref_cases.py` passes when every region is as recorded. `equal`
means the words and the facts agree. A `differs:<cause>:<n>:<sha256>` pins
the number of differing words and the digest of those words on both sides, so
a gap that closes, and a different difference, both fail until the line is
updated; the facts of a `differs` region are not pinned. Each `differs` closes
with the GLSL front end (the follow-up below).

| Case | What it controls | Result |
|---|---|---|
| tri, tri_varying | the board's programs | all equal |
| uniforms | a vec4 and a float uniform: packed UBO 0 layout, FAU push | equal |
| mat4 | `u_mvp * a_pos` | VS differs: `mat-order` |
| psiz_points, psiz_triangles | gl_PointSize: the position program and its `no_psiz` copy | equal |
| tex_highp | highp FS: sampler2D, a uniform, gl_FragCoord | FS differs: `mediump` |
| tex_mediump, tex_points | the same FS at mediump, triangles and points | FS differs: `mediump` |

## Known gaps of pan_shc (its SPIR-V front end)

- **`mediump`**. Mesa's GLSL path lowers mediump arithmetic to fp16 (the GLSL
  compiler's precision lowering, on because panfrost sets the fp16 caps,
  `pan_screen.c:585-589`). The FS then has `FMA.v2f16` and 16-bit texture
  results. glslang's RelaxedPrecision reaches only the IO variables, and
  spirv_to_nir in the GL environment lowers no ALU. In GLSL ES 1.00,
  gl_FragCoord is mediump too (section 7.2), so a highp FS that reads it
  differs as well (tex_highp). For an FS with any mediump value, the bytes and
  the FAU, register and preload facts come from the shim driver, not from
  pan_shc.
- **`mat-order`**. A matrix times a vector is summed from the first column in
  the GLSL path (`lower_mat_op_to_vec.cpp:165-178`) and from the last in
  spirv_to_nir (`vtn_alu.c:79-90`). The FMA chain has another order, so the
  rounding can differ. The uniform and FAU layout is the same (measured on
  mat4).
- The uniform order follows the declaration order (the GLSL path). spirv_to_nir's
  variable order is different; pan_shc takes the uniforms in location order.
  The uniforms case measured this.

The follow-up that closes both gaps is a GLSL front end for pan_shc (Mesa's
GLSL compiler and `gl_nir_link_glsl` with panfrost's caps), checked with the
same case list.

Not covered by the case list: blend shaders (their own mode, "Blend shaders"
below), more than one colour buffer, line smoothing and user clip planes (not GLES 2),
transform feedback, and anything the case list does not exercise. A score here
says only that nothing the cases cover differs unexpectedly.

## Blend shaders

`pan_shc --blend` compiles Mesa's blend shader for each key it reads on stdin,
one a line, as `GENX(pan_blend_get_shader_locked)` does
(`src/gallium/drivers/panfrost/pan_blend_cso.c:59-132`): the key's state
through `GENX(pan_blend_create_shader)` (`src/panfrost/lib/pan_blend.c:798-946`),
the constants lowered to the sysval UBO, `is_blend`, the sysval UBO pushable,
`pan_preprocess_nir`, `pan_postprocess_nir`, `pan_shader_compile`. The target
is RGBA8 UNORM and the fragment colour fp16 (a mediump gl_FragColor):

```sh
echo "add const_color inv_const_color add const_color inv_const_color 15 1" | pan_shc --blend
#    <rgb func> <rgb src> <rgb dst> <alpha func> <alpha src> <alpha dst> <mask> <samples>
```

stdout: one JSON object a key (`equation`, `work_reg_count`, `words`); stderr:
the disassembly. `NIR_DEBUG=print_fs,print_internal,print_no_inline_consts`
prints the NIR after every NIR pass that changes it (the debug build), which
is what `src/shaderc/online/mali/blend_nir.rs` reproduces pass by pass.

Its words equal the shim driver's for all 13 blend shaders the shim recorded
(`blend_*.expect.json`, `blend_case190_col3`, `blend_case190_col4`,
`blend_case211`; measured 2026-11-12). The references made with it:

```sh
T=tools/mali
python3 -I $T/blend_deqp_ref.py list | pan_shc --blend > out.json
python3 -I $T/blend_deqp_ref.py words out.json > $T/testdata/blend_deqp.words   # 1403 keys
python3 -I $T/blend_deqp_ref.py random | pan_shc --blend > rnd.json
python3 -I $T/blend_deqp_ref.py digest rnd.json > $T/testdata/blend_random.sha   # 2700 keys
python3 -I $T/blend_deqp_ref.py u32 | pan_shc --blend > u32.json
python3 -I $T/blend_deqp_ref.py u32words u32.json > $T/testdata/blend_u32.words   # 100 keys
python3 -I $T/blend_deqp_ref.py min_f32 | pan_shc --blend > min.json
python3 -I $T/blend_deqp_ref.py lines min.json > $T/testdata/blend_min_f32.words   # 1 key, a word a line
```

A key may end in `f32`: the fragment colour is fp32 (a highp ES 3.00
`out vec4`, `src0_type` `nir_type_float32`); or in `u32`: uint32 (a highp
`out uvec4`, `nir_type_uint32`). Mesa converts a uint32 colour from float,
the target's base type (pan_blend.c:837-862), so its words are the fp32
key's: `blend_u32.words` holds the first 100 fp32 keys of `random` with
`u32`, and the backend takes the fp32 key for such a colour
(`a_uint32_colour_s_blend_shaders_are_mesa_s`; measured 2026-11-15, the
100 equal the same keys' fp32 words).

`blend_deqp.words` is every blend shader of dEQP-GLES2
`functional.fragment_ops.blend` (es2fBlendTests.cpp's states that Mesa draws
with a blend shader, the blend colour 0.2, 0.4, 0.6, 0.8); `blend_random.sha`
2700 keys of every function, factor and colour mask: 1500 at 1x and 600 at
4x with an fp16 colour, 600 with an fp32 one. Both runs were made twice and
are identical. The tests are `every_deqp_gles2_blend_shader_is_mesa_s` and
`random_blend_shaders_are_mesa_s` (src/shaderc/online/mali/tests.rs); the
gate's pan_shc row (MESA_PAN_TREE; a gap without it) makes them,
`blend_u32.words`, `blend_min_f32.words` (the backend test
`a_highp_colour_s_blend_shader_reads_it_as_fp32` reads it) and
`blend_nir_rules.rs` again and compares the bytes.

`src/shaderc/online/mali/blend_nir_rules.rs` is generated from the same tree's
`nir_opt_algebraic.py` and `bifrost_nir_algebraic.py`:

```sh
python3 -I tools/mali/gen_blend_nir_rules.py $MESA_PAN_TREE > src/shaderc/online/mali/blend_nir_rules.rs
```

## Gate

`tools/check.sh` (scope `mali`, `tools/mali/*` and `tools/vivante/es100.py`) has
these rows besides the Mali tests:

- **Without a Mesa tree**: `test_pan_ref_diff.py` (11 tests, asserted by
  count). It runs `pan_ref_diff.py` on the committed recorded pan_shc outputs
  (`testdata/pan_shc-out/`) against `testdata/*.expect.json` (exit 0), against
  mutated copies of them (a word, a FAU constant, `work_reg_count`, the preload,
  `secondary_offset`, a missing region: exit 1), on the board's traces
  (`board-25.0.7/`, the first draw only) and the 25.0.7 shim's
  (`shim-25.0.7/`), and parses `ref_cases.py --lint` over the case list.
- **The route's compare**: `test_route_cells.py` (8 tests, asserted by
  count): `route_cells.py` on synthetic rows, each cell and rule.
- **The route's measure**: `route.sh measure testdata` runs and gives one row
  per pair; the rows are not judged.
- **With `MESA_PAN_TREE`** set to a tree from `build_pan_shc.sh`: it builds
  pan_shc from the checkout in a directory of its own (`--out`, the tree is
  only read), requires no compiler warning in pan_shc's sources
  and the build line `pan_shc: build <git describe --always --dirty of this
  checkout> mesa 26.2.1`, runs pan_shc on tri and tri_varying and requires every
  region to be equal to `testdata/*.expect.json` (the shim driver's programs,
  written by `pan_ref_diff.py extract --draw` from `drm_shim_ref.sh run`
  traces): 5 regions compared, 5 planned, 0 differ. Without `MESA_PAN_TREE`
  this row is a gap.

The shim-driver case list (`ref_cases.py`) is not a gate row; it needs the
second Mesa build. A change to `tools/vivante/es100.py`, which glsl2pan.py and
gl_ref.py import, reaches this scope as well as the vivante one.
