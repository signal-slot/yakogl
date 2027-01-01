<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# V3D 4.2 (Raspberry Pi 4) reference instruments

The product path for this GPU is our own online compiler (`src/shaderc/online/v3d/`);
there is no offline table. Everything here is an instrument: `v3d_shc` is the Mesa
reference our compiler is compared with on the same source, and the checks below
vouch for the driver on the host.

`v3d_shc.c` is a host tool built inside a Mesa tree (26.2.1), like
`tools/vivante/etna_shc.c`. It takes one GL program as two OpenGL SPIR-V modules
and runs Mesa's own v3d compiler three times, as the gallium v3d driver does for
a draw: the fragment shader, the vertex shader keyed by the fragment shader's
inputs, and the coordinate shader (the same vertex shader for binning). No
device is needed.

A program, not a stage, is the unit here: the vertex shader writes its varyings
in the order of the fragment shader's `input_slots`, so the vertex shader's
code depends on the fragment shader it is linked with.

Set up once (the tree is not part of this repository):

```sh
cd <mesa-26.2.1>
cp <this dir>/v3d_shc.c src/broadcom/
patch -p1 < <this dir>/mesa-v3d_shc.patch   # adds the meson target
meson setup build-v3d -Dgallium-drivers=v3d -Dvulkan-drivers= -Dplatforms= \
    -Dglx=disabled -Degl=disabled -Dgbm=disabled -Dllvm=disabled -Dtools=
ninja -C build-v3d src/broadcom/v3d_shc src/broadcom/cle/libbroadcom_cle.a
```

`libbroadcom_cle.a` is not a dependency of `v3d_shc`, but the v3d rows of
`tools/check.sh` (`job_check`) and `tools/v3d/check71.sh` (`job71`, `tex71`,
`triangle71`, `tiling71`) link it from `build-v3d` when `MESA_V3D_TREE` names
this tree; without it they fail to link. `tools/setup-gate-host.sh --check`
names any of the libraries those rows link that the tree lacks, with the
`ninja` command that builds them.

`tools/cts/deps-env.sh` makes this tree: `V3D_SHC` is an entry of
`tools/cts/deps.toml` whose build runs the commands above on the pinned
Mesa 26.2.1 tarball, in `<layout>/mesa-v3d/mesa-26.2.1` (`deps-env.sh
--layout`), and checks that the binary runs. `deps-env.sh --build V3D_SHC`
builds it on a host (a couple of minutes; install `deps-env.sh --packages`
first), the gate job builds it on a machine that lacks it (`job_built`), and
`export $(tools/cts/deps-env.sh --present)` then sets
`V3D_SHC=<layout>/mesa-v3d/mesa-26.2.1/build-v3d/src/broadcom/v3d_shc`, the
binary inside its build tree, which `check71.d/gltest_mesa71.sh` also reads.
`deps-env.sh --check` names the entry with that path. The same tree is the
`MESA_V3D_TREE`: deps-env.sh prints `MESA_V3D_TREE=<layout>/mesa-v3d/mesa-26.2.1`
beside `V3D_SHC` (plain and `--present`) when that tree's `build-v3d`
directory exists, and never for a tree without it.

Run it on SPIR-V made the way `tools/vivante/glsl2vivante.py` makes it
(`glslangValidator -G`):

```sh
v3d_shc vs.spv fs.spv [--vpm-size BYTES] [--vs-ret32 MASK] [--fs-ret32 MASK] > out.json 2> disasm.txt
```

`--vs-ret32` and `--fs-ret32` give the stage's sampler return-size key
(`struct v3d_key` `sampler_is_32b`: bit b set when the texture at binding b
returns 32 bits a channel, as the gallium driver sets it for R32F,
RGBA32F/UI/I and the depth formats); default 0, the 16-bit return every
earlier program was compiled with, so no earlier word moves. The programs
of `pin-shaders/` (its `pairs.txt` names each one's flags) are compiled
with them by `sim_fixture.py --pins` into `tests/fixtures/v3d_mesa_pins.txt`
(`pin-shaders/README.md`).

The JSON has the QPU code of `fs`, `vs` and `cs` (64-bit words), each stage's
uniform stream description (`contents` is Mesa's `enum quniform_contents`),
the VPM sizes for the shader state record, the fragment shader's input slots
and flat/noperspective/centroid flags, and the uniform and attribute names.
The disassembly goes to stderr.

Before the v3d compiler sees a shader, the tool runs the passes Mesa's GL
state tracker runs for a GL_ARB_gl_spirv program, in the same order, with the
v3d screen's caps (each pass is cited by Mesa file:line in `v3d_shc.c`):
`_mesa_spirv_to_nir` (glspirv.c), `gl_nir_link_spirv` with
`nir_lower_io_passes` and `nir_opt_varyings_bulk` (gl_nir_linker.c),
`st_link_glsl_to_nir` (st_glsl_to_nir.cpp), and the shader variant st/mesa
creates at the first draw (st_program.c, `st_finalize_nir`,
`nir_unlower_io_to_vars`). What this means for the runtime:

- The two stages are linked and optimised together. A varying the FS does not
  read, or one the VS writes as a constant, can be removed, so the VS and FS
  of one pair belong together; a VS attribute that only fed a removed varying
  is not fetched.
- `attributes`: per attribute, its GL `location` (the SPIR-V Location) and
  `records`, one entry per slot (a `matN` has N): the index of the vertex
  attribute record that slot is fetched through (the compiler's
  `vattr_sizes` index), or `null` when the shader does not read that slot.
- `uniform_names`: per uniform, its `stage` (the stage whose storage holds it
  after the passes above, which can be the VS for a uniform the source reads
  in the FS: `nir_opt_varyings` moves work across the varyings) and its place
  in that storage as a vec4 `slot` and `vec4s`. A QUNIFORM_UNIFORM word is
  `slot * 4 + component`. A vector can be split into one entry per component,
  each at its own slot (`tools/shaders/es100/utri.vert`: `u_scale` at slots 1..4, component k read
  at slot 1 + k), so a name can appear more than once. YakoGL's own compiler
  (`src/shaderc/online/v3d/chain.rs`) writes `word` and `words` instead: the
  IR's dword offset and size, which its QUNIFORM_UNIFORM names directly.
  `tools/v3d/v3d_prog_header.py` reads both.
- `uniform_names` can hold state uniforms with a `state` field. v3d's pixel
  origin is upper left, GL's is lower left, so a `gl_FragCoord` read uses
  `gl_FbWposYTransform` (`FB_WPOS_Y_TRANSFORM`) and a `gl_PointCoord` read
  uses `gl_PntcYTransform` (`FB_PNTC_Y_TRANSFORM`). The runtime writes them
  as Mesa's prog_statevars.c:736-763 does: WPOS is `(1, 0, -1, height)`
  when the framebuffer is not flipped and `(-1, height, 1, 0)` when it is;
  PNTC is `(-1, 1, 0, 0)` when the point origin is lower left XOR the
  framebuffer is flipped, else `(1, 0, 0, 0)`.
- The FS is compiled for a triangle draw (`is_points` false in the FS key).
  A shader that reads `gl_PointCoord` compiles, but that variant reads a
  register nothing writes; a point draw needs a points variant, which the
  tool does not build yet.

`gpu.vpm_size_source` is `assumed` until the VPM size read from the board
(`IDENT1.VPM_SIZE * 8192`) is passed with `--vpm-size`; the compiler uses it for
the VPM configuration, so a table built on the assumption is not final.

The tool is `build-v3d/src/broadcom/v3d_shc` inside the Mesa tree of the set-up above.

## Host checks for the driver (driver/src/v3d)

The programs below check the V3D driver on the host, before any board time. Each
exits non-zero on any failure and when the number of cases it ran differs
from the number it planned, and each was run once against a deliberately
broken copy of the code to show that it can fail.

`tools/check.sh` runs `tex_check`, `cl_golden` and `job_check` against Mesa
26.2.1 and requires each one's own "run (planned)" line. Nothing outside the
repository is needed: `tools/v3d/mesa_ref.sh` builds, from the sources
vendored unmodified in `third_party/mesa-26.2.1`, the packers Mesa generates,
its CLIF decoder, the part of `src/util` that needs, and its format table,
into `build/v3d-check/mesa/` (`tools/v3d/mesa-stub/` holds the two gallium
driver headers and libdrm's that the table and the shared headers include and
nothing here uses). `MESA_V3D_TREE`, a Mesa tree with `build-v3d` (the
tree above), compares against that tree instead; set to a tree without
`build-v3d`, the three rows become one `gap` naming `MESA_V3D_TREE`, which
keeps the run red (`env -u MESA_V3D_TREE` for the reference build).

- `cl_golden.c` (with `cl_golden_mesa.c`): the packets are Mesa's own
  generated packers since 2026-10-01 (`driver/src/v3d/generated/v3d_packet_v42_pack.h`,
  made by the vendored `gen_pack_header.py` from the vendored
  `v3d_packet.xml`; `tools/check.sh` regenerates it and requires the
  committed bytes). cl_golden checks what `v3d_cl.h` adds: for each of the 60
  packets and records the driver writes (`v3d_cl_packets.h`), the struct
  against Mesa's build, and 20,002 value sets (Mesa's unpacker applied to
  all-zero, all-ones and random bytes) never refused and packed to the
  bytes of Mesa's own build; then the refusals (a field too wide, a signed
  field out of range, a misaligned address, a minus-one field at 0, a
  fixed-point or f187 value off its grid, a full list) and `v3d_cl_emit`.
  `1200195 cases run (planned 1200195), 0 failed`. Needs `build-v3d`.
- `frame_check.c`: the clear frame of `driver/src/v3d/v3d_frame.c` decoded by
  Mesa's own CLE decoder (`clif_dump`), which follows the RCL into the
  per-tile list; the packet census must be Mesa's for the same frame. Needs
  `build-v3d` and `ninja -C build-v3d src/broadcom/cle/libbroadcom_cle.a`.
  `--triangle` (built with `-DFRAME_CHECK_TRIANGLE` and the generated
  `tri_prog.h` on the include path, run with `FRAME_CHECK_JSON=<the JSON>`)
  decodes the M5 clear-then-triangle frame: clif follows `GL_SHADER_STATE`
  into the shader state record and the attribute records. It checks the
  packet census (and that no decoded packet is outside it), every decoded
  field of the record and the attribute records against the value Mesa's
  `emit_shader_state_record` derives from v3d_shc's JSON (read by
  frame_check itself, not through the header), the code buffers the record
  points at word for word against the JSON, the uniform streams against
  `v3d_write_uniforms`' rule per `quniform_contents`, and the default
  attribute values. A field the JSON lacks fails the check unless the header
  was generated with an `--assume` for it; the result line counts such reads.
- `hw_mock_test.c`: `driver/src/v3d/v3d_hw.c` against a software model of the
  V3D, PM and ASB registers (`hostshim/` stands in for Zephyr): the order of
  the power-on, MMU and submit writes, and that an unacknowledged bridge, a
  binner out of memory, an MMU fault and a timeout are four different
  results; and the TFU job (`v3d_tfu_run`): the register order of Linux's
  v3d_tfu_job_run, the TFUC wait with CVTCT as a second witness, a stale
  TFUC cleared first, busy, fault, timeout and a missing count apart. It
  proves the sequence, not the silicon. A check.sh row since the TFU.
- `job_check.c`: the job builder `driver/src/v3d/v3d_job.c` (M6): identity
  with the M4/M5 frames, the rollback of a draw that does not fit, a
  three-draw job and the clear quad (M6 step B) through Mesa's CLE decoder.
  Needs `build-v3d`.
- `tex_check.c`: the textures of `driver/src/v3d/v3d_tex.c` (M6 textures).
  Since 2026-10-01 the driver tiles through Mesa's own `v3d_tiling.c`
  (vendored, `driver/src/v3d/v3d_tiling_mesa.c`) and packs the records with
  Mesa's generated packers, so the tiling and record parts below check what
  `v3d_tex.c` hands Mesa (the slice, its offset and padded height, the box);
  the texel addresses of `tools/v3d/tex_pixel_offset.h` remain an
  independent reference for tfu_case, tex_tiling_bench and tex_upload_check.
  It checks
  the level layout against numbers derived by hand from Mesa's
  `v3d_setup_slices` (static, so it cannot be linked), the texel tiling byte
  for byte against Mesa's `v3d_store_tiled_image` (from `libv3d_neon.a`) for
  every level of 13 sizes at every cpp, and the texture and sampler state
  records against `V3D42_*_pack()`. Since the femtovg work it also checks:
  sub-image stores (`v3d_tex_store_box`, what `glTexSubImage2D` needs; femtovg
  updates its 256x1 gradient texture that way) against the same Mesa
  function with a `pipe_box`, 2990 boxes on every level of 9 sizes at every
  cpp, the whole image compared after every box, plus 8 refusals; the source
  formats against Mesa's own format table (`v3dx_format_table.c`, compiled
  by the script with Mesa's flags; `tex_check_mesa_fmt.c` reads it): RGBA8
  and BGRA8 equal Mesa's rows, and RGB8, L8, A8, L8A8, RGB565, RGBA4 and
  RGB5_A1 are refused by name; every GL ES 2.0 sampler (6 min x 2 mag
  filters x 3 x 3 wraps, and femtovg's four) against `V3D42_SAMPLER_STATE_pack`
  of what `v3d_upload_sampler_state_variant` fills; five negative
  controls that must be detected in every run; the packers' refusals (a type
  no supported format has, any field that does not fit: nothing is masked);
  and the TMU P0/P1 uniform words (`v3d_tex_p0/p1`) against
  `V3D42_TMU_CONFIG_PARAMETER_0/1_pack`; and layered images (cube maps):
  the layer stride, size and offsets against numbers derived by hand from
  Mesa's cube_map_stride rule, all 6 faces x every level tiled against
  Mesa's store at Mesa's offsets, and the depth-6 record against
  `V3D42_TEXTURE_SHADER_STATE_pack`. Measured 2026-09-24:
  `351 checks run (planned 351), 0 failed`. Removing the level-1 page
  alignment, `ub_pad` or the UIF XOR each fails it, and so do seven mutants of
  `v3d_tex.c` (listed with their counts in the commit that added them).
  Texel data comes from xorshift32. Two earlier generators were periodic
  (`i * 131 + 1`, period 256 bytes; the low bits of an LCG, period 64 KiB),
  and UIF XOR moves data by a multiple of both, so XOR errors went unseen
  at 512x512 and 256x256.
  Its part 12 checks the ES 3.0 ETC2/EAC formats
  (`v3d_tex_layout_compressed`, `v3d_tex_*_blocks`): block-aware layouts
  derived by hand from `v3d_setup_slices` (17x9, 36x36 with a full chain,
  1x1, a UIF one with `ub_pad` and one with XOR), each of the ten formats
  tiled at every level against Mesa's store with Mesa's block counts, block
  boxes stored and loaded, each format's record against Mesa's row (type,
  swizzle, the sRGB bit of `util_format_is_srgb`), and the texel entry points
  and the TFU refusing a compressed layout. Measured 2026-11-05:
  `669 checks run (planned 669), 0 failed`; dropping the slice bound of the
  box check fails its 5 texel-on-compressed refusals, and rounding the block
  count down corrupts the heap.
  `tools/v3d/tex_check.sh` builds and runs it (against the vendored Mesa
  sources; `MESA_V3D_TREE` optionally names a built Mesa tree instead;
  output in `build/v3d-check/`), and `tools/check.sh` runs that script.
- `tex_filter_ref.h` and `tex_linear_case.h`: the LINEAR board test (dEQP's
  filters as the reference, the scene, the four draws, the verdict and the
  controls), header only, for the samples; `tex_filter_ref_check.c` checks
  them (26 checks). No Mesa tree needed.
- `tex_narrow_case.h`: gl_test 135 (texnarrow), L8, A8 and LA8 sampled
  narrow (R8 / RG8 with a swizzle): the draws, the hashed texels, the
  controls and the verdict; `tex_filter_ref_check.c` part 9 checks it.
- `tex_tiling_bench.h`: times `v3d_tex_store_level` on the board, per size,
  in the caller's memory (it must be the OSAL's non-cacheable `gpu_alloc`),
  and checks every tiled texel; `tex_tiling_bench_check.c` checks the
  harness on the host (19 checks; its timings judge nothing).
- `tfu_case.h`: the TFU probe of `gl_test` case 140 (tfuprobe): the job
  fields packed as Mesa's v3dx_tfu.c does for V3D 4.2, the formats, sizes
  and source variants, and the texel-by-texel compare with
  `v3d_tex_store_level`; `tfu_case_check.c` checks it on the host (the sizes
  reach every tiling, every field against its source, one job as Mesa's
  literals, the refusals, and a compare that finds each kind of error).
- `tex_upload_check.c`: tile at upload. The copy the backend makes at the
  upload from the caller's rows (`v3d_tex_store_box` at the GL core's
  unpack stride) and the copy it makes at a draw from the GL core's storage
  (`v3d_tex_store_level` at `tex_pitch`) are the same bytes, whole image
  and padding: 19 sizes x UNPACK_ALIGNMENT 1/2/4/8 x UNPACK_ROW_LENGTH
  0/w/w+5 = 228 cases, plus two controls that must differ (72 of 72 each)
  and the short-stride refusal: `231 checks run (planned 231), 0 failed`.
  It mirrors two rules from the Rust (`tex_pitch`, `src_row_bytes`,
  cited by file:line in its header); the backend's own tests pin those.

`v3d_prog_header.py` turns one v3d_shc JSON into the C header the frame
builder takes (`v3d_frame_build_triangle`): the QPU code, the uniform
streams and a function per stage that fills `struct v3d_fs_prog` /
`v3d_vs_prog`. A prog_data field the frame builder reads and the JSON lacks
is an error, not a default; `--assume stage.key=value` gets past it, and the
header records every assumption in `<NAME>_ASSUMED` for the image to print.
It also refuses what the builder cannot write (spills, non-zero varying
flags, a uniform `contents` the builder does not support, a points or lines
variant, a VS that writes the point size, a shader with `tmu_dirty_rcl`).
the V3D triangle sample that ran it at build time (removed with the other
per-GPU samples) used no `--assume`: every field came from the JSON
(`tri-shaders/`).

The build commands are in each file's header comment. None of them is a
statement about the GPU: the byte reference for a whole frame is Mesa's
`V3D_DEBUG=clif` dump of the same clear (and, for M5, the same triangle) on
the board.

## Primitive variants (`--prim`)

Mesa compiles the fragment shader for the primitive being drawn
(`v3d_update_compiled_fs`: `is_points`, `is_lines`) and gives a points draw the
vertex shader's point size (`v3d_update_compiled_vs`: `per_vertex_point_size`,
set here when the VS writes `gl_PointSize`). `v3d_shc ... --prim points` builds
that variant; the default is `triangles`, and `gpu.prim` in the JSON names it.
Measured 2026-09-24: `tools/shaders/points.vert` + `tools/shaders/es100/pointcoord.frag` is FS 6 / VS 21 / CS 22
for triangles and FS 10 / VS 23 / CS 24 for points (the FS gains the two
`ldvary` of the point coordinate); `color_uv` is 12 / 31 / 22 in all three.
The runtime picks the variant at draw time from the primitive.

## Sampler indices

A sampler's texture index is the SPIR-V binding the GLSL translator gave it
(`uniform_names[].unit`), not an index `gl_nir_lower_samplers` derives from
uniform storage. The runtime binds a texture unit to that index through
`glUniform1i` on the sampler uniform, so the table carries the binding and the
name, and the mapping is made at draw time.

## The QPU instruction set in the online compiler (src/shaderc/online/v3d)

`src/shaderc/online/v3d/` is the V3D 4.2 QPU instruction set as a Rust module:
a decoder, an encoder, program helpers and a listing in Mesa's text format. It
is the base of the V3D's only product path, our own online compiler, whose
instruction selection (`select.rs`) and program chain (`chain.rs`) live in
the same directory. Mesa's v3d compiler (`v3d_shc`) is only the reference we
compare against. The module is compiled wherever
`online` is, like `vivante` and `powervr`, and its tests run in every
`shaderc-online` row of `tools/check.sh`. The tables are transcribed from
Mesa 26.2.1 `src/broadcom/qpu/qpu_pack.c` (MIT, ver 42 only). No other
source was used.

The contract is **correct or refused**. The encoder decodes every word it
writes, and refuses an instruction whose word would read back as anything
else. So "nothing encodes silently wrong" rests on the decoder, and the
decoder is checked against Mesa on every combination of every field group,
not only on the words Mesa's compiler emits.

### The corpus

`qpu_corpus.txt` is every distinct 64-bit word in the fs, vs and cs code of
every program pair that `glsl2v3d.py` compiles. Regenerate it with:

```sh
tools/v3d/qpu_corpus.py                  # runs glsl2v3d.py itself, or
tools/v3d/glsl2v3d.py --json DIR/pairs.json --keep DIR/keep
tools/v3d/qpu_corpus.py --from DIR       # reuse that run
```

The header holds the counts, and `roundtrip.rs` pins them. A corpus that
grows fails the pin, and the pin is changed on purpose. As generated
(e0c441974, Mesa 26.2.1, after the Qt shaders left `tools/shaders`): 1090 of
1116 pairs compile, which gives 111,083 words and 8,893 distinct words. The
corpus of a87ed25c (37,427 words) was compiled mostly from the Qt shaders and
was replaced with them.

The gl_test programs among the pairs are read out of `gl_test.c` and the
files it includes by `gl_test_reader.py`, one link site at a time. Some
programs have a half that is no `tools/shaders` file: a buffer the case fills
with GLSL while it runs, or a string constant of `gl_test.c`. No pair can
name them. The reader tells such a site from the text and `glsl2v3d.py`
prints it; there is no list of them to keep, so a new case of this kind needs
no change here. A site the reader cannot read fails the run, whatever the
function's other sites are. The reader does not follow the order the C runs
in: a name is read only when every place it is written is one the reader
understands (its rule is at the top of `gl_test_reader.py`), so the cure for
a site it refuses is to write the site in a plainer shape, one of those
`gl_test_reader_selftest.py` lists as read. A name used for two sources in
one function has both at every site, and then `precompiled.list`'s check
names the program gl_test does not link: use two names. The programs of a
table of arms (gl_test 193 and 194) are read for `precompiled.list` and
`sim_fixture.py`, and are not compiled into the corpus.

### The Mesa reference: qpu_ref.c

`qpu_ref.c` prints Mesa's answer for each word on stdin: whether it unpacks,
its re-pack, and its text. Its header has the build command. It compiles
Mesa's three qpu sources itself with `-DNDEBUG`, because build-v3d keeps
assertions on and Mesa asserts on some words it accepts. Mesa's
`v3d_qpu_magic_waddr_name` reads past the end of its table for a magic
address 56..63 (garbage or a segfault, seen here). `qpu_ref` answers those
words `OOB` instead of calling it.

### The tests

Run them with `cargo test -p yakogl-shaderc --no-default-features --features host-test,gpu-powervr,shaderc-online -- v3d::`.

- `golden`: the 45 ver 42 rows of Mesa's `tests/qpu_disasm.c`. Each row
  decodes to Mesa's exact text and encodes back to the same word. The 7
  FADD/FADDNF/FMAX rows also encode back with their operands swapped.
- `roundtrip`: every corpus word decodes and encodes back bit for bit
  (8,893 processed, 0 skipped, 0 differing). Each value the encoder writes
  that the model does not carry is tested against the corpus, with its
  population. The pins name what the corpus cannot measure: 25 operations
  for the unread-operand mux, "bdu without ub" and "offset on an lri/regfile
  branch". A sweep of 1.3 M random words checks that every word the decoder
  accepts encodes back, and that each of the 18 refusal causes fires. There
  are two negative controls: a corrupted FMUL entry fails the round trip,
  and an SHL/SHR name swap passes the round trip but fails the golden text.
- `mesa_ref`: 590,080 words that enumerate every field group (the add half,
  the mul half, signal x flags x raddr_b, every write address, every branch
  field). They are compared with Mesa's answer under a short, named rule for
  the words we refuse on purpose. The gate pins the digest of Mesa's lines
  and recomputes it from our decoder alone. Renaming one operation that the
  corpus never uses (UMAX) fails it. The word-by-word comparison is
  `#[ignore]` because it needs the binary:
  `V3D_QPU_REF=<qpu_ref> cargo test ... mesa_ref -- --ignored --nocapture`.
  Measured 2026-09-24: 0 of 590,080 differ. Classes: 238,665 text, 768
  FTOI* L/H text (decoded, refused by the encoder), 12 IID, 286,632 Mesa
  refuses, 44,724 Mesa lossy, 766 small immediate past the table, 48 LDVPMP
  with MA, 3,105 unnamed magic address, 15,360 bdu 4..7. The gate pins the
  768 as its own count.
- `listing_matches_mesa_on_the_corpus` is `#[ignore]` because it needs the
  `--keep` directory (`V3D_KEEP_DIR=DIR/keep`). Measured 2026-09-24:
  1,630,858 lines, 0 differ.

### Where we differ from Mesa

Mesa's model cannot hold some bit patterns its unpack accepts, and Mesa's
pack(unpack(w)) is not w for them. Mesa also accepts some words it asserts
against or cannot name. This decoder refuses each of these with its own
`DecodeError`, and the encoder refuses the matching instructions:
- STVPM with MA, and LDVPMP with MA;
- the FXCD/FYCD pack variants;
- a small immediate past the table;
- a magic write, or a magic signal address, that Mesa's table does not name
  (25..31, 47..54, 56..63);
- branch condition 1, and bdu 4..7;
- a branch's unused bits, bdu without ub, unused raddr_a, or an unused
  offset.

None of them is in the corpus.

One name differs from Mesa on purpose: Mesa prints the 4.2 IID word as
`vdwwt`, because VDWWT comes first in its table. The model names it `Iid`.

**The encoder refuses FTOIN/FTOIZ/FTOUZ/FTOC with the L or H unpack
(`EncodeError::UnpackUnmeasuredOnSilicon`) until a board run settles
them.** The decoder still reads those words as Mesa's decoder does, so it
reads what exists. They are the one named exception to "every word the
decoder accepts encodes back". Mesa disagrees with itself here:
- Its decoder reads opcodes 249/250 as L and 253/254 as H
  (qpu_pack.c:1062-1065, 1150-1160).
- Its encoder ORs the unpack into opcode 245/246, whose bit 2 is already set
  (qpu_pack.c:1795). So it writes 253/254 for both L and H.
- Its compiler asks for L on every 16-bit source (nir_to_vir.c:1459-1467).
So on the board 253/254 runs where Mesa means L, and nothing measured says
which half the hardware reads for either word. The corpus has 178 distinct
words with these operations, all NONE (245/246). A board run that sends an
f16 value with different halves through 249/250 and 253/254 would settle it;
`roundtrip::ftoi_unpacks_decode_but_are_refused_until_measured` pins the
refusal until then. The ES 2.0 compiler never needs an f16 unpack on these
operations.

## The QPU interpreter, validated on Mesa's code (src/shaderc/online/v3d/sim.rs)

`sim.rs` interprets encoded V3D 4.2 QPU programs through our decoder. It
models one QPU with 16 lanes: the add and mul ALUs, r0..r5 and rf0..rf63, the
flags and conditions, the uniform stream, LDVARY (vary and the C coefficient
in r5), the VPM (LDVPMV_IN, STVPMV), TLB writes with their configuration,
THRSW and the program end, and REL branches. It is test-only (`host-test`,
like `src/shaderc/online/eval.rs`). Anything it does not model stops the run with a reason and
never gives a value.

Every semantic comes from Mesa's compiler (MIT), and the doc comment at the
top of `sim.rs` cites each one. It also names the assumptions (IEEE f32,
round-to-nearest-even f16, the program end when there is no last-THRSW pair)
and what is unmodelled (textures, MULTOP, derivatives, LDUNIFA, TIDX, EIDX,
REVF). Two timing rules were first written from Mesa's validator and then
corrected against Mesa's own code:
- an SFU result in the register file can be read by the next instruction,
  because the hardware stalls (`qpu_schedule.c:779-786`, "sfu-stalls");
- Mesa's "Z from FEP" write moves an undefined register to the TLB
  (`emit_frag_end`), and the hardware ignores that value.

`tests/v3d_sim_mesa.rs` runs Mesa's FS, VS and CS for the real program pairs
of the corpus. It needs no Mesa build, because it reads the checked-in
fixture `tests/fixtures/v3d_mesa_programs.txt` (about 500 KB: 287 real
pairs, 141 of them with Mesa's code words, uniform streams and prog_data;
its header gives the counts). Regenerate the fixture with:

```sh
tools/v3d/sim_fixture.py      # needs v3d_shc, glslangValidator, spirv-dis
```

The IR evaluator runs the same GLSL on the same inputs.

- **One program at a time.** The IR's FS reads what the IR's VS wrote, by
  name. Mesa's FS reads what Mesa's VS wrote: VPM row 4 + i is FS input i.
  Mesa's link step repacks and folds varyings, so a SPIR-V location does not
  name a Mesa input slot.
- **What is compared.** The FS's TLB colour (as f16) and its discards. The
  VS's scaled x and y, Zs and 1/Wc. The CS's clip position and scaled x and
  y. Comparisons are bit for bit, with a stated tolerance only where the
  program ran an SFU op.
- **Result at a0a485d6, measured 2026-09-24, when the fixture had 105
  pairs; not re-measured on the larger fixture:** 105 pairs, 70 tried: 49 agree,
  0 disagree, 21 unmodelled. 35 were not tried (31 are desktop GLSL, which
  our front end refuses). 10,968 values were compared.
- **Negative controls.** In the test, 81 mutants of Mesa's code
  (FADD -> FSUB, or FMUL reading `.l`): 77 are caught, and the 4 survivors
  are named and explained. By hand, LDVARY's r5 made to land one instruction
  early gives 23 disagreements.
- `V3D_SIM_PAIR=<substring>` runs only the matching pairs and prints their IR
  declarations, Mesa's listing and the uniform stream.
- **The three-way check** is `our_programs_agree_with_the_ir_and_with_mesa`,
  in the same file. The fixture lists all real pairs (`real` lines, 287 today).
  For each pair our compiler (`v3d::chain::compile_program`, Target
  `vpm_size` 65536) compiles, the test compares:
  - (a) the interpreter on our FS/VS/CS words, with our uniform stream;
  - (b) the IR evaluator;
  - (c) the interpreter on Mesa's program, when the pair is in the fixture.

  (a) is compared with (b), and with (c) on the colour, the discards and
  the position rows. The varying rows are not compared, because their order
  is each compiler's. Refusals are counted by NotYet name, as coverage.
  Measured 2026-09-24 at a0a485d6, on the fixture of that day (249 real
  pairs plus 1 extra, passthrough + interp_color), before the instruction
  selection grew; not re-measured: 9 compile. (a) vs (b): 6 agree, 0
  disagree, and 3 matrix-attribute pairs are not tried. (a) vs (c): 5 agree.
  12 of 12 mutants of our code are caught.

## V3D 7.1 (Raspberry Pi 5) references, before the board

Host-only work from `docs/notes/pre-study-rpi5.md`, items H1 to H3. Nothing
here ran on a board, and the Pi 4 (4.2) data above is not touched.

**Status.** H1, H2 and H3 ran on 2026-10-29 on a Mesa 26.2.1 build made by
the `build` command below (Mesa's own ninja graph, one patched meson target
for `src/broadcom/v3d_shc.c` from this repository). The corpus files, the
count tables and the `shim71/` golden files in this directory are its
output; the exact commands are below, and re-running one of them must
reproduce the bytes.

**H1, the facts file.** `driver/docs/rpi5-v3d71-facts.md` has every register,
interrupt, clock, power-domain and MMU fact the note uses, each with a
`linux:`, `rpi:` or `docs:` citation (file and line) read from clones of
Linux `v6.18`, the Raspberry Pi kernel `rpi-6.12.y` branch and
`raspberrypi/documentation`, all three at the pinned commits the file's
first table names. To re-check a line, clone that commit and
`sed -n 'Np' FILE`.

**H2, `v3d_shc` at 7.1.** One binary serves both devices: `--device 42`
(default, output unchanged) or `--device 71` (ver 71, no accumulators, 64 KiB
VPM, 16 QPUs, rev 7 and compat_rev 0 as Mesa's drm-shim reports them).
`--rev` and `--compat-rev` change the revision, which changes the code through
`v3d_device_has_unpack_max0`. The Pi 5's real revision is not known (U2).

```sh
tools/v3d/drm_shim_ref.sh build <mesa-26.2.1.tar.xz> <work dir>  # also builds v3d_shc
export V3D_SHC=<work dir>/mesa-26.2.1/build/src/broadcom/v3d_shc
tools/v3d/qpu_corpus.py --device 42 --out <copy 1>  # compare the two copies, then
tools/v3d/qpu_corpus.py --device 42 --out <copy 2>  # copy 1 with qpu_corpus.txt
tools/v3d/qpu_corpus.py --device 71                 # writes qpu_corpus_71.txt and qpu_counts_71.tsv
tools/v3d/qpu_corpus.py --device 71 --out <copy>    # the copy must have the same bytes
```

Measured 2026-10-29 with that build: the two 42 runs are byte-identical,
and their words and counts equal `qpu_corpus.txt` (1090 pairs ok of 1116;
111,083 words: fs 38,469, vs 41,598, cs 31,016; 8,893 unique) apart from
that file's `# build:` line, which names the tree that ran the tool. The
two 71 runs are byte-identical too: the same 1090 pairs, 91,412 words
(fs 34,005, vs 34,012, cs 23,395) and 9,078 unique words.

`qpu_corpus_71.txt` is the 7.1 twin of `qpu_corpus.txt` (same programs: ours
and femtovg's; the Qt shaders left `tools/shaders` before the 4.2 corpus was
regenerated, see above). `qpu_counts_<dev>.tsv` has the instruction count of
every program for fs, vs and cs, so the 7.1 count sits beside the 4.2 one.
The devices differ per program: `color_uv` is fs 12, vs 31, cs 22 at 4.2
and fs 12, vs 26, cs 15 at 7.1.

**`hazards71`, Mesa's `qpu_validate` verdicts at 7.1 (an oracle table).**
`hazards71.c` feeds hand-chosen short 7.1 instruction sequences through Mesa
26.2.1's own `qpu_validate()` (`src/broadcom/compiler/qpu_validate.c`,
`#include`d unchanged, with only the container types it walks declared) at
devinfo ver 71, after Mesa's `v3d_qpu_instr_pack` and unpack at 71.
`hazards71.tsv` has a `#` header (its SPDX lines, as `sched71_oracle.tsv`
carries them, and the column names) and then one line per case: the words,
Mesa's verdict (`ok`, or `ip <n>: <message>` of the first failing rule) and the
case name. The header of `hazards71.c` has the format and cites the
`qpu_validate.c` line of each case.
The table has at least one `ok` and one rejected row for every `ver >= 71`
branch (small immediates, ldvary in the second thrsw delay slot, the 7.1
reserved magic waddrs, the RF2-3 and RF-write-at-THREND rules, and the 4.2-only
rules that must not apply at 7.1), and rows for ldvary/ldunif, thrsw and branch
delay slots, TMU/TLB exclusivity, rtop and the last-thrsw rules. The rf0
implicit writes, the raddr ports and the SFU latency are not validator rules at
7.1 (only `qpu_schedule.c` knows rf0; 7.1 has one raddr per operand; the
validator counts only 4.2 magic SFU writes), so those rows read `ok` on purpose.
`tools/v3d/hazards71.sh` rebuilds the driver against the tree `MESA_V3D_TREE`
names (`--tree` and `--build` instead; exit 77 without one) and rewrites the
table; `--check` compares instead and exits 1 on any byte of difference.
`tests/v3d71_verify_oracle.rs` holds `verify71` to the table with no Mesa
input: every row agrees or is pinned there by name with its reason.

**H3, Mesa's GL driver on the drm-shim.** Same method as
`tools/mali/drm_shim_ref.sh`: Mesa 26.2.1 with `-Dgallium-drivers=v3d` and
`-Dtools=drm-shim`, the shim reporting the GPU named by `V3D_GPU_ID`.

```sh
tools/v3d/drm_shim_ref.sh run <work dir> clear    tools/v3d/shim71/clear    71
tools/v3d/drm_shim_ref.sh run <work dir> triangle tools/v3d/shim71/triangle 71
```

`gl_ref.py` draws the case on an EGL surfaceless display into a 64x64 FBO.
`V3D_DEBUG=clif` makes Mesa write the control lists it submits. The shim's
`SUBMIT_CL` does nothing, but the dump comes first (`v3d_job.c`,
`v3d_clif_dump` before `v3d_ioctl`). `<out prefix>.clif` is the golden file
for the 7.1 frame builder and packet work (H4, H5). The `run` form splits
nothing: Mesa's log lines and the CLIF share stderr, so the golden keeps
Mesa's `MESA: info:` line prefixes and `<out prefix>.stderr` repeats the
file; `<out prefix>.stdout` holds `gl_ref.py`'s two lines.

Measured 2026-10-29 with the build above, stored under `shim71/`: the shim
names the GPU in the renderer string (`gl_ref: renderer V3D 7.1.7.0`), both
cases print `glGetError 0x0`, and re-running gives byte-identical files.
`shim71/clear.clif` (173 lines) is the three lists of a clear-only job:
binning (`TILE_BINNING_MODE_CFG`, `CLEAR_VCD_CACHE`, `START_TILE_BINNING`,
`FLUSH`), a render list that clears the frame (`TILE_RENDERING_MODE_CFG_*`,
`STORE`, `CLEAR_RT`, `END_TILE`) and a bin list (`IMPLICIT_TILE_COORDS`,
`PRIM_LIST_FORMAT`, `STORE` as `rgba8`, `CLEAR_RT`, `RETURN`).
`shim71/triangle.clif` (346 lines) adds the draw: `ZERO_ALL_FLATSHADE_FLAGS`
(and its two siblings), `SAMPLE_STATE`, `VERTEX_ARRAY_PRIMS` (mode
TRIANGLES), the shader binary with `shadrec_gl_main` and two
`shadrec_gl_attr` records, and the vertex array buffer.

`qpu_counts_<dev>.tsv`'s second header line names the command and the corpus
file it wrote, so a table regenerated to a scratch copy differs from the
committed one only in that line; the rows are byte-identical.

### Mesa 7.1 reference-count tables

Four scripts run Mesa 26.2.1's `v3d_shc --device 71` (rev 7, compat_rev 0)
over a shader set and write one table of names and numbers, never shader
text. Each needs `V3D_SHC`, the `v3d_shc` binary (H2: Mesa 26.2.1's
`build-v3d`, which `tools/cts/deps-env.sh --build V3D_SHC` makes and
`--present` exports, see "Set up once"; or `drm_shim_ref.sh build`); without
it the script exits 3 and says `gap: V3D_SHC`. Each also needs `glslangValidator` and `python3`. The
sources are translated as `glsl2v3d.py` does (glsl2vivante's
`translate_es100_gl`, then `glslangValidator -G`). The numbers are what the
online 7.1 back end's instruction counts are compared with. A second run
writes the same bytes.

| Table | Corpus | Columns | Read by |
|---|---|---|---|
| `tools/v3d/es100_counts_71.tsv` | every `.vert`/`.frag` under `tools/shaders/es100`, one row per source, each paired with a stub of the other stage | path, stage (vs\|fs), compiled (yes\|no), Mesa's reason (`ok` or the failing step), instructions, threads, uniforms (`-` when not compiled) | `tests/v3d71_online_corpus.rs` |
| `tools/shaders/glmark2_counts_71.tsv` | every vertex/fragment pair of the glmark2-es2 corpus (GPL text, generated, never committed) | key (`<vs file>+<fs file>`, as `tests/glmark2_corpus.rs` names a pair), vs instructions, fs instructions, vs threads, fs threads, reason (`-` for the numbers when refused) | the glmark2 7.1 corpus test (`tests/shaderc71_glmark2_corpus.rs`, being added) |
| `tools/shaders/deqp_es2_lib_counts_71.tsv` | the `expect pass` / `build_successful` version-100 programs of the dEQP-GLES2 `data/gles2/shaders/*.test` library (VK-GL-CTS 93bca01) | case (`file.group.case[_vertex\|_fragment]`), stage, compiled, reason, instructions, threads, uniforms | the dEQP-GLES2 library 7.1 test (`tests/shaderc71_es2_corpus.rs`, being added) |
| `tools/shaders/deqp_es2_gen_counts_71.tsv` | every program a host dEQP-GLES2 run harvested (the C++-generated shaders that are not in the `.test` files); the pair dEQP linked, no stub | id (sha256 of the program, never the text), stage, compiled, reason, instructions, threads, uniforms | the harvested-programs 7.1 test (`tests/shaderc71_deqp_programs.rs`, being added) |
| `tools/shaders/deqp_repro_counts_71.tsv` | the dEQP-GLES2 shader constants of `tests/deqp_repro_shaders.rs` and `tests/mali_deqp_*/mali_deqp_*.rs` (a lone stage run with a stub partner); counts only, no shader text | case (`<file>.<constant>`), stage, compiled, reason, instructions, threads, uniforms | none yet (a later count comparison) |

Regenerate, from the repository root:

```sh
# es100 (default output tools/v3d/es100_counts_71.tsv)
V3D_SHC=<v3d_shc> tools/v3d/es100_ref71.sh [--out FILE]

# glmark2: the corpus first (needs GLMARK2_SRC, the glmark2 checkout or
# archive directory; its commit goes into the table's header), then the table
tools/hostharness/glmark2/run.sh "$GLMARK2_SRC"   # writes build/glmark2-host/shaders
V3D_SHC=<v3d_shc> GLMARK2_SRC=<glmark2> tools/hostharness/glmark2/ref71.sh \
  build/glmark2-host/shaders tools/shaders/glmark2_counts_71.tsv

# dEQP-GLES2 .test library (--cts: a tree holding data/gles2/shaders, or that
# directory; default $DEQP_GLES2_TEST_DIR, then
# $CONNECTED_DEPS_DIR/VK-GL-CTS-gles2-data, then $VK_GL_CTS)
tools/cts/es2lib-ref71.sh [--shc V3D_SHC] [--cts DIR] [--out FILE] [--jobs N]
#   default --out tools/shaders/deqp_es2_lib_counts_71.tsv

# dEQP-GLES2 harvested programs: harvest first (a whole mustpass run on the
# host against the 4.2 library, see the script's header; its output directory
# is HARVEST_DIR, holding index.tsv, programs/ and `commit`), then the table
tools/cts/deqp-es2-programs.sh [--cts DIR] [--out DIR] [--jobs N] [--chunk N] \
  [--stage all|build|run|extract]
V3D_SHC=<v3d_shc> tools/cts/deqp-es2-programs-ref71.sh HARVEST_DIR [--out FILE] [--jobs N]
#   default --out tools/shaders/deqp_es2_gen_counts_71.tsv

# dEQP-GLES2 in-tree repro shaders (tests/deqp_repro_shaders.rs, tests/mali_deqp_*/mali_deqp_*.rs)
V3D_SHC=<v3d_shc> tools/cts/deqp-repro-ref71.sh [--out FILE]
#   default --out tools/shaders/deqp_repro_counts_71.tsv
```

The scripts read only `V3D_SHC` (not `MESA_V3D_TREE`): point it at the
`v3d_shc` of the Mesa 26.2.1 tree built as above, or take it from
`export $(tools/cts/deps-env.sh --present)` once `deps-env.sh --build V3D_SHC`
has built it. The harvest directory of
the last table is what the gate will call `DEQP_ES2_PROGRAMS` once its test
and `tools/cts/deps.toml` entry land; the script takes it as the
`HARVEST_DIR` argument. Until the glmark2 and dEQP tests land, only
`es100_counts_71.tsv` has a test that reads it.

### What of 7.1 is on main

The tools above, and these (commits `2671baec`, `3762ec20`, `7bd8a8e9`,
`8471ff8b`, `55e3550d`). The 7.1 packet encoders, the 7.1 frame builder and the
register mock are not described here. The `v3d71` gate row of `tools/check.sh`
runs `tools/v3d/check71.sh` (`tools/v3d/check71.d/README.md`).

- **`v3d_shc --device 71`** (`v3d_shc.c`): the 7.1 device flag described under
  H2. `qpu_corpus.py --device 71` runs it over the corpus programs and writes
  `qpu_corpus_71.txt` (the words) and `qpu_counts_71.tsv` (fs/vs/cs counts per
  program); `--device 42` writes `qpu_corpus.txt` and `qpu_counts_42.tsv`.
  `--out <copy>` writes a scratch copy instead. `V3D_SHC` names the binary
  `drm_shim_ref.sh build` made.
- **`tools/v3d/shim71/`**: `clear.clif` and `triangle.clif` are the control lists
  Mesa 26.2.1's v3d driver writes with `V3D_DEBUG=clif` for a clear and for one
  triangle, taken on the drm-shim with `V3D_GPU_ID=71` (`drm_shim_ref.sh run
  <work dir> <case> <out prefix> 71`; `<case>` is what `gl_ref.py` draws).
  `clear.stdout` and `triangle.stdout` hold `gl_ref.py`'s two lines (renderer
  string, `glGetError`). They are what Mesa submits, not a board capture;
  the shim's `SUBMIT_CL` does nothing.
- **`sched71_oracle.sh`, `sched71_oracle.c`, `sched71_oracle.tsv`**: Mesa
  26.2.1's QPU scheduler (`qpu_schedule.c`, `devinfo->ver = 71`) run on 2548
  instruction pairs: per pair the DAG edge, `instruction_latency`,
  `qpu_merge_inst`, whether Mesa put the two in one word and the word distance.
  It is the reference for the 7.1 packer (`docs/notes/v3d71-backend.md`).
  `tools/v3d/sched71_oracle.sh --check <mesa-26.2.1 source tree>` regenerates
  the table and compares it byte for byte (only sources are used, no
  `build-v3d`); without a tree it is `gap: MESA_V3D_TREE` (exit 77). It is
  not a `check71.d` script and no gate row runs it: the gate has no full
  Mesa source tree (`third_party/mesa-26.2.1` has no `compiler/` or
  `util/dag.c`), and a gap would turn the v3d71 row red. The script's
  header documents the pairs, the columns and the Mesa citations.
- **`src/shaderc/online/v3d/`** (the 4.2 modules next to them are unchanged):
  - `isa71.rs`: the 7.1 QPU instruction model (no accumulators or mux, a
    register-file address per operand, the SFU as add operations).
  - `codec71.rs`: decode and encode of 7.1 words, the generation as a
    parameter (`Gen`, `decode_gen`, `encode_any`); Mesa's pack/unpack through
    `qpu_ffi.rs` (which takes the 7.1 device) does the bit work.
  - `listing71.rs`: the disassembler, in the text of Mesa's `v3d_qpu_decode`.
  - `golden71.rs`: the `{ 71, word, text }` rows of Mesa's `qpu_disasm.c`.
  - `roundtrip71.rs`: every word of `qpu_corpus_71.txt` decoded and written
    back bit for bit, the strict refusals, and a random sweep.
- **Tests.** The two test modules are `#[cfg(test)]` in a `gpu-v3d` build, the
  configuration `tools/check.sh` runs for its `scope v3d` rows:

  ```sh
  cargo test -p yakogl-shaderc --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --lib -- v3d::roundtrip71 v3d::golden71
  ```

  15 tests pass on `1673798c`. `listing71.rs` has no test of its own; `golden71`
  and `roundtrip71` print through it.
- **Where the Pi 5 facts are:** `driver/docs/rpi5-v3d71-facts.md` (registers,
  interrupts, clocks, power domains, MMU, each with a file-and-line citation)
  and `docs/notes/pre-study-rpi5.md` (the plan: what can be done before the
  board, what needs it, the open questions U1 to U12).
- **`es100_ref71.sh`** (`V3D_SHC` set): Mesa's 7.1 result for every
  `tools/shaders/es100` source, one row per source (path, stage, compiled and
  Mesa's reason, instructions, threads, uniforms), into `es100_counts_71.tsv`;
  the other stage of each program is a stub the script makes.
  `tests/v3d71_mesa_corpus.rs` pins the program set and, with `V3D_SHC`, reruns
  the script and compares the bytes (`gap: V3D_SHC` without it).
