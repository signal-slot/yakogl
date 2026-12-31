<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): dEQP-GLES2 uniform array refusals, study

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `5bb4c7e8`, `93bca01`, `01a23cd7`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Plan #377 item `study-uniarray` (phase 1, study only: no code, no reference);
section 7 and the settled points of sections 3, 4 and "Open" are the item
`ref-uniarray`'s references.
Tip `38ad30eb`. Companion of `docs/notes/mali-uniform-arrays.md` (float array
at a run-time index, lowered for case 108 and the fp32 forms),
`mali-uniform-index.md` (vec4 array, `LD_PKA`) and `mali-ubo-rows.md` (the
32-row `UboLayout`). Source of the counts: `refusals.tsv` of the four slices
`tools/cts/log/2026-11-15-t6-gles2-S{1..4}-37305608/` (the first refusal per
case; a `_both` case is refused in its vertex shader first, so its fragment
shader's refusal is not counted here). Section M of
`docs/es2-cts-failures.md` (lines 230, 248, 289, 293-305) holds the totals:

| refusal | VS | FS |
|---|---|---|
| `a uniform array is not lowered yet` | 218 Fail + 2 NS | 47 Fail + 2 NS |
| `a uniform read at a run-time index other than ...` | 0 | 2 Fail + 1 NS |

dEQP's generated shaders are C++-made; they are not in the tree. The shapes
below are read from the case names; the exact GLSL of each is to be taken from
the `measure` item's `tools/mali/testdata/deqp_shapes/` pairs, and where this
note says "expected" it is dEQP's documented generator behaviour, not measured.

## 1. Refusal sites

`MaliError::UniformArray` (`mod.rs:130`, text `mod.rs:417`):

- `nir.rs:1004-1012` `uniform_of` (vertex stage and the shared walk): an array
  (`array_len > 1`) is admitted only as `GL_FLOAT_VEC4` with `dwords ==
  4 * array_len`; every other element type, and a float array, refuse here.
  This is the site of almost all the 218 VS refusals.
- `nir_fs.rs:5866-5890` `uniform_extent` (fragment): admits vec4 arrays and
  `GL_FLOAT` arrays (`dwords == n`); anything else refuses (line 5885).
- `nir_fs.rs:5900-5903` `uniform_load` (highp fragment): a float array has no
  highp constant-index form.
- `nir_fs.rs:4875-4878` (`ir::Op::LoadUniform`): a float array's element at a
  **constant** index: "no reference draws it" (case 108 reads at run-time
  indices only).

`MaliError::UniformIndexed` (`mod.rs:134`, text `mod.rs:418-419`), the three
`uniform array read at a run-time index` cases (all `shaders.indexing.
uniform_array.*_dynamic_read_fragment`: vec2, vec3, vec4):

- `nir_fs.rs:4885-4925` the `ir::Op::LoadUniformIdx` arms: mediump takes only a
  float element (`comps == 1`, no vec4 read beside it) or a vec4 element
  (`comps == 4`, first and only read, `f.nubo == 0`) whose index is a raw int
  uniform word (`int_word`, 4905-4906); `MAX_UBO_READS` (`nir_fs.rs:60`) caps
  the reads. vec2 and vec3 elements (`comps` 2, 3) fall to line 4899/4920.
- `nir.rs:1071-1099` `uniform_idx` (highp, vertex): `comps == 1` float or
  `comps == 4` vec4 only; the index an int uniform or (vec4 only) a 32-bit
  `Iadd`.
- `nir_fs.rs:10153-10206` `ubo_load` / `ubo_offset`: the array must start the
  block (`lv.ubo.word(dword) != Some(0)`), `words == 2` (an 8-byte mediump vec4
  element), the index a pushed int.

## 2. Shapes and counts

All counts are the first-refusal cases of the four slices. Total compile
refusals this note takes: VS 218 + FS 47 (+ 4 NS, + 3 for the run-time form).

| shape | cases | refused at |
|---|---|---|
| A. `uniform_api.value.{assigned,initial}.*` over arrays: `basic_array.<T>_{vertex,fragment,both}`, T = float, int, bool, ivec4, bvec4, `*_api_int/float` (bool read with `glUniform*i`/`*f`), `array_in_struct.float_vec4_*`, `nested_structs_arrays`, `multiple_*`, plus the `by_pointer`/`by_value`/`basic_array_assign_{full,partial}`/`get_uniform`/`render` groups | VS 138 assigned + 40 initial = 178; FS 28 + 10 = 38 | `nir.rs:1011`; float-array FS at `nir_fs.rs:4877` |
| B. `uniform_api.info_query.*` (`basic_array`, `array_in_struct`, `multiple_basic_array`, `nested_structs_arrays`, `multiple_nested_structs_arrays`, `unused_uniforms.mat4_mat2`) | VS 22 (10 basic_array + 2 each of the others), FS 6 | same |
| C. `uniform_api.random.{10,15,37,49,51,61,65,66,67,69,70,72,76,77}` | VS 14 | same |
| D. `shaders.indexing.uniform_array.*_static_read_vertex` (float, vec2, vec3), `*_static_loop_read_fragment` (float, vec2, vec3, vec4), `float_static_read_fragment` | VS 3, FS 5 | `nir.rs:1011`; FS float at 4877 |
| E. `shaders.indexing.uniform_array.*_dynamic_read_{vertex,fragment}` (vec2, vec3 VS; vec2, vec3, vec4 FS) | VS 2 + FS 3 as `UniformArray` (+ `UniformIndexed` 3 on FS) | see section 1 |
| F. `shaders.struct.uniform.{array_member,nested_struct_array}_{vertex,fragment}`, `state_query.shader.uniform_value_array` | VS 3, FS 1, VS 1 | `nir.rs:1011` |

Element types across A (per refusing VS/FS case, counted by the case name):
float 30 cases, `float_vec4` (struct member) 24 + 18, int 20, ivec4 20, bool 10
+ 20 (`_api_int`, `_api_float`), bvec4 10 + 20, the group names without a
type 22. **Mat arrays do not occur** in the refused set: only `mat4_mat2`
(info_query, two plain uniforms refused as "unused uniforms", 2 VS) and no
`mat*[N]` case; GLES2 has no mat arrays in uniform_api. Dynamic indexing
exists only in E (`uniform_array` with an int-uniform or loop-counter index).

Not all of A-F is an array defect. A shader with an `int`/`ivec4`/`bool`/`bvec4`
array also needs the integer or boolean uniform words (the `unitype` family,
`mali-int-uniforms.md`) and, for `int`/`bool` values, the `an integer or
boolean value` lowering (`intval`). A lowering for `uniarray` unblocks A-F only
where the element type is float/vec2/vec3/vec4; the int/bool arrays (about
half of A and B) stay refused behind `unitype` and `intval` and must be
re-measured after those. Estimate of what `uniarray` alone unblocks:
float/vec4 element groups of A (about 30 + 24 + 18 + 8 per slice
by case name, roughly 95 of 265), B's float/float_vec4 members (14), C (14 if
their other uniforms are float types), D (8), E (5), F (5) : about 140, the
rest waiting on `unitype`/`intval`.

## 3. UBO 0 layout Mesa 26.2.1 uses

`st_glsl_to_nir.cpp:714-715` runs `nir_lower_uniforms_to_ubo(nir,
PackedDriverUniformStorage, ...)`; with dword packing every `load_uniform` base
is multiplied by 4 (`nir_lower_uniforms_to_ubo.c:67-87`) and becomes
`load_ubo(0, byte_offset)`. The block is the linked default block in
front-end dword order (`select.rs:278` `UboLayout` mirrors it; `uniform_extent`
`nir_fs.rs:5866` gives each uniform's dword extent):

- **Element stride is a whole number of dwords, never packed in pairs**:
  float 1 dword (4 bytes, also for mediump: a 16-bit load at a 4-byte slot,
  `mali-uniform-arrays.md` section "What Mesa does" 2), vec2 2 dwords (8
  bytes), vec3 **3 dwords (12 bytes)** (GLSL packed storage, not the std140
  16), vec4 4 dwords (16 bytes), int/bool 1 dword, ivec4/bvec4 4. A mediump
  vec4 element is 4 dwords in the block (`mali-uniform-index.md`; `uniform_extent`
  reads it as `4 * n`), yet its `LD_PKA.i64` loads 8 bytes: mediump vec4
  elements are fp16 pairs held at a 8-byte stride (`mali-uniform-index.md`
  section 2). **vec3 and vec2 arrays have no reference**; the strides above are
  from the packed-storage rule and must be **pinned on the shim first**.
  **Pinned by `ref-uniarray` (section 7): the strides above hold only for a
  struct member.** A plain `mediump` array (every dEQP array outside a struct
  is `mediump`) is held as **fp16** in UBO 0 and read with 16-bit
  `load_ubo`s, each element rounded up to whole dwords: float 4 bytes (one
  fp16 in a dword), vec2 4 bytes (one fp16 pair), vec3 8 bytes, vec4 8 bytes
  (`deqp_uniarray_*_const_*`: `16` at 0/4/8/12, `32x4` at 0 (range 16),
  `16x3` at 0/8/16/24, `32x4` at 0 and 16 (range 32)), in the VS as in the FS.
  A struct's members stay **fp32**, one dword per component, packed with no
  vec4 alignment (`struct_member`: `s.a` 0, `s.b[0..2]` 4-12, `s.c` 16, range
  20; `struct`: m0 0, m1 4-16, m2 20-28, m3 32-76, range 80, `32x4` loads).
  `mediump int` index uniforms stay 32-bit words.
- A uniform's base is the next free dword; ints and floats before the array
  shift its byte base (`IADD_IMM #base` after the shift;
  `mali-uniform-arrays.md` "What differs", `nir_fs.rs:10190-10210`).
- Struct members and arrays in structs (F, parts of A/B) are flattened by the
  front end into one dword range per leaf; each `uniform_api` struct uniform
  is `name.member[i]` in the block's order. Whether the front end of ours
  (`ir::UniformDecl`) keeps one decl per leaf with `dword_off`, as the code
  at `nir.rs:1004` assumes, is to be read in the measure's output.

## 4. How bifrost loads it

- **Constant index (the bulk: A, B, C, D, F, and the `_static_loop` forms
  once unrolled)**: NIR `load_ubo(0, const)`; `bi_is_pushable_ubo`
  (`bi_opt_push_ubo.c:21-31`: constant offset and UBO handle, `offset & 3 ==
  0`) accepts it and `bi_opt_push_ubo` (`bifrost_compile.c:4447-4448`; pass
  `bi_opt_push_ubo.c:150`) moves the word into a FAU slot: the read is a
  `MOV`/ALU source `uK.wH`, no memory access, and the FAU table carries the
  array's words. This is how femtovg's `frag[14]` (vec4 array) and the 64-row
  arm of `mali-ubo-rows.md` already work (`select.rs:278`,
  `fau.rs:112` `push_ubo`). Our `LoadUniform` path
  (`nir_fs.rs:4875`) already pushes vec4 array elements; **a float, vec2 or
  vec3 array element at a constant index is the missing leaf** (needs one
  `Kind::Uniform` per dword at the layout's `dword_off + i * stride`; the
  vertex stage's `uniform_of` returns a `(decl, extent)` and a lane per
  dword, which is how `nir.rs:1013-1030` handles a plain vec4 already).
  The FAU holds 128 words in total; a bigger array
  (`float_static_loop_read`'s are 4 elements; `uniform_api`'s arrays are 2-5)
  stays under it.
- **Run-time index (E, 6 cases)**: `ishl idx, log2(stride bytes)`, `iadd
  base` if the array is not first, then `LD_PKA.i16/.i32/.i64/.i128` from UBO
  0 (`mali-uniform-arrays.md` section 4-5, `nir_fs.rs:10170-10206`). Not
  constant, so not pushable (`bi_opt_push_ubo.c:23-24`) and UBO 0 must be
  uploaded (`ubo_mask` bit 0, `frame.rs:485`). The int index word is pushed.
  A vec3 element is three 32-bit loads (stride 12 is not a power of two: Mesa
  emits `imul idx, 12` or `idx * 3 << 2`, an `IMUL`/`IADD` form, **pin on the
  shim**); a vec2 element is one `LD_PKA.i64` (stride 8, the same as a
  mediump vec4's, a different decl but the same load); dEQP's index (a
  `uniform int` or a counter of a loop that Mesa unrolls) decides whether the
  read stays a `load_ubo` at all.
  **Pinned (section 7), and both inferences above are wrong for dEQP's
  mediump arrays:** the stride is a power of two in every case (fp16
  storage, section 3), so there is no `IMUL`: each read is `LSHIFT_OR.i32
  idx, 2` (vec2) or `3` (vec3, vec4), the shift count a byte lane (`.b22`,
  `.b33`) of one `MOV.i32 r0, 0x3020100` at the program's start, then `IADD_IMM #0x10` (the array follows the
  four index ints), then `LD_PKA.i32` (vec2), `LD_PKA.i48` (vec3) or
  `LD_PKA.i64` (vec4), the same in the VS and the FS (`dyn_*`). A vec2 element
  is an `.i32`, not an `.i64`.

## 5. Plan for `lower-uniarray` (one session)

Order matters: lower after `intval` and `unitype` land (they share `nir.rs:1011`
and the int words), or limit the item to the float/vec element groups and say
so in the commit.

1. **Constant index first (about 80 % of the cases).** Replace the `array_len
   > 1` branch of `nir.rs:1004-1012` and `nir_fs.rs:5866-5890` by an
   `(element type, stride dwords, count)` table: float 1/1, vec2 2, vec3 3,
   vec4 4 (existing); int/bool 1 (admitted with unitype). (These are the fp32
   struct-member strides; a plain mediump array is fp16, see section 7.) Drop the refusals at
   `nir_fs.rs:4875-4878` and `5900-5903` for a constant index, emitting the
   lanes as FAU pushes at `dword_off + i * stride` (as `uniform_lane`). Byte
   test against the references of `ref-uniarray` for float, vec2, vec3, vec4
   in the VS and the FS.
2. **`UboLayout` rows (`select.rs:278`, `MAX_UBO_ROWS = 32` at 301)**: an
   array past 32 rows already refuses (`mali-ubo-rows.md`); `uniform_api`'s
   arrays are far below, no change expected.
3. **Run-time index for vec2/vec3 (E).** Extend `shape` at `nir_fs.rs:4905`
   and `nir.rs:1090` to `comps` 2 and 3, `ubo_load`'s `words != 2` check to
   accept the `LD_PKA` width of the element and the vec3 stride; `ir::Op::
   LoadUniformIdx` already carries `comps`. These are 6 cases: do them last,
   and only if the vec2 reference shows the vec4 shape's `.i64` form.
4. **Frame upload** (`src/mali/frame.rs`, `backend.rs` `uniform_words`) is
   plan #373's; check that glUniform1fv/2fv/3fv/4fv of a consecutive array
   lands as consecutive dwords (`mali-uniform-arrays.md` "The upload"). No
   change expected, but the `uniform_api.value` cases render with arrays set
   by `glUniform*v` of count < array_len (`assign_partial`): the untouched tail
   must stay zero.
5. Test `tests/mali_deqp_e/mali_deqp_uniarray.rs`: byte-compare each reference below with
   the online compiler (feature set `host-test,gpu-mali,shaderc-online,
   no-shader-table`); add the new shapes' rows to `tools/mali/testdata/
   cases.txt` and verdicts to `tools/mali/corpus-verdicts.txt`; if a glmark2
   verdict moves (the glmark2 vec4 arrays do not), move
   `tests/fixtures/mali_glmark2_verdicts.txt` in the same commit.

## 6. References to make (`ref-uniarray`, `tools/mali/testdata/deqp_uniarray_*`)

Each pair via the `pan_shc`/drm-shim method of `tools/mali/testdata/gm2_*`,
with `--uniform-values` where `gl_ref.py` sets the uniforms, from the
`measure` item's representative pair of each shape:

1. `deqp_uniarray_float_const` : `uniform float u[4]` read at constants 0..3,
   VS and FS, highp and mediump (the FS/VS split: four references).
2. `deqp_uniarray_vec2_const`, `deqp_uniarray_vec3_const`: same for vec2 and
   vec3 (the vec3 stride pins the packed block).
3. `deqp_uniarray_vec4_const`: vec4 array at constants in the VS and highp FS
   (the mediump FS exists: femtovg).
4. `deqp_uniarray_struct`: `struct { float a[2]; vec4 b[2]; }` (F,
   `array_in_struct.float_vec4`), pins the flattened offsets.
5. `deqp_uniarray_loop`: `static_loop_read` (a `for (i<3) sum += u[i]` Mesa
   unrolls to constants, or keeps; decides whether this is shape 1 again).
6. `deqp_uniarray_dyn_vec2`, `deqp_uniarray_dyn_vec3`,
   `deqp_uniarray_dyn_vec4_vs`: dynamic read at an int uniform, VS and FS.
7. If `unitype`/`intval` references contain `int u[N]`/`bvec4 u[N]` they are
   theirs; add only the array part here (`deqp_uniarray_int_const`).

## 7. References (`ref-uniarray`, made 2026-11-16)

Each reference is `tools/mali/testdata/deqp_uniarray_<name>.{vert,frag,
expect.json}`; the shader files are dEQP's text (Khronos, Apache-2.0: each
has a `.license` sidecar naming the case and the source). Every
`expect.json` was made with the method of `gm2_*`
(`README-pan_shc.md`, "The shim driver"), with `--uniform-values`. gl_ref.py
gives the `int` index uniforms of `dyn_*` their values; an array
declarator's location lookup is -1, so an array's words stay 0. It refuses
a struct uniform, so `struct` and `struct_member_*` are drawn without the
flag:

```sh
tools/mali/drm_shim_ref.sh run <shim> tools/mali/testdata/deqp_uniarray_<name>.vert \
    tools/mali/testdata/deqp_uniarray_<name>.frag <out>/deqp_uniarray_<name> --uniform-values
python3 -I tools/mali/pan_ref_diff.py extract <out>/deqp_uniarray_<name>.trace --draw --attributes \
    > tools/mali/testdata/deqp_uniarray_<name>.expect.json
```

`<shim>` is Mesa 26.2.1 built with `drm_shim_ref.sh build`'s meson options
and installed into `<shim>/inst`. It was configured from the tree that
`build_pan_shc.sh` extracted from the 26.2.1 tarball, which carries only
`mesa-pan_shc.patch` (one `subdir('pan_shc')` line in
`src/panfrost/meson.build`, no compiler or driver code). The shim's bytes were
checked first: `gm2_arithconst_1` made again this way is byte-identical to
the committed `gm2_arithconst_1.expect.json`. All 23 references were made a
second time and came out identical. `deqp_ref.sh` (the `ref-tool` item) was not
on the tip, and the tip had no `deqp_shapes/` pairs.

Sources. "rebuilt" means the text was re-made from VK-GL-CTS `5bb4c7e8`
(main, 2026-11-16), substituting the template the way `StringTemplate` does:

- **IDX**: `modules/gles2/functional/es2fShaderIndexingTests.cpp:410-521`
  (`createUniformArrayCase`, `PRECISION` mediump at :493, `ARRAY_LEN` 4), with
  the case list at :1180-1202.
- **STR**: `modules/gles2/functional/es2fShaderStructTests.cpp:163-209`
  (`createStructCase`, the default VS/FS and the specialisation), with
  `array_member` at :1346-1373 and `LineStream` (`glsShaderRenderCase.hpp:71-79`,
  one `\n` per line).
- **QPA**: verbatim from the `measure` item's
  `tools/mali/testdata/deqp_shapes/<pair>` at its commit `3b926d42`, which was
  not yet on the tip. That text is the .qpa of a dEQP run (VK-GL-CTS `93bca01`).
  `uniform_api`'s values come from a seeded random generator, so they are taken
  from the log rather than rebuilt.

| reference | dEQP-GLES2.functional. case | source | today's first refusal (37305608) | what it pins for `lower-uniarray` |
|---|---|---|---|---|
| `float_const_vs`, `float_const_fs` | `shaders.indexing.uniform_array.float_static_read_{vertex,fragment}` | IDX, rebuilt | `a uniform array` (both) | fp16 element, 4-byte stride: four 16-bit FAU halves (`u2.w0.h00` ...), `FADD.v2f16`; FS 9, VS varying 23 instructions |
| `vec2_const_vs`, `vec2_const_fs` | `vec2_static_read_*` | IDX, rebuilt | VS `a uniform array`; FS `a mediump fragment shader uniform other than ...` | one fp16 pair per element, one 32-bit FAU word each |
| `vec3_const_vs`, `vec3_const_fs` | `vec3_static_read_*` | IDX, rebuilt | VS `a uniform array`; FS `a mediump fragment shader uniform ...` | 8-byte stride: an xy word and a z half per element; the FS's colour w is the promoted fp16 pair `0x3c003c00` (FAU word 12) |
| `vec4_const_vs`, `vec4_const_fs` | `vec4_static_read_*` | IDX, rebuilt | VS `a vertex shader uniform that is not highp`; FS `a fragment shader operand of a form ... (a uniform first)` | two fp16 pairs per element, 8-byte stride; FS `ATEST` takes alpha from `r1.h1` |
| `loop_{float,vec2,vec3,vec4}_fs`, `loop_float_vs` | `{float,vec2,vec3,vec4}_static_loop_read_fragment`, `float_static_loop_read_vertex` | IDX, rebuilt | FS float, vec4 `a uniform read at a run-time index other than ...`; vec2, vec3 `a uniform array`; VS `a loop in a vertex shader` | Mesa unrolls the loop: each is **byte-identical** to its `*_const_*` (`pan_ref_diff.py diff-ref`: 0 differ, the FAU words too) |
| `dyn_vec2_vs`, `dyn_vec2_fs`, `dyn_vec3_vs`, `dyn_vec3_fs`, `dyn_vec4_vs`, `dyn_vec4_fs` | `{vec2,vec3,vec4}_dynamic_read_{vertex,fragment}` | IDX, rebuilt | vec2, vec3 `a uniform array`; `vec4_dynamic_read_vertex` `a vertex shader uniform that is not highp`; `vec4_dynamic_read_fragment` `a uniform read at a run-time index other than ...` (read four times, the array not first in the block); dEQP reports all six as NotSupported | the index ints at dwords 0-3 (one `32x4` push), the array at byte 16: `LSHIFT_OR` by 2 or 3, `IADD_IMM #0x10`, `LD_PKA.i32` / `.i48` / `.i64` (section 4) |
| `struct_member_vs`, `struct_member_fs` | `shaders.struct.uniform.array_member_{vertex,fragment}` | STR, rebuilt | `a uniform array` (both) | fp32 struct leaves `s.a`, `s.b[3]`, `s.c` at dwords 0, 1-3, 4; `s.c` is `S32_TO_F32` of an int word (`intval`/`unitype`) |
| `struct` | `uniform_api.value.assigned.basic_array_assign_full.array_in_struct.float_vec4_both` | QPA (`uniarray_array_in_struct`) | VS `a uniform array` | the flattened fp32 struct `m0, m1, m2[3], m3[3]` = 20 dwords, `32x4` loads at 0-64, read in both stages; the compare functions (`abs`, `?:`) are other families' |
| `api_float` | `uniform_api.value.assigned.basic_array_assign_full.basic_array.float_both` | QPA (`uniarray_float_array`) | VS `a uniform array` | the bulk shape A: `mediump float u_var[3]`, fp16 at 0/4/8 in both stages; also needs the `compare_float` arithmetic |

Dropped from section 6:

- **highp arrays** (1, 3): no refused dEQP case declares one. Every
  `uniform_api` collection and `random` type is mediump unless it is a bool
  (`es2fUniformApiTests.cpp:215-216, 348, 356, 366-367`), and `indexing` uses
  mediump (:493). A highp array would be a reduction, not a dEQP shape, so
  there is no highp reference.
- **`deqp_uniarray_int_const`** (7): the int and bool arrays are `uniform_api`
  shapes whose text is the .qpa's (`deqp_shapes/uniarray_{int,bool}_array`).
  They need the int words and values first (`unitype`, `intval`), so they are
  left to those references.

Added beyond section 6: `dyn_vec4_fs` (the third `UniformIndexed` case of
section 1), `struct_member` (F, whose text can be rebuilt) and `api_float`
(A's float group).

For `lower-uniarray`, this changes section 5 step 1. The `(element type,
stride)` table is **fp16 for a plain mediump array**: float 1 dword, vec2 1,
vec3 2, vec4 2, read as 16-bit halves. A struct member's array is fp32 at
1/2/3/4 dwords. The `UboLayout` of both, and the frame's upload of a mediump
array as fp16 (`src/mali/`, plan #373), must follow the same rule. In step 3,
`ubo_load`'s 8-byte element (`words == 2`) becomes a 4-byte `.i32` (vec2), a
6-byte `.i48` at an 8-byte stride (vec3) and the 8-byte `.i64` (vec4). Each
index is shifted, and the array is not first in the block (`#0x10`).

## 8. Lowering (`lower-uniarray` spike, on `af043255`)

Byte-equal (`tests/mali_deqp_e/mali_deqp_uniarray.rs`, `assert_matches`: the
references are drawn with `--uniform-values`, section 7): `float_const_{vs,fs}`,
`vec2_const_{vs,fs}`, `vec3_const_{vs,fs}`, `vec4_const_{vs,fs}`,
`loop_{float,vec2,vec3,vec4}_fs`, `dyn_vec{2,3,4}_fs` (15 of 23).

- **One element rule.** `nir::array_element` gives a float, vec2, vec3 or
  vec4 array's element as (front-end stride, components): (1, 1), (2, 2),
  (4, 3), (4, 4); the front end pads a vec3 to 4 dwords (reflect.rs
  `type_layout`), Mesa's block does not. `nir::uniform_of` (and with it
  `nir_fs::uniform_extent`) admits every such array; `nir::element_load` is
  the element's load (its first dword, its components) for the vertex walk,
  the highp fragment walk (`uniform_load`) and the mediump walk's
  `uniform_load` bookkeeping. Int, bool and matrix arrays still refuse
  `UniformArray`.
- **Layout.** `UboLayout::push_uniform` lays an array whose element does not
  follow the last one's word as one row an element, each split (each word its
  own load): an fp16 array (any of the four) and an fp32 vec3 array (a struct
  member's). An fp32 float, vec2 or vec4 array stays one split row, as
  before (the same words, and `MAX_UBO_ROWS` is not spent). `fs16` admits
  vec2 and vec3 arrays (one fp16 row an element at the front-end stride),
  and a struct member's array as fp32 rows. So a mediump array is fp16 at a
  word (float, vec2) or two (vec3, vec4) an element in the vertex shader as
  in the fragment shader, as section 7 pinned.
- **Vertex shader.** `nir::fp16_uniform` takes a mediump float, vec2, vec3
  or vec4 array; the walk loads each 32-bit word of an fp16 element as its
  own 16-bit uniform node of at most two lanes (Mesa splits the element's
  load a word a piece), so the existing fp16 pair forms (`vs_pair16`'s
  `.h01` of a node's lanes 0 and 1) cover a vec4's zw. `fadd(a, 0.0)` over
  every lane is `a` in the fp16 paths (`vs_identity16`; GLSL IR already
  folds `res = vec4(0.0); res += u[0]`). A varying stored as `vec4(res,
  0.0, 1.0)` where `res` is an fp16 sum of fp16 uniforms alone keeps its
  constant lanes, flat (`uniform_sum16`, `kept_uniform`): the `f2f32` of
  the mediump constructor hides them from the link, which then promotes
  the whole slot to flat (`.v4.src_flat32`, `IADD_IMM.i32 r4, 0x0, #0x0`).
- **Fragment shader.** The constant-index refusal of a float array is
  gone. `prod(Op, AddA)` (the running sum first) is admitted, and a sum of
  fp16 uniform lanes beside 0.0 is a `U16_TO_U32` word (`uniform_sum`).
  A `LoadUniformIdx` whose index the walk folded to a constant (an unrolled
  loop's counter) is the constant-index read, clamped as the IR clamps it.
  An unrolled loop's nodes keep their pass (`Fs::pass`), which `Fs::key`
  adds to the loop's shared key: pass after pass, as Mesa's unrolled body
  (`loop_vec4_fs`: each pass's xy and zw `FADD.v2f16` before the next's).
- **Run-time index, fragment shader.** A vec2, vec3 or vec4 array read more
  than once (every read of one element width) takes case108's float path:
  per read `LSHIFT_OR` by 2 (float, vec2) or 3 (vec3, vec4), `IADD_IMM`
  of the base, the load sunk to its first reader, now `LD_PKA.i32`, `.i48`
  (`Op::LdPka { words: 2, half: true }`, pack.rs `LdPkaI48`) or `.i64`.
  `Leaf::UboWord(k, h)` is word `h` of read `k`; a vec3's z is a lane
  alone (`.h00`) and its word with a constant `MKVEC.v2i16`.
  `prod(Ubo, AddB)` is admitted. The single vec4 read at the block's start
  (uniidx_i) keeps its own path.

Left: `dyn_vec{2,3,4}_vs` (the vertex walk has no fp16 `LD_PKA` read; its
indexed lanes would also need the flat link rule of `kept_uniform`),
`loop_float_vs` (a vertex loop, `lower-loops-1`), `struct_member_{vs,fs}`
(the int member `s.c` as a value, `intval`), `struct` and `api_float`
(`compare_float`'s `abs` and `?:`, Mesa's FMAX of the abs values and one
FCMP; `constop`).

## 9. What landed (lower-constop, at 3497799a)

Section 8's spike is on the tip as `74dabf88`. Before this item, 15 of 23
references were byte-equal and 8 were ignored. This item adds one.

- **`loop_float_vs`, byte-equal and un-ignored.** Plan #367's
  lower-int-loops unrolls the vertex loop (`VsLoop::Unroll`). The
  counter then reaches `u_arr[i]`'s `LoadUniformIdx` as a constant, and
  `nir::uniform_idx` refused that, because it takes only an int
  uniform's index. The vertex walk (`nir.rs`, before its `match *op`) now
  does what the fragment walk does (`nir_fs.rs`, `walk_nodes`). A
  `LoadUniformIdx` whose index lane is a `Val::Const` becomes the
  constant-index `LoadUniform` at `base_dw + k * stride_dw`, with `k`
  clamped to the array as the IR reads it. That is Mesa's unrolling,
  which makes the deref constant before `nir_lower_uniforms_to_ubo`. The
  bytes equal `float_const_vs`'s, as the references are equal (section 7).
  `cases.txt` gains its row: pan_shc's fp32 array sum differs (`mediump`).

Left (pins unchanged):

| Test | Stops at | What it needs |
|---|---|---|
| `dyn_vec2_vs`, `dyn_vec3_vs` | `UniformIndexed` (`nir::uniform_idx`: float and vec4 shapes only) | a vertex fp16 element read at a run-time index: `LSHIFT_OR.i32` by the byte constant `0x3020100`'s `.b22` (2 or 3), `IADD_IMM #0x10`, `LD_PKA.i32`/`.i48`, the `FADD.v2f16` sums, then per lane `F16_TO_F32` and `FMA.f32 r, r, 0x0, r`, and the varying made flat (`src_flat32`, section 8's `kept_uniform` rule) |
| `dyn_vec4_vs` | `UniformPrecision` (unitype) | the same with `LD_PKA.i64` |
| `struct_member_vs`, `struct_member_fs` | `UniformType` / `FsUniform` | the int member `s.c` as a value (intval) |
| `struct`, `api_float` | `ColourForm` / `FsUniform` | `compare_float`'s `abs` and `?:` (Mesa's `FMAX` of the abs values and one `FCMP`) |

No glmark2 verdict moves (`mali_glmark2_corpus`, fixture byte-identical).
`tests/mali_deqp_e/mali_deqp_unitype.rs`'s `vsmat3_light` still stops at the mediump
mat3-array uniform rule (`a vertex shader uniform that is not highp`),
which is unitype's, so its pin stays.

## 10. What landed (spike-uniarray-rest2, at 87388100)

At the start, 7 of 24 references were ignored. This item makes four
byte-equal and un-ignores them: `dyn_vec2_vs`, `dyn_vec3_vs`, `dyn_vec4_vs`
and `struct_member_vs`. Their pins are gone.

- **A vertex fp16 element at a run-time index** (`nir::uniform_idx16`). A
  `LoadUniformIdx` of a mediump vec2, vec3 or vec4 array (`fp16_uniform`)
  at an int uniform's index becomes a 16-bit `Kind::UniformIdx` node. Its
  lanes are the element's, two to a register, and each lane gets its own
  `f2f32` as a constant index's element does. The node is a load of
  16-bit words like the fp16 vertex look-up (`nir::vs_is_word16`, which
  `vs_vec16` and `vs_tex16_word` now ask), so a pair of its lanes is a
  register read whole (`FADD.v2f16 r1, r4^, r2^`) and a vec3's z is a lane
  alone (`r5^.h00`). `vs_is_uniform16` and `uniform_sum16` take it as an
  fp16 uniform's lane, so `vs_alu16u` makes Mesa's `FADD.v2f16` sums.
  `select.rs` `idx16_offset` emits `LSHIFT_OR.i32` by 2 (vec2) or 3 (vec3,
  vec4) and the `IADD_IMM.i32` of the base. `idx16_fetch` emits
  `LD_PKA.i32`, `.i48` or `.i64`, sunk to the first reader like the vec4
  path's `pending` load. `UboLayout::vs` lays the array as fp16 rows, as at
  a constant index (section 8).
- **The mediump int index.** The four `ui_*` ints are mediump. Mesa keeps an
  int 32-bit (`caps->int16` is false), so an int read only as such an index
  (`nir::index16_only`) passes the vertex precision rule (mod.rs).
- **The flat varying.** The sums' lanes read no attribute. Mesa's link makes
  them flat with the constants `vec4(res, 0.0, 1.0)` keeps
  (`.v4.src_flat32`, `IADD_IMM.i32 r4, 0x0, #0x0`). `nir::widened_sum16`
  counts such a lane as flat beside the `kept_flat` constants, where it
  counted as interpolated and met the "computed from no attribute" refusal.
- **`struct_member_vs`.** The int member `s.c` read only through `float(s.c)`
  (`nir::int_float_only`) is no longer `UniformType`: `S32_TO_F32 r2,
  u7.w0` of its pushed word.

No glmark2 verdict moves (`mali_glmark2_corpus` on a PowerVR
`tools/hostharness/glmark2/run.sh` corpus of 69 shaders;
`MALI_GLMARK2_WRITE=1` leaves the fixture byte-identical).
`tests/mali_deqp_e/mali_deqp_unif2.rs` `arr_struct_array` moved its pin to the
vertex precision rule (`docs/notes/mali-deqp-unitype.md`, last section).

Left (pins unchanged):

| Test | Stops at | What it needs |
|---|---|---|
| `struct_member_fs` | `FsUniform` | the mediump fragment walk's leaf for the int member converted, `S32_TO_F32 r0, u3.w1` then `FADD.f32 r0.h0, r0^, 0x0.neg`, paired by `MKVEC.v2i16` with the narrowed fp32 member `b[1]` (`FADD.f32 r1.h0, u3.w0, 0x0.neg`); the other two members `V2F32_TO_V2F16 r0, u2.w0, u2.w1` |
| `struct`, `api_float` | `ColourForm` / `FsUniform` | `compare_float`'s `abs` and `?:` (Mesa's `FMAX` of the abs values and one `FCMP`), constop's fragment compare tree |

## 11. What landed (lower-uniform-rest3)

spike-uniform-rest3's patch (nir.rs `array_element` for int and bool
arrays, `vs_b2f_and`, the `bvec2 ==` reduction; nir_fs.rs `vectorise`'s
`MKVEC.v2i16` of two uniforms' halves; select.rs) was already at the
integration tip 7f72cb46, with its pin moves, so this item adds none of it.
It lowers the two `value.initial` vertex references of
`tests/mali_deqp_e/mali_deqp_vsuarr.rs` that compiled with other words than Mesa's,
both now byte-equal and un-ignored:

- **`init_int`** (`mediump int u_var[3]`, each `== 0`). The FAU slots
  were right: `fau.rs` `push_ubo` pushes the words in ascending order, so
  `u_var[0]` is FAU 11 in ours and Mesa's. What differed was the order of
  the first `umax`: Mesa's is `umax(u_var[1], u_var[0])` (`MOV.i32 r0,
  u5.w1`, then `CSEL.u32.gt r0, u6.w0, r0^, u6.w0, r0^`). nir.rs
  `vs_zero_and` now puts the word of the later load first when both
  operands are words of two different loads. Lanes of one load (an ivec's
  x and y, deqp_vs16ref_uapi_ivec3) keep x first.
- **`init_bool`** (`bool u_var[3]`, each `== false`). Mesa ORs the
  elements and negates once: `iand(inot(a), inot(b))` is `inot(ior(a, b))`,
  whose `b2f` is `bcsel(ior, 0.0, 1.0)`: `MOV.i32 r0, u5.w1`,
  `LSHIFT_OR.i32 r0, u6.w0, 0x0.b00, r0^`, `LSHIFT_OR.i32 r0, r0^,
  0x0.b00, u6.w1`, `CSEL.u32.eq r0, r0^, 0x0, 0x3F800000, 0x0`. nir.rs
  `vs_b2f_and` builds it when both booleans of the product are negated:
  two words go later first, and a computed value goes before a word. The
  product it returns reads as negated again, so the chain goes on.

No other byte-compare moved: every `tests/mali_deqp_*.rs` and
`mali_glmark2_corpus` pass, and the glmark2 fixture is unchanged.
`init_bvec4`, `init_ivec4` and `init_multi` still stopped at `Arith`
there (since lifted by plan #387's VA1, see below), and
`init_mat4`, `init_struct_mat` and `init_nested_mat` at `UniformArray`
(pins unchanged).

**Later: `init_bvec4`, `init_ivec4`, `init_multi` (plan #387 VA1,
00ec223e).** All three are byte-equal and un-ignored in
`tests/mali_deqp_e/mali_deqp_vsuarr.rs`. The shape is a vector `==` against zero over
every element of an int or bool vector array. nir.rs `vs_reduce` cuts it
from the last lane first, as Mesa's lower_reduction does: one `umax` chain
and one `ieq(…, 0)` for ints, one `ior` chain negated once for bools.
nir.rs `vs_mask_tree` joins the products of the compare results in the
order of Mesa's select nest. `docs/notes/mali-vsuarr-lowering.md` section 6
has the details. spike-vsuarr-rest2's narrower patch for the same cases
was not needed. `deqp_vsuniarr2_ivec3_part`'s vertex shader compiles; it is
pinned in `DIFFERS` because its fragment shader still differs. `struct` and `api_float` of this family are as
section 10 left them.

## 12. What landed (lower-uniarray-rest)

spike-uniarray-rest measured 'a uniform array' as the first refusal of 53
cases at c04d3fde: array_in_struct 30, mat_array 21 and bool_array 2. Its
patch admitted matrix arrays and added an `fmax` tree rule. Plan #387's
mali-train-3b step VA2 (`docs/notes/mali-vsuarr-lowering.md` section 7)
already landed the plain mediump matrix arrays (`init_mat4`, `mat4`,
`mat3_part`, `unif2 arr_mat_array`), so this item adds what was still
missing: the struct-member matrices (VA3) and the tree of a statement chain
whose factors are products of different sizes. HOST-ONLY: the bytes were
compared with the Mesa 26.2.1 drm-shim references. No board ran them.

- **A struct's mediump matrix member** (`nir.rs` `member16`), an array or
  not. Mesa's block holds it as fp32 words (lower_precision keeps a
  struct's members fp32), and the mediump compares that read it narrow it.
  Each aligned pair of a column is one `V2F32_TO_V2F16` (`MOV.i32 r0,
  u6.w0`, `V2F32_TO_V2F16 r0, u5.w1, r0^`). The walk makes the narrowing
  at the load and widens each lane with its own `f2f32` (left to `dce`),
  the same way it handles an fp16 uniform. `vs_is_uniform16` and
  `vs_vectorize16` take the narrowed pair as an fp16 uniform's word, which
  gives `FADD_IMM.v2f16 r0, r0^, #pair`. `move_members16` puts a column's
  narrowings together right before their first reader, where
  lower_precision's one `f2fmp` of the column stands. The member's
  precision comes from the interface (`mod.rs` `member_precision`, which
  also reads nested struct bodies and arrays of structs:
  `u_var.m1.ms2[0].mss0`). The vertex precision rule accepts such a matrix
  member, and so does the link's probe of the vertex constants
  (`lowered_vs_constants`). Without that, the varying stays interpolated
  where Mesa loads it `.src_flat32`.
- **The tree** (`mali/andtree.rs`, `nir.rs` `vs_model_tree`). A statement
  chain `v *= compare_mat4(..); v *= compare_mat2(..)` is not the join of
  each product's own tree. Mesa takes the first product apart:
  `FMAX(FMAX(FMAX(m0, m1), c3), FMAX(c2, FMAX(c0, c1)))` (`unused_mat2`). In
  a chain of eight (`struct_mat`) the later mat4s keep their own tree. That
  follows from the order of `nir_algebraic_impl`'s worklist (last
  instruction first, a replacement's users visited again at the end, its
  new instructions only in the next run) and the rules nir_opt_algebraic.py
  has for these products (:161, :292, :926, :980, :1163, :1679, :1695,
  :2486). `andtree.rs` models exactly that on the GLSL front end's program
  (each function's calls before the product of their results). The model
  gives the tree and the order its `fmax`es stand among the compares, and
  `vs_model_tree` builds the joins in that order, each one after the one
  before it. The model was checked by hand against the trees of
  `init_mat4`, `vsuniarr_mat4`, `unused_mat2`, `struct_mat` and
  `nested_mat`. The walk records each expression product of fp16 compares
  (`ExprProd`, `vs_note_expr`) so that the statement chain can take it
  apart. A statement chain of fp16 compares with a product among its
  factors uses the model. Any other chain keeps `vs_mask_tree`.
- **Kept refused:** a mediump non-matrix float member read beside a
  narrowed matrix member stays fp32 in this walk, where Mesa narrows it
  lane by lane (`FADD.f32 r.h0`, `MKVEC.v2i16`). Such a shader is refused
  with this text (`Nir::members16`) rather than compiled to other words.
  That covers `vsuniarr2 struct_mat4_arr` (`float m0`) and
  `struct_vec3_mat2` (`vec3 m0[1]`). Lowered since section 14: the
  pairing follows the load pieces, and `members16` refuses nothing now.

Byte-equal now and un-ignored: `vsuarr init_struct_mat` and
`init_nested_mat`, and `vsuniarr struct_mat`, `nested_mat` and
`unused_mat2`. These references were drawn with their struct members set,
so the tests compare with those values (`differences_members`). Still
ignored in `tests/mali_deqp_e/mali_deqp_vsuniarr2.rs`: `struct_mat4_arr` and
`struct_vec3_mat2` (this text, the rule above); `struct_nested` (moved to
"an integer or boolean value": `compare_bool` and `compare_ivec3` beside
float compares in one chain); `mat2_struct`, `mat4_mixed` and `bvec3_part`
(int and bool compares in a float chain, unchanged); `ivec3_part` (its
fragment shader). No glmark2 verdict moves (`mali_glmark2_corpus` on the
69-shader corpus; `MALI_GLMARK2_WRITE=1` leaves the fixture
byte-identical), and no `tools/mali/corpus-verdicts.sh` verdict moves.

Left: a mediump float or vector member narrowed lane by lane (the
`members16` rule), and a mixed chain of float, int and bool compares under
the model (`mat4_mixed`: the int and bool conditions join the `iand` tree
as 32-bit booleans; the model would need `ieq`/`inot`/`umax` leaves).

## 13. `runtime_index` (lower-uniarr-dynidx, from spike-res5)

The uniarray shape `runtime_index` is 9 cases at 14e7a742, all
NotSupported on the board. It has two sub-shapes.

- **A, 1 case:** `shaders.indexing.uniform_array.float_dynamic_read_vertex`.
  It is lowered. The vertex walk's `uniform_idx16` (nir.rs) takes a mediump
  `float` array's element as well as the vec2, vec3 and vec4 forms. The
  block holds a float element as one fp16 half in a word of its own, the
  same stride as a vec2's. So the offset is the vec2 form's: `LSHIFT_OR.i32`
  by 2, then `IADD_IMM.i32` of the array's byte offset. The load
  (select.rs `idx16_fetch`) is `LD_PKA.i16`, not `.i32`, and it is sunk to
  the element's first reader as before.
  - Reference: `tools/mali/testdata/deqp_res_runtime_index_float_dyn_vs`,
    made by `tools/mali/deqp_ref.sh` (the default, shim, instrument). The
    pair is the vec2 case's text with the float type, as
    `createUniformArrayCase` writes it (`float(0.0)`,
    `vec4(res, 0.0, 0.0, 1.0)`).
  - `gl_ref.py` sets no array element (`u_arr[4]` at location -1), so the
    array's words are 0 in the draw. The int indices are set (16, 32, 48,
    64).
  - Test: `tests/mali_deqp_e/mali_deqp_uniarr_dyn.rs` `float_dyn_vs` is byte-equal.
    Both halves of the patch are needed: without the `.i16`, `vs.varying`
    differs in its words (35 against 35).
  - No glmark2 verdict moves (`mali_glmark2_corpus` passes unchanged).
- **B, 8 cases:** `{float,vec2,vec3,vec4}_dynamic_loop_read_{fragment,vertex}`,
  `for (int i = 0; i < ui_four; i++) res += u_arr[i];`. This is still
  refused with `a uniform read at a run-time index other than ...` (the
  pins in `tests/mali_deqp_nir/mali_deqp_loops2.rs` `fs_idx_uni_float` and
  `fs_idx_uni_vec4`, and in `tests/mali_deqp_c/mali_deqp_idxloc.rs`
  `deqp_idxloc_fs_uni_vec3`, are unchanged). The loop's bound is a uniform,
  so the walk keeps it. Mesa unrolls it partially:
  `find_array_access_via_induction` takes `u_arr[i]`'s deref as a guess of
  4 trips, the same as a local array's (`read_trips`, the
  `deqp_loops2_fs_idx_tmp_float_dldl` ladder of `ICMP_OR.s32.lt` against
  `ui_four`). The fragment reference `deqp_loops2_fs_idx_uni_float` is 30
  words.
  - What it needs: `array_trips` (nir_fs.rs) must also take a
    `LoadUniformIdx` indexed by the counter, not only the local-array
    ladder. Each guarded pass must read its element at the folded counter
    (a constant-index read). The pass past the end must read element 4,
    which is a UBO word past the array, not the local array's undefined
    NaN, so `past_end_lanes` needs a uniform form. The vertex side needs the
    same in the VS kept-loop path (nir.rs).
  - References: `deqp_res_runtime_index_vec2_dyn_fs` (FS vec2),
    `deqp_res_runtime_index_{vec2,vec3,vec4}_dyn_vs` and
    `deqp_res_runtime_index_float_loopdyn_vs` (the four VS pairs).
  - This was left as too large for this item (see the handoff of
    lower-uniarr-dynidx). The fragment float case is lowered in section
    15, the other seven in section 17.

## 14. Mediump struct members paired by load pieces (lower-vsuniarr2-struct)

spike-vsuniarr2-struct found the rule; this item lands it. HOST-ONLY: the
bytes were compared with the Mesa 26.2.1 drm-shim references. No board ran
them.

- **The rule.** Mesa does not narrow a mediump struct member's fp32 words
  (`V2F32_TO_V2F16`) by column. It pairs them by the load pieces that the
  block's alignment cuts (select.rs `UboLayout::load_of`) and the
  vectorizer then joins (`UboLayout::join_loads`). Each joined load is cut
  into pairs from its first word. A column or a vec3 that starts at an odd
  block word therefore pairs across columns. In `struct_mat4_arr`,
  `m1[1]` is words 17-32: word 17 alone, then 18-19, then 20-21 (columns 0
  and 1), and so on, with word 32 alone. A word with no partner is
  `FADD.f32 r.h0, u.w, 0x0.neg`, and `MKVEC.v2i16` rebuilds each column's
  lane pairs (`MKVEC.v2i16 r1, r1^.h0, r2.h0` for column 0's x and y).
- **The walk** (nir.rs, the `LoadUniform` arm). A mediump matrix member's
  column (`member16`) is now loaded as fp32 words and marked as a float
  member's are (`member_f16`, and `member_mat` for the column). It is
  narrowed one word at a time where a mediump operation reads it
  (`vs_member_lane16`, through the mediump local of `compare_mat4`). The
  old path is left for a highp matrix array passed to mediump parameters
  only (`highp_arr`): one `V2F32_TO_V2F16` per aligned column pair, as
  before. `pair_narrowings` joins the one-word narrowings by the loads, as
  it already did for float members. Before that, `rebuild_together` makes
  a column's rebuilt `vec2`s (two for a mat4's column, one for a mat2's)
  stand together right before the first reader of any of them. That is
  where lower_precision's one 16-bit vector of the column stood: both
  `MKVEC.v2i16`s, then the two `FMAX.v2f16`s.
- **The latent bug in `join_loads`.** It joined at most 8 loads
  (`MAX_JOINED`) out of the first 64, and dropped the rest without a word.
  That did not matter while a column was narrowed whole. Once member words
  are narrowed alone, `vsuarr init_struct_mat` (104 member words) needs
  about 40 joins, and past the eighth its words stayed `FADD.f32 .h0`.
  The limits are now 256 loads (`JOIN_LOADS`, every word of a
  `MAX_LAYOUT_ROWS` block alone) and `JOIN_LOADS / 2` joins.
- **The refusal.** `Nir::members16` is a plain flag now (a matrix member
  was read). It refuses nothing: a float member beside a matrix member is
  not refused with `UniformArray` any more. It still keeps the boolean
  worklist model away from such a chain (`struct_nested`).
- **Test values.** Both references were drawn with their struct members
  set, so they joined the list then in `tests/mali_ref/mod.rs`,
  `STRUCT_VALUES` (since renamed `DRAWN_WITHOUT_MEMBERS`, meaning reversed:
  such a reference now needs no entry).

Byte-equal now and un-ignored in `tests/mali_deqp_e/mali_deqp_vsuniarr2.rs`:
`struct_mat4_arr` and `struct_vec3_mat2`. Unchanged and still byte-equal:
`vsuarr init_struct_mat` and `init_nested_mat`, and `vsuniarr struct_mat`,
`nested_mat` and `unused_mat2`. Every `tests/mali_deqp_*.rs` passes, and so
do `mali_glmark2_corpus` (no verdict moves, so the fixture and
`tools/mali/corpus-verdicts.txt` are unchanged) and `--lib
shaderc::online::mali`. Still pinned: `struct_nested` (an integer or
boolean value), `mat2_struct` and `bvec3_part` (a gl_FragColor lane), and
`ivec3_part` (`DIFFERS`, its fragment shader).

Not done: the zero-constant `fabs` vectorization the spike tried
(`deqp_unitype_vsapi_struct`) is still out.

## 15. `runtime_index` sub-shape B, dynamic loop reads (lower-uniarr-dynloop)

spike-uniarr-dynloop found the rule; this item lands it. HOST-ONLY: the
bytes were compared with the Mesa 26.2.1 drm-shim reference. No board ran
it.

- **The rule** (nir_fs.rs). `array_trips(read = true)`, so `read_trips`,
  now returns a uniform array's length when the loop body reads one
  component of it (`LoadUniformIdx`, `comps == 1`) at the loop's counter
  (`uniform_read_by_counter`). Mesa's `find_array_access_via_induction`
  takes the uniform's deref as it takes a local array's. So the loop is
  unrolled by the length as `deqp_loops2_fs_idx_tmp_float_dldl` is: each
  pass behind its `ICMP_OR.s32.lt` against `ui_four`, and one pass past
  the end. Each pass's read is the constant-index read (the fold at the
  `LoadUniformIdx` arm of `walk_nodes`).
- **The pass past the end.** `reads_array` counts a `LoadUniformIdx` as an
  array read, so `past_end_lanes` gives the fp16 NaN (`PAST_END_NAN`) for
  the lanes that pass stores, as for a local array. The constant-index
  fold still clamps the index 4 to 3, but that read is never used: the
  lanes are overwritten.
- **Uniform speculation.** `Fs::uni_read16` (a mediump shader whose
  `read_trips` loop reads a uniform array) turns off uniform reads in the
  front end's `peephole_select` call (`PEEPHOLE_LIMIT_GL`). Each pass's
  guard then stays a branch until bifrost's call, as in Mesa's ladder.
  The flag covers the whole shader. That fits the dEQP shapes measured,
  but a shader that also holds other small `if`s reading uniforms would
  see them kept as branches. No pin moved.

Byte-equal now: `deqp_loops2_fs_idx_uni_float`
(`float_dynamic_loop_read_fragment`), in `tests/mali_deqp_nir/mali_deqp_loops2.rs`
`MATCHED`. No glmark2 verdict moves: `mali_glmark2_corpus` was run on the
69-shader corpus with `MALI_GLMARK2_WRITE=1`, and the fixture stayed
byte-identical. `--lib shaderc::online::mali` passes.

The three vector fragment cases and the four vertex cases stayed refused
here (`a uniform read at a run-time index other than ...`). Section 17
lowers them.

## 16. The fragment chains of `bvec3_part` and `mat2_struct` (lower-vsuniarr2-rest)

HOST-ONLY: the bytes were compared with the Mesa 26.2.1 drm-shim
references. No board ran them.

- **The shape.** Both vertex shaders compile since plan #387 IVS3. The
  pair then stopped at the fragment shader's `result *= compare_X(..)`
  chain: 16-bit compares (`compare_vec3`; two `compare_mat2` and a
  `compare_mat3`) and then 32-bit `bvec` masks, with the varying kept.
- **What took it.** Plan #387 F2C-5's `Fs::mix_product` builds this
  product already. It pairs the masks from the top, the later mask first,
  and a 32-bit mask first widens the other (`S16_TO_S32`, `LSHIFT_AND.i32`).
  Then comes the 16-bit select of the narrowed lane (`FADD.f32 r1.h0`,
  `MUX.v2i16`). `Fs::mix_measured` refused both arrangements only because
  they were not among the measured ones (docs/notes/mali-fcf2c-lowering.md
  10.3). It now lets through two more:
  - a `vec3` compare with constants, then two int or bool masks
    (`bvec3_part`: `iand(iand(b3, b1), widened(vec3))`);
  - two `mat2` and a `mat3` compared with zeros, then an int or bool mask
    (`mat2_struct`: `iand(iand(b, widened(mat3)), widened(fmax(mat2[2],
    mat2[0])))`; the `mat3`'s columns are `fmax(c2, fmax(c0, c1))`, F2C-2's
    level rule).
  Each is measured on its one reference, so the gate matches its lane
  counts and zeros exactly.
- **Test values.** `mat2_struct` was drawn with its struct members set, so
  its test compares through `mali_ref::differences_members(.., true)`,
  local to `tests/mali_deqp_e/mali_deqp_vsuniarr2.rs`.

Byte-equal now and un-ignored: `vsuniarr2 bvec3_part` and `mat2_struct`.
No other pin moved: every `tests/mali_deqp_*.rs`, `mali_glmark2_corpus` (the
fixture and `tools/mali/corpus-verdicts.txt` are unchanged) and `--lib
shaderc::online::mali` pass.

An earlier attempt at this item (branch of task 01a23cd7, not landed) built
the same words through `Fs::lane_select_product` and a `cmp_joined` column
rule. Main's F2C-5 and F2C-2 landed in the meantime and cover both, so only
the arrangement gate is left from it.

Still pinned in `tests/mali_deqp_e/mali_deqp_vsuniarr2.rs`:

- `struct_nested`: 'an integer or boolean value', from the vertex shader.
  `Nir::members16` keeps the boolean worklist model away from a chain that
  reads a struct's `mat3` member, whose narrowing here is not Mesa's.
- `ivec3_part` (`DIFFERS`): Mesa loads the varying first
  (`LD_VAR_BUF_IMM`, `FADD.f32 .h0`) and then compares the uniform words.
  Ours compares them before the load.

## 17. `runtime_index` sub-shape B, the vector and vertex loop reads (lower-uniarr-dynloop-vec)

HOST-ONLY: the bytes were compared with the Mesa 26.2.1 drm-shim
references. No board ran them. All eight `*_dynamic_loop_read_*` cases are
byte-equal now: `tests/mali_deqp_e/mali_deqp_uniarr_dyn.rs` (all eight),
`tests/mali_deqp_nir/mali_deqp_loops2.rs` `MATCHED` (`fs_idx_uni_float`,
`fs_idx_uni_vec4`) and `tests/mali_deqp_c/mali_deqp_idxloc.rs` `MATCHED`
(`fs_uni_vec3`).

- **Which passes flatten.** Mesa unrolls the loop by the array's length,
  plus one pass past the end, each pass behind an `if` on its test of
  `ui_four`, each `if` nested in the one before. The GL front end's
  `nir_opt_peephole_select` (gl_nir_linker.c:94-99: limit 8, uniform reads
  allowed) then flattens from the inside out. Its count
  (`block_check_for_allowed_instrs`) is per NIR instruction. The
  references show that a mediump vector operation counts once per pair
  of fp16 lanes: a `vec2` add is 1, a `vec3` or `vec4` add is 2. Per pass,
  the add, the next pass's compare and that pass's select are counted:
  - `vec2`: the pass past the end counts 1, pass 3 counts 3, pass 2
    counts 6, pass 1 counts 9. So passes 2, 3 and the one past the end
    become `MUX.v2i16`, and passes 0 and 1 keep their `BRANCHZ`.
  - `vec3` and `vec4`: pass 2 counts 10, so only pass 3 and the pass past
    the end flatten.
  - `float`: as section 15. The front end's call takes no uniform read,
    so only bifrost's call flattens the pass past the end, which reads no
    uniform.
- **Our count.** `Nir::peephole_select` takes `groups`, each node's IR
  instruction and pass. In `Nir::allowed`, the nodes of one group and
  operation count once per two lanes: two one-lane nodes, or one two-lane
  node, are one `vec2` instruction. Only these ladders pass `groups`
  (nir_fs.rs `Fs::uni_vec16`, nir.rs `vs_ladder_flatten`). Every other
  caller keeps the per-lane count, so no other reference moves.
- **Fragment** (nir_fs.rs). `uniform_read_by_counter` now takes a vector
  element too. `Fs::uni_read16` (the front end's call without uniform
  reads) stays for a `float` array only. `pair_phis16` runs after
  `vectorize16`: two one-lane fp16 phis of one block whose sources are each
  the halves of one value (a pair of selects, an fp16 uniform's word) or
  two constants become one two-lane phi. Its copies out of SSA are then
  one `MOV.i32` of the word (`MOV.i32.reconverge r0, u2.w0`).
- **Vertex** (nir.rs `VsLadder`). In the walk, a `Step::LoopBegin` whose
  body is `nir_fs::uniform_read_trips`' shape, with no constant bound and
  every float local it stores mediump, starts a guarded unroll. At each
  pass's head test, `if` is opened on the test. Its then side is the rest
  of the walk, and the locals at entry are kept. At the head of the pass
  after the one past the end, `vs_ladder_close` closes the `if`s, the
  innermost first. The pass past the end's stored float lanes become the
  fp16 NaN. Then come the empty else side and the join. Each changed lane
  gets a phi there, and an aligned pair of fp16 lanes gets one two-lane
  phi (`vs_ladder_phi`). After the walk, `vs_ladder_flatten` runs `dce`
  (the walk's dead `f2f32` of each element), then the front end's peephole
  with `groups`, then bifrost's.
- **Vertex support around it.**
  - `variant_dce`: a variant that needs no node of the ladder's `if`s (the
    position program) is one block, the `if`s dead.
  - `select.rs vs_variant`: a block that nothing refers to after the
    flattening is dead, as the fragment's.
  - A 16-bit select reads a 32-bit compare's mask `.h00`
    (`MUX.v2i16 r2, r2^, u8.w0, r4^.h00`).
  - `Nir::allowed`: a `Val::Pair` source of an fp16 uniform is a uniform
    read too, so bifrost's call (no uniform reads) keeps pass 1 a branch.
  - `ladder_join`: a ladder's join phi is convergent (its `if` tests a
    compare of a uniform). `uniform_sum16` and `widened_sum16` take it, so
    the varying is stored flat (`.src_flat32` in the fragment shader).
- No glmark2 verdict moves: `mali_glmark2_corpus` passes with the fixture
  unchanged.

## Open

- ~~The exact generated GLSL of A-F is not read~~. The `indexing` and
  `struct.uniform` text is rebuilt and the `uniform_api` text is the .qpa's
  (section 7). The case counts per shape are still the `measure` item's.
- ~~vec3 array stride, vec2 array load width and the dynamic form of vec3~~
  are pinned (sections 3, 4, 7).
- ~~Whether `static_loop_read` unrolls~~: it does, and its bytes equal the
  static read's (section 7).
- The FAU slot that holds each UBO word is fixed by the instruction words, but
  no value pins it, because `gl_ref.py --uniform-values` does not set an array
  (it looks up the location of `u_arr[4]`, which is -1). A value-pinned
  layout needs that tool to set arrays element by element.
- A `_both` case's fragment shader is not counted; its fragment refusal may
  differ from the vertex's.
