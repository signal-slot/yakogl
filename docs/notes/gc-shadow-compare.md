<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GC7000UL: shadow (depth-compare) look-ups as Mesa's etnaviv does them

> Removed code: `src/vivante/tiled_copy.rs`, the derived tiled twin, is deleted
> (issue #24). What this note says of it, `tiled_copy::` names included, is
> history: a depth texture is an owned D24S8 resource that is sampled in place
> (`src/vivante/owned_desc.rs`; `gc-tiled-storage.md` section 6).
> `src/vivante/depth_sample.rs`, the D24X8 view of a depth surface, is deleted
> too: what this note says of it, its view and `depth_sample.rs` names
> included, is history.

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca0186`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

> `src/vivante/ds_cache.rs`, the back end's table of depth/stencil surfaces,
> is deleted (issue #24), with `resolve_depth`, `seed_depth` and its other
> functions: every depth and stencil image is its GL object's own owned
> resource, read and written on the CPU through the texel hooks
> (`gc-tiled-storage.md` section 6). What this note says of `ds_cache` is
> history.

Design note of plan #310, item gc-sampler-note (part 2; part 1 is
`gc-texture-swizzle-wrap.md`), for a shadow look-up on the GC7000UL: where
Mesa compares (texture engine or shader), what `src/vivante` did before
(with a local experiment), the change, its host tests and a HOST-ONLY dEQP
baseline. Both halves of the change are in the tree now: the sampler half
(`7f58523dd`: `SAMP_CTRL0` carries the compare from
`GlesTextureBind::compare_op`) and the compiler half (item gc-shadow-compiler
of plan #380 selects, `select/tex_shadow.rs`; item shadow-compiler of plan
#432 took the reference listing; section 4.4, pinned by
`tests/es3_shadow_gc.rs`). Sections 3 and 6
describe the tree before them and are kept as the record of it. **Nothing
here was run on a board** for sections 1 to 8: what the texture engine
does with those instructions was the board checks at the end of section 5,
answered by the Armadillo-X2 sessions of sections 9 and 10. Section 9 is
the format a compared depth texture is sampled through (D24X8), chosen
after the X2 showed that the compare has no effect on `EXT_R32F` texels.
Section 10 takes float depth off the engine's compare: its shadow look-ups
compare in the shader with the reference unclamped, as Mesa's do. Section 11
is the design as it stands and the quality families that remain.

## 1. Sources

Mesa 26.2.1, tag `mesa-26.2.1`; the etnaviv driver is not in `third_party/`
(see `gc-texture-swizzle-wrap.md` section 1: it was read from the same
release's tree in the deps cache). Paths are relative to Mesa's `src/`.
Letters as in that note (`D` `etnaviv_texture_desc.c`, `F` `etnaviv_format.c`,
`X` `etnaviv/hw/common_3d.xml.h`, `N` `etnaviv/hw/state_3d.xml.h`, `T`
`etnaviv_translate.h`, all under `gallium/drivers/etnaviv/` except `X` and `N`)
and these:

* `C` `etnaviv_context.c`, `L` `etnaviv_nir_lower_texture.c`, `H`
  `etnaviv_shader.h`, `U` `etnaviv_texture_state.c`, `K`
  `etnaviv_compiler_nir.c`, `M` `etnaviv_compiler_nir_emit.c`, `S`
  `etnaviv_screen.c` (all `gallium/drivers/etnaviv/`).

Own code is cited at the baseline commit `1949cd0c`.

## 2. (a) Where Mesa compares

**In the texture engine on a HALTI2+ core such as the GC7000UL (HALTI5), and in
the shader only for the depth32f format and on older cores.** Both routes
exist, chosen per draw:

The TE route (the one that applies to `D16`, `D24X8` and `S8_Z24` depth):

* `D:106-113` `etna_create_sampler_state_desc` builds the sampler's
  `SAMP_CTRL0`: `COND(ss->compare_mode, ...SAMP_CTRL0_COMPARE_ENABLE) |
  ...SAMP_CTRL0_COMPARE_FUNC(translate_texture_compare(ss->compare_func))`
  (`D:112-113`), from the gallium sampler state's `compare_mode` and
  `compare_func`. It is written with the other sampler words per slot
  (`D:308`) and the companion slot of a 128-bit view (`D:506`).
* Bits: `N:1974` `COMPARE_ENABLE 0x00020000` (bit 17); `N:1975-1977`
  `COMPARE_FUNC` mask `0x001c0000`, shift 18 (bits 18-20). Bit 16 beside it is
  `DEPTH_STENCIL_MODE` (`N:1970-1973`, set to STENCIL for a stencil view,
  `D:254-257`), and bit 21 is `UNK21`, which `src/vivante` already sets.
* Values: `T:549-571` `translate_texture_compare` maps gallium's function to
  `X:132-139`: `LEQUAL 0, GEQUAL 1, LESS 2, GREATER 3, EQUAL 4, NOTEQUAL 5,
  ALWAYS 6, NEVER 7`. It maps by **name**, so gallium's `ref FUNC texel` reading
  (GL's) is the hardware's.
* Which opcode: `M:230` a shadow `texture()` (`nir_texop_tex`) is a plain
  `TEXLD`; `M:231` `TEXLDB` for a bias; `M:232` shadow gradients are
  `TEXLDGPCF` and `M:233` shadow explicit levels are `TEXLDLPCF`
  (`is_shadow ? ... PCF : ...`). The reference value is the NIR `comparator`
  source: `K:555-558` puts `nir_tex_src_comparator` (and `ddy`) in
  **src2** of the instruction (`K:538-565`, `emit_tex`), `M:206-225`
  `etna_emit_tex` copies it to `inst.src[2]`. For shadow gradients, `L:351-390`
  `legalize_txd_comparator` instead folds the comparator into the coordinate's
  `w`.
* The sampler is told nothing more: `D:324-328` (`emit_desc_sampler_ctrl0`)
  forces the MIP filter to NEAREST for any Z/S format with a linear mip filter
  (`ss->base.min_mip_filter == PIPE_TEX_MIPFILTER_LINEAR`), compare or not.
* The legacy (non-descriptor) sampler has the same bits in
  `NTE_SAMPLER_BASELOD` (`U:156-157`, `VIVS_NTE_SAMPLER_BASELOD_COMPARE_*`);
  the repo's `driver/src/vivante/hw/state_3d.xml.h:1865-1866` lists them.
* The core claims it: `S:281` `caps->texture_shadow_map = true`. The GC7000UL's
  row is HALTI0..HALTI5 (`docs/es3/gc-formats.md` section 1).

The shader route (compiler lowering), chosen per draw in `C:168-196`
(`etna_get_fs`):

```
for each fragment sampler with a view and compare_mode != NONE:
    emulated_z32f = format_is_emulated_z32f(view format)       // F/H: etnaviv_format.h:99-102
    if halti >= 2 and not emulated_z32f:  continue              // the TE compares
    if emulated_z32f: key->shadow_compare_no_clamp = 1
    key->has_sample_tex_compare = 1; key->tex_swizzle[i] = view swizzle; key->tex_compare_func[i] = func
```

with the comment `C:168-171`: "halti < 2 has no HW shadow compare. halti >= 2
has it, but depth32f is emulated as D24S8 and the float compare ref must not
be clamped to the D24 range, so it must compare in the shader (and not clamp
the ref)". The key fields are `H:59-62`, `H:70-72`; the pass is `L:463-467`
`nir_lower_tex_shadow(num_texture_states, tex_compare_func, tex_swizzle,
!shadow_compare_no_clamp)` (Mesa core's `nir_lower_tex_shadow`; it compares a
plain look-up's depth with the reference and applies the view swizzle); on
halti < 2 the legacy sampler also forces NEAREST for a compare sampler
(`U:159-168`), so those cores have no PCF at all.

So: **the TE compares (`COMPARE_ENABLE` + `COMPARE_FUNC` in `SAMP_CTRL0`, the
reference in `TEXLD` src2) on this core; the depth32f formats compare in the
shader without clamping, because their storage is emulated.** `Z32_FLOAT` and
`Z32_FLOAT_S8X24_UINT` are `EXT_R32F` "emulated format" rows (`F:142-143`);
`Z16_UNORM` is `D16` (`F:113`), `X8Z24`/`S8_Z24` are `D24X8` (`F:179-180`),
`X:59-60`. The TE clamps a compare reference to [0, 1] for fixed-point depth,
which is the thing Mesa avoids for float depth; `compare_op` bit 3 ("fixed-point
depth, reference clamped") is the GL core's name for the same distinction
(`src/gl/draw.rs:668-687`).

What is **not** in Mesa's text and decides a board check: whether the TE's
compare operates on a texel format that is not a depth format, which is how
this back end samples depth (below).

## 3. (b) What yakogl did before the change (at `1949cd0c`)

**The GC7000 compiler refuses a shadow look-up by name; nothing is compared,
no reference is dropped.** Evidence, an uncommitted local experiment (a throw-away
`tests/zz_shadow_probe.rs`, since deleted, calling `SHC_ONLINE.compile` as
`tests/es3_wide128_gc.rs:53-62` does, `cargo test --features
host-test,gpu-vivante,shaderc-online --test zz_shadow_probe -- --nocapture`, tree at
`1949cd0c`). Fragment shaders `#version 300 es`, `out highp float o`:

| shader body | result |
|---|---|
| `uniform highp sampler2DShadow s; o = texture(s, vec3(uv, 0.5));` | `rc=-95` |
| `... sampler2DShadow ...; o = textureLod(s, vec3(uv, 0.5), 0.0);` | `rc=-95` |
| `... samplerCubeShadow ...; o = texture(s, vec4(uv, 0.3, 0.5));` | `rc=-95` |
| `... sampler2DArrayShadow ...; o = texture(s, vec4(uv, 0.0, 0.5));` | `rc=-95` |
| `uniform highp sampler2D s; o = texture(s, uv).x;` (control) | `rc=0` |

with the log `online shaderc: the code generator refused this fragment shader:
Select(Unsupported("an ES 3.00 texture look-up (a shadow sampler, an integer
result, a gradient, an offset or a cube fetch) is not selected yet"))` for each
of the four. The program therefore does not link; GL reports the log. The
refusal is `src/shaderc/online/select.rs:~2686-2691` (the `ir::Op::Tex` arm:
`op.es100_tex()` is `None` for a shadow look-up, `three_lane_lookup`
(`:4332`) and `fetch_level` (`:4352`) both require `shadow: false`). Beside it:
`src/shaderc/online/vivante/wide128.rs:159-160` refuses a shadow look-up on a
128-bit sampler by name, and `int_tex.rs:29,36` only rewrites non-shadow integer
look-ups. The machine side has the opcodes: `isa_tables.rs:288,290` carry
`texldgpcf` and `texldlpcf`, and `texld` has an unused SRC2 field
(`src/shaderc/online/vivante/builtins.rs` doc of `texture`: "SRC2_USE is 0 in
all 284 texlds"), but no instruction with the compare reference has ever been
emitted or measured, and `builtins.rs` states the corpus holds **zero**
`texldgpcf`/`texldlpcf`.

The sampler side does nothing either: `grep -rn compare_op src/vivante
src/shaderc/online/vivante` is empty; `emit_slot` writes `samp_ctrl0` from the
wraps, the filters and INT_FILTER only (`src/vivante/texture.rs:568-574`), no
COMPARE bits (`src/vivante/regs.rs` has no name for them; `GC_SAMP_CTRL0_UNK21`
is bit 21 and `INT_FILTER` bit 23). The GL core does its half: `compare_op`
(`src/gl/draw.rs:678`) is computed per draw, the sampler object's mode and
function replacing the texture's (`es3::sampler_compare`, set at `:4137`), and
the PowerVR back end consumes it (`src/pvr/backend.rs:5276`, dword 12).

How a depth texture reaches the TE here: the CPU resolve turns the D24S8
surface into **R32F texels** (`docs/notes/gc-depth-sample.md`,
`ds_cache::resolve_depth`), and a depth texture the application uploads is
R32F too (`GLES_TEXFMT_R32F`, `gc_texfmt` -> `EXT_R32F`). A shadow look-up that
compiled would sample an `EXT_R32F` texture, **not** a D16/D24X8 one as Mesa
does. It is unknown whether the TE's compare unit works on it.

## 4. (c) The change

Two independent halves; neither needs a per-draw shader key in the TE route.

### 4.1 Sampler half: `src/vivante/regs.rs`, `src/vivante/texture.rs`

* `regs.rs`, beside `samp_wwrap` (`:723-741`): `GC_SAMP_COMPARE_ENABLE =
  0x00020000` (`N:1974`) and `samp_compare_func(x) = (x & 7) << 18`
  (`N:1975-1977`), and the table from `compare_op`'s low three bits
  (`func - GL_NEVER`: 0 NEVER, 1 LESS, 2 EQUAL, 3 LEQUAL, 4 GREATER, 5 NOTEQUAL,
  6 GEQUAL, 7 ALWAYS) to the hardware's values (`X:132-139`):

  | `compare_op & 7` | GL | hw (`TEXTURE_COMPARE_FUNC_*`) |
  |---|---|---|
  | 0 | NEVER | 7 |
  | 1 | LESS | 2 |
  | 2 | EQUAL | 4 |
  | 3 | LEQUAL | 0 |
  | 4 | GREATER | 3 |
  | 5 | NOTEQUAL | 5 |
  | 6 | GEQUAL | 1 |
  | 7 | ALWAYS | 6 |

  as `const GC_COMPARE_FUNC: [u32; 8] = [7, 2, 4, 0, 3, 5, 1, 6]`.
* `texture.rs` `emit_slot`, the `samp_ctrl0` expression (`:568-574`): OR in
  `GC_SAMP_COMPARE_ENABLE | samp_compare_func(GC_COMPARE_FUNC[(t.compare_op & 7)])`
  when `(t.compare_op & 16) == 0`, and, as `D:324-328` does for a Z/S view, replace
  a LINEAR mip filter by NEAREST in that case (a compare texture is a depth
  texture, GL's only one that has a compare mode). The MIN/MAG filters stay
  as they are: with HALTI2+ the TE does the PCF (Mesa leaves them linear;
  forcing NEAREST is the pre-HALTI2 route, `U:159-168`). The sampler word is
  rewritten per draw, so a sampler object that changes the function between
  draws needs no extra work. The incomplete-texture stand-in (a 1x1 black
  texel built with `..GlesTextureBind::ZERO`) has `compare_op = 0`, which would
  turn the compare on: build it with `compare_op: 16`.
* Hand-built binds (`bind()` in `src/vivante/backend_tests.rs:1954` and the
  integration tests) leave `compare_op = 0` = "GL_NEVER with compare on"; the
  change enables the compare for every one of them. They compare an RGBA8
  texture the tests never draw, so no word they pin moves except SAMP_CTRL0's:
  every existing test that pins the whole word (`tests/gc_npot_repeat.rs`,
  `CTRL0_ALWAYS`, `:539`) must set `compare_op = 16`, or the GL core path
  (which does) must be what those tests use. List: `grep -rn 'GlesTextureBind {\|GlesTextureBind::ZERO' tests src/vivante`.
* Fixed-point vs float depth (`compare_op & 8`): Mesa's TE route is for the
  fixed formats; its float formats take the shader route without clamp. First
  cut: use the TE for both, accept that a reference outside [0, 1] against a
  `DEPTH_COMPONENT32F` is clamped by the TE (dEQP's 32f cases keep the
  reference in range, `es3fTextureShadowTests.cpp:275-276,563-564,870-871`), and
  record the divergence in the failures doc. The exact route
  (`has_sample_tex_compare`) needs the per-draw key below and is a second item.
* If the swizzle item has landed: the identity-swizzle clause for a compare-on
  binding (`gc-texture-swizzle-wrap.md` 5.1) is this item's line to add.

### 4.2 Compiler half: `src/shaderc/online/select.rs`, `src/shaderc/online/vivante/builtins.rs`

* `select.rs`: a new arm in front of the "not selected yet" refusal for
  `ir::Op::Tex { shadow: true, proj: false, ret: F32, offset: None,
  lod: Implicit | Lod(_), .. }` on `D2`, `Cube` and `D2Array` (D3 has no
  shadow sampler in ES 3.0, so none is selected). The result is one lane.
* The operands (`ir.rs:414-423`, `eval.rs:699-700`): the coordinate `Src`
  holds the reference in lane 2 for D2 and lane 3 for Cube and D2Array
  (after the cube's three and the array's layer). `builtins::texture` gets a
  `shadow_ref: Option<SelSrc>`: src0 is the coordinate, src2 is
  `lane(coord, ref_lane)` (the helper at `builtins.rs:894`), as `K:555-558` /
  `M:206-225` do. Opcode: `texld` for `Implicit` (`M:230`); `texldlpcf` for
  `Lod` (`M:233`); `texldb` for a bias is out of scope (refuse a
  shadow look-up with a bias by name). `textureProj`,
  `textureOffset`, `textureGrad` and `textureLodOffset` of a shadow sampler stay
  refused by name (their text unchanged).
* What is **not known from Mesa's text** and needs a reference listing before
  the instruction is trusted: the destination write mask and `TEX_SWIZ` of the
  one-lane result (`dst_swiz` in `emit_tex`), and the SRC2 swizzle the
  hardware wants. Get the listing from the reference compiler (the `etna_shc`
  built in the deps cache, `$ETNA_SHC`; not present on every farm node) for the
  four shaders above, add them to the corpus the way the existing `.test`
  corpus is (`tests/es3_shaderc_corpus.rs`), and match them before the
  host-only assertions below are called right. Otherwise the instruction is
  "transcribed, not measured", as `builtins.rs` already says of `texldb`.
* `wide128.rs:159` keeps refusing a shadow look-up on a 128-bit sampler.

### 4.3 Files, generated outputs, and the second route

Edit: `src/vivante/regs.rs`, `src/vivante/texture.rs`,
`src/shaderc/online/select.rs`, `src/shaderc/online/vivante/builtins.rs`
(and `isa_tables.rs` only if `texldlpcf`'s fields are missing, they are not).
Regenerate in the same commit whatever moves: `src/vivante/internal.rs` and the
pinned shader fixtures move only if a fixture shader is added or an existing
listing changes; a shadow look-up compiles from nothing today, so no existing
fixture moves. `GlesTextureBind` gains no field. Docs:
`docs/es3-cts-failures.md` RC5 (`:144-154`) and its GC7000UL rows,
`docs/es3/backend-caps.md` (GC7000UL column of "Shadow samplers"/"Compare
sampler", `:113`, `:136`).

The second route (float depth without clamp, Mesa's `has_sample_tex_compare`)
needs a shader that compares in the compiler: a plain `texld` of the depth,
then `compare(ref, depth)` for the function, and the function in a per-draw key
beside `LodKey` (`src/shaderc/mod.rs:~564`), with the binding's swizzle (the
Mesa pass takes it). It gives non-PCF results (Mesa forces NEAREST for it). Not
needed to start; list it as a follow-up if the 32f cases show clamp errors.

### 4.4 The compiler half as built, and the reference listing

The selection is item gc-shadow-compiler of plan #380; the reference listing
below is item shadow-compiler of plan #432. The look-up dispatcher
(`select/tex_es3.rs`) hands every `ir::Op::Tex { shadow: true, .. }` to the
shadow family first (`Sel::tex_shadow`, `select/tex_shadow.rs`), which emits
through `builtins::tex_instr`; `builtins::texture` is left as it was:

| GLSL (on `sampler2DShadow`, `samplerCubeShadow`, `sampler2DArrayShadow`) | instruction |
|---|---|
| `texture(s, P)` in a fragment shader | `texld`, SRC0 = `P` whole, SRC2 = the reference lane of `P`, broadcast |
| `textureLod(s, P, lod)` (`sampler2DShadow` only in ES 3.00), and `texture(s, P)` in a vertex shader (the front end makes it level 0) | `texldlpcf`, SRC1 = the level, SRC0 and SRC2 as above |
| `texture(s, P, bias)` | `texldb`, SRC1 = the bias, SRC0 and SRC2 as above |
| `textureGrad(s, P, dPdx, dPdy)` | `texldgpcf`, SRC0 = `P` with the reference in w, SRC1 = `P + dPdx`, SRC2 = `P + dPdy` (two `add`s; `L:351-390`) |
| `textureProj*`, `texture*Offset` | the coordinate divided and moved first, then the row of its level (section 4.5) |

The reference lane is z of a 2D look-up's coordinate and w of a cube's and a
2D array's (`ir.rs`, `Op::Tex`). The coordinate is not narrowed: the
instruction reads the lanes the sampler's shape has, so the cube's direction
and the array's layer stay in SRC0 and the reference rides along in a lane
the shape does not read. The destination is one lane, x of what the texture
engine returns (`TEX_SWIZ` the identity). `wide128.rs` still refuses a shadow
look-up on a 128-bit binding ("a shadow look-up on a 128-bit sampler is not
split into its two planes"), and `wide128_sensitivity` still does not report
a shadow sampler's binding, so no draw keys one.

**The reference listing.** `$ETNA_SHC` is the `etna_shc` of
`tools/vivante/mesa-etna-build.sh` (Mesa 26.2.1's etnaviv compiler for the
GC7000UL row of the hardware database, fed by `glslangValidator -G` as
`tools/vivante/glsl2vivante.py` does). The probe shaders are section 3's with
the reference also read from a uniform: `in vec2 uv; uniform float u_ref;
out float o;` and one look-up. Disassembled with this repository's table
(`vivante/listing.rs`; its `texld` template prints SRC2 as `void` whether or
not it is in use, so SRC2 is written out here from the words):

```
o = texture(s2DShadow, vec3(uv, u_ref))
  [07811018 39001f20 00000000 20000008]  texld     t1, tex0.xyzw, t1.xyzw, void, u0.xxxx
o = texture(s2DShadow, vec3(uv, 0.5))
  [07811018 39001f20 00000000 707e0008]  texld     t1, tex0.xyzw, t1.xyzw, void, 0.5:f20
o = textureLod(s2DShadow, vec3(uv, u_ref), 0.0)
  [0781102f 39001f20 00010040 2000000f]  texldlpcf t1, tex0.xyzw, t1.xyzw, 0.0:f20, u0.xxxx
o = texture(sCubeShadow, vec4(uv, 0.3, u_ref))
  [01811009 00000004 00000000 00010018]  mov       t1.xy__, void, void, t1.xyxx
  [02011009 00000004 00000000 20000008]  mov       t1.__z_, void, void, u0.xxxx
  [07811018 39001f20 00000000 20004008]  texld     t1, tex0.xyzw, t1.xyzw, void, u0.yxxx
o = texture(s2DArrayShadow, vec4(uv, 1.0, u_ref))
  [01811009 00000004 00000000 00010018]  mov       t1.xy__, void, void, t1.xyxx
  [02011009 00000004 00000000 707f0008]  mov       t1.__z_, void, void, 1.0:f20
  [07811018 39001f20 00000000 20000008]  texld     t1, tex0.xyzw, t1.xyzw, void, u0.xxxx
o = texture(s2DShadow, vec3(uv, u_ref), 1.0)
  [07811019 39001f20 03f80040 2000000f]  texldb    t1, tex0.xyzw, t1.xyzw, 1.0:f20, u0.xxxx
```

What the listing fixes, and how this compiler's instruction relates to it:

* **Opcode and slots**: `texld` (0x18) with SRC2 in use, `texldlpcf` (0x2f)
  with the level in SRC1 and the reference in SRC2, `texldb` (0x19) with the
  bias in SRC1 and the reference in SRC2. The same here. `texldgpcf` has no
  listing: that arm is transcribed from Mesa's text only.
* **SRC2 swizzle**: the reference is SRC2's *first* lane (`u0.xxxx`,
  `u0.yxxx` when it is the register's y); the other lanes are whatever the
  NIR source's swizzle left. Here the lane is broadcast, so the first lane is
  the reference in every case.
* **`TEX_SWIZ`**: the identity. The same here.
* **Destination mask**: the reference writes all four lanes of the register
  whose x it then reads (its register allocator gives a look-up's result a
  whole register; the plain `texture(s, uv).x` of the same shader writes
  `t1.x___` with `tex0.xxxx`). Here only the lane that is read is written.
  Whether a compare look-up fills the other lanes is not known and nothing
  reads them.
* **Where the operands live**: Mesa reads the reference straight from the
  constant file or an immediate, and builds the coordinate without it (two
  lanes for 2D). Here the coordinate and the reference are one IR value
  (`vec3(uv, u_ref)`), built in one temporary, and SRC2 reads a lane of that
  temporary; a `textureLod` level is copied into a temporary as well. That is
  this compiler's rule for every look-up (`legalise_operands`: the Vivante
  reference compiler the ST table was made from never gives a texture
  instruction a constant-file operand), not something a shadow look-up needs.
  It costs a `mov`; reading the uniform in SRC2 as Mesa does is a possible
  later saving, once a board has run either form.

So the instruction is **matched to the reference's listing in opcode, slots,
SRC2's first lane and `TEX_SWIZ`, and narrower in the destination mask; it is
not measured on a GPU**: the corpus the ST table came from holds no look-up
with SRC2 in use and no `texldlpcf`. The probe shaders are not added to the
`.test` corpus: the fields are pinned in `tests/es3_shadow_gc.rs` from the
words above.

### 4.5 The projective and offset forms

Item fix-gc-shadow-offset of plan #432. Before it, `Sel::tex_shadow` refused
`textureProj*` on `sampler2DShadow` ("a GC7000 projective shadow look-up is
not selected yet") and `textureOffset`, `textureLodOffset` and
`textureGradOffset` on `sampler2DShadow` / `sampler2DArrayShadow` ("a GC7000
shadow look-up with an offset is not selected yet"): the dispatcher hands a
shadow look-up to this family before the projective and offset families'
transforms (`tex_es3.rs`, step 1), so it arrives neither divided nor moved.
The family now does both transforms itself, in Mesa's order
(`etna_nir_lower_texture`: `nir_lower_tex` with `lower_txp`, then etnaviv's
own offset passes), and selects the section 4.4 instruction on the result.

**The divide.** nir_lower_tex.c `project_src` multiplies the coordinate *and
the comparator* by `rcp(q)` (only an array's layer is left undivided, and
ES 3.00 has no projective array look-up): the GLSL rule that the reference
of `textureProj(sampler2DShadow, vec4 P)` is `P.z / P.w`. The IR coordinate
of such a look-up is `(s, t, r, q)`, the reference in z and the divisor in w
(`ir.rs`, `Op::Tex`), so one scalar `rcp` of w and one `mul` of the whole
coordinate by it leave `(s/q, t/q, r/q)` where the plain 2D look-up reads
them. (The earlier remark here, that a shadow look-up must not divide the
reference's lane, was wrong: Mesa divides it.) The gradient of
`textureProjGrad` is not divided; the projective look-up on any other
shape is refused as a shape ES 3.00 does not have.

**The offset.** The GC7000UL's sampling instructions have no texel-offset
operand (`select/tex_offset.rs`, which moves the coordinate for the
non-shadow forms), so the coordinate moves by `offset / size` in its first
two lanes; the layer of an array and the reference come out as they went in
(the offset literal is 0 there and the size lanes read there repeat the
height, so `0 * rcp(h) + x` is exact). None of Mesa's offset passes looks at
`is_shadow`, so the size is the one Mesa uses for the same form on any
sampler:

| form | level whose size scales the offset | Mesa |
|---|---|---|
| `textureOffset(s, P, off, bias)`, and a vertex `textureOffset` (the front end's literal level 0) | the base level | nir_lower_tex.c `lower_offset`, chosen by etnaviv's `lower_offset_filter` |
| `textureLodOffset`, `textureProjLodOffset` | `clamp(floor(lod + 0.5), min_lod, max_lod)` | `lower_txl_offset` |
| `textureGradOffset`, `textureProjGradOffset` | `clamp(floor(log2(max(abs(dPdx * size), abs(dPdy * size))) + 0.5), ...)` over x and y | `lower_txd_offset` |
| a fragment `textureOffset`, `textureProjOffset` | the level the hardware would pick, from `dFdx`/`dFdy` of the coordinate in the core's 4.4 fixed point, clamped | `lower_tex_offset` |

and the level's size is `max(size >> level, 1)` (`calculate_coord`). The
base size and the level range are the driver's per-draw constants
`textureSize` and `tex_offset.rs` read (`SHC_VIV_CONST_TEXTURE_*`,
`SHC_VIV_CONST_SAMPLER_LOD_MIN` / `_MAX`). The scaling by the level's size
matters for dEQP: `texturelodoffset.sampler2dshadow_*` samples
`tex2DMipmapShadow` at levels -1 to 9, where the base size would move the
coordinate by a fraction of a texel. One departure from Mesa, as in
`tex_offset.rs`: the fixed-point level of `lower_tex_offset` is converted
with `i2f`, not `u2f32`, so a negative level clamps to the minimum rather
than to the maximum.

The arithmetic is `tex_offset.rs`'s, repeated in `tex_shadow.rs` because that
family's helpers are private to it; sharing them is a later change to both
files. The gradient form adds each derivative to the *moved* coordinate
(Mesa's `legalize_txd_derivatives` runs after `lower_txd_offset`), and the
reference stays in w for `texldgpcf`.

Held by `tests/es3_shadow_offset_proj_gc.rs`: every shadow offset and
projective form of dEQP's texture_functions compiles in its stage, selects
the instruction its level picks, samples the `mul` quotient or the `mad`
moved coordinate, reads the reference from the sampled register's w, and
takes the coordinate's derivatives only for the implicit fragment offset.
HOST-ONLY; no `etna_shc` listing of these forms was taken and no board has
run them.

## 5. Host tests for a GC shadow test

Cases 7-10 are `tests/es3_shadow_gc.rs` (the compiler half; it also links the
programs dEQP's texture.shadow group builds through the GL core). Cases 1-6
(the sampler words) are pinned where the sampler half landed, in
`src/vivante/texture.rs`'s and `src/vivante/backend_tests.rs`'s tests.

Style of `tests/es3_wide128_gc.rs` (compile and decode with
`decode_instr`) and `tests/es3_formats_gc.rs` / `es3_wide128_planes_gc.rs` (the
sampler words from a recorded stream, field positions pinned by number with the
Mesa line):

1. **The table.** For `compare_op` in `0..=7` (and each `| 8`): the compare
   bit is set and bits 18-20 hold `[7,2,4,0,3,5,1,6][op]`, checked against
   `X:132-139` by name (`rnndb("TEXTURE_COMPARE_FUNC_LESS")`, ...) and against
   GL's meaning with a model: for each function and a few `(ref, depth)` pairs,
   the hardware function applied to `(ref, depth)` equals GL's (`ref FUNC depth`
   under the name mapping).
2. **Compare off.** `compare_op = 16` and `16 | 8`: SAMP_CTRL0 equals the
   word before the change, bit for bit, for 2D, cube and 3D binds and for an
   RGBA8 texture.
3. **Other bits untouched.** With compare on, the wrap, MIN, MAG, UNK21 and
   INT_FILTER fields equal the compare-off word's; MIP is NEAREST when the bind
   asked for LINEAR (`D:324-328`) and unchanged for NEAREST and NONE.
4. **Bit 3 does not change the hardware word** in the first cut (fixed and float
   depth give the same SAMP_CTRL0).
5. **GL end to end.** A `DEPTH_COMPONENT16` 2D texture with `TEXTURE_COMPARE_MODE
   = COMPARE_REF_TO_TEXTURE`, `TEXTURE_COMPARE_FUNC = GL_GREATER`: a draw's
   stream holds enable + 3; after `glTexParameteri(..., GL_NONE)` the compare
   bits are gone; a sampler object bound to the unit with `GL_LESS` overrides
   the texture's (`es3::sampler_compare`).
6. **The stand-in.** An incomplete texture bound to a shadow sampler programs
   no compare (`compare_op: 16` in the stand-in).
7. **Compile, each shape.** `sampler2DShadow`, `samplerCubeShadow`,
   `sampler2DArrayShadow` with `texture()` compile (`rc = 0`); the code holds one
   `texld` (`decode_instr`, `units()` of `es3_wide128_gc.rs:78`) with SRC2 in
   use, SRC2 selecting the coordinate's lane 2 (2D) or 3 (cube, array), and
   `TEX_ID` the sampler's unit; `textureLod` gives `texldlpcf`. The 3D coordinate
   of the cube, and the layer of the array, stay in src0.
8. **Still refused, by name.** `textureProj`, `textureOffset`, `textureGrad` on a
   shadow sampler, a shadow look-up on a 128-bit sampler
   (`wide128_variant`, `wide128.rs:159`): the log text is pinned. (Since
   section 4.4 the gradient, and since section 4.5 the projective and offset
   forms, are selected; only the 128-bit refusal is left of this case.)
9. **No regression.** Every non-shadow shader of the existing corpus compiles to the same
   bytes (the pinned fixtures do not move); a shader with a shadow and a plain
   sampler binds each to its own unit.
10. **Sensitivity.** A shadow look-up on binding `b` does not make binding `b`
    wide128-sensitive (`wide128_sensitivity`).

Board checks (not host): (a) TE compare on an `EXT_R32F` texel (the open question
in 3); if it fails, the depth texels must be sampled as `D24X8`/`D16` (the road
`gc-depth-sample.md` leaves open) or the second route used; (b) the SRC2 form and
the one-lane write mask; (c) PCF with LINEAR on a 4x4 depth texture against the
dEQP `texture.shadow.2d.linear.*` cases; (d) cube and 2D-array shadow;
(e) the MIP-to-NEAREST rule for the `*_mipmap_linear` cases (dEQP prints a
QualityWarning for them on the PowerVR as well, RC5).

## 6. HOST-ONLY baseline (before either half)

The table below is the tree at `1949cd0c`. With the compiler half the
`functional.texture.shadow.` compile refusals are gone on the host (the
group's shaders use `texture()` only, no bias: every case compiles and
links, and each then ends in a picture verdict the host cannot give); the
run's own outcome is in that change's commit message, not here.

The host library cannot show a picture (the Linux stand-in OSAL keeps the
command stream; every `glReadPixels` reads black), so **only upload and
compile refusals mean anything here**; every "Fail" with an image message
below is a picture verdict and is *not* a result. Label: HOST-ONLY.

Run: `tools/cts/host-deqp-run.sh --gpu=vivante --module=gles3
--cts="$CONNECTED_DEPS_DIR/VK-GL-CTS" --out=<dir outside the tree> <filter>`
at commit **`1949cd0c`** (`git describe`: the tree was clean when the library
was built; the per-run label later reads `-dirty` because this note was
being written), library built with `YAKOGL_GPU=vivante`, `YAKOGL_SHADERC=online`,
`YAKOGL_REPORT_ES2=OFF`, 256x256 pbuffer; dEQP from VK-GL-CTS `93bca0186` (the
revision `tools/cts/README.md` pins) with the yakogl target applied
(`tools/cts/cts-yakogl-target.patch`, uncommitted in that checkout, which was
fetched into `$CONNECTED_DEPS_DIR/VK-GL-CTS` on this node because it was not
there). Logs were kept outside the working tree (the task's `$TMPDIR`,
`host/run-<filter>/`, with each chunk's `.qpa`). The case lists are the union
of `android/cts/main/gles3-main-*.txt` of that checkout. The main tip at the
time of writing, `68e7e129`, differs from `1949cd0c` in no file of
`src/vivante`, `src/shaderc`, `src/backend.rs`, `src/gl/draw.rs` or
`tests/gc_npot_repeat.rs` (`git diff --stat` empty), so every line cited here
holds there too.

| filter | cases | began | compile refusals | upload refusals (`Texture upload failed`) | NotSupported | picture verdicts (not results) |
|---|---|---|---|---|---|---|
| `functional.texture.swizzle.` | 83 | 83 | 0 | 0 | 0 | 70 Fail / 13 Pass |
| `functional.texture.shadow.` | 432 | 432 | **432** | 0 | 0 | 0 (all 432 stop at the compile) |
| `functional.texture.filtering.3d.` | 153 | 153 | 0 | 0 | 12 | 141 Fail |
| `functional.texture.vertex.` | 174 | 174 | 0 | 0 | 0 | 174 Fail |
| `functional.texture.wrap.` | 1,440 | 1,440 | 0 | 0 | 1,296 | 144 Fail |
| total | 2,282 | 2,282 | 432 | 0 | 1,308 | 529 |

Where the numbers come from:

* **Compile refusals, `shadow`: 432 of 432**, all one reason, at the same
  place the local experiment hit (section 3 above):
  `online shaderc: the code generator refused this fragment shader:
  Select(Unsupported("an ES 3.00 texture look-up (a shadow sampler, an integer
  result, a gradient, an offset or a cube fetch) is not selected yet"))`, source
  `src/shaderc/online/select.rs:2686-2691`; dEQP's message is `Failed to compile
  shader program at glsTextureTestUtil.cpp:411`. The group is 3 targets (2d,
  cube, 2d_array) x 6 filters x 8 compare functions x 3 formats
  (`depth_component16`, `depth_component32f`, `depth24_stencil8`,
  `es3fTextureShadowTests.cpp:1035-1057`).
* **`swizzle`, `filtering.3d`, `vertex`, `wrap`: no compile and no upload
  refusal.** The GC7000UL accepts the textures and compiles the shaders; what is
  wrong with swizzle and wrap R is a *picture* (the swizzle and the W wrap are
  descriptor words, see `gc-texture-swizzle-wrap.md` section 3), which the host
  cannot see. The whole baseline
  of those gaps is therefore **0 refusals**: a later item's host verdict for
  them is the unit tests of section 5, not this run, and the board's dEQP run
  (#28) is the only render verdict.
* **NotSupported, `filtering.3d` 12**: `GL_EXT_texture_sRGB_R8` (6) and
  `GL_EXT_texture_sRGB_RG8` (6) are not offered (`es3fTextureFilteringTests.cpp:75,78`).
  **`wrap` 1,296**: ASTC 1,008 (`ASTC not supported`) and the EAC/ETC2
  sRGB/punch-through/R11/RG11 formats 288 (`Compressed texture format not
  supported at gluTexture.cpp:142`); `etc1`, `etc2_rgb8`, `etc2_eac_rgba8`
  and `rgba8` run (36 cases each, `Image verification failed` is a picture).
* **What `texture.wrap` covers.** It is S and T of 2D textures only (36
  combinations per format, `texture.wrap.rgba8.<s>_<t>_<filter>_<pot|npot>`);
  **wrap R is exercised by `texture.filtering.3d.combinations.*`**
  (`<min>_<mag>_<s>_<t>_<r>`, 27 R/S/T combinations for `linear_linear`,
  `es3fTextureFilteringTests.cpp:1775-1792`), by `texture.vertex.3d` (57
  cases) and the 3D cases of `texture.mipmap` and `texture.specification`, which
  set `GL_TEXTURE_WRAP_R` too.
* **`vertex` 174** (2d 39, cube 39, 2d_array 39, 3d 57): picture verdicts only;
  vertex-stage look-ups compile.


## 7. Implementation items, as briefs

Three items, in this order; the first two are host work.

**gc-shadow-sampler** (done: `7f58523dd`, now `samp_ctrl0_word` in
`src/vivante/texture.rs`, section 8; the brief as it was written:
`src/vivante/regs.rs`, `src/vivante/texture.rs`,
cases 1-6 of the new GC shadow test file of section 5). Words: SAMP_CTRL0 bit 17 `COMPARE_ENABLE`,
bits 18-20 `COMPARE_FUNC` (`N:1974-1977`), table `[7,2,4,0,3,5,1,6]` (`X:132-139`),
MIP LINEAR -> NEAREST when a compare is on (`D:324-328`); `compare_op: 16` in the
incomplete-texture stand-in; every hand-built `GlesTextureBind` that pins the
whole SAMP_CTRL0 (`tests/gc_npot_repeat.rs`, `src/vivante/backend_tests.rs`)
gets `compare_op = 16` (4.1). Adds the swizzle clause if gc-swizzle landed. No
table-struct field is added. Docs: `docs/es3/backend-caps.md` (GC7000UL, "Compare
sampler"), RC5 in `docs/es3-cts-failures.md`.)

**gc-shadow-compiler** (done: section 4.4 and `src/shaderc/online/select/tex_shadow.rs`,
reached from the dispatcher `select/tex_es3.rs` through `Sel::tex_shadow`;
emission through `builtins::tex_instr`; pinned by `tests/es3_shadow_gc.rs`
and `tests/es3_shadow_offset_proj_gc.rs`). The brief as it was first written
asked for `texld` with SRC2 and `texldlpcf` only, and for a bias, a projective
form, an offset or gradients to stay refused by name; that is not what main
does: all of them select now (section 8), `texldb` takes the bias, `texldgpcf`
the gradients. The reference listing of the probe shaders is section 4.4's.
HOST-ONLY: what the compiler emits, not what a GPU draws.

**gc-shadow-board** (a board session on the Armadillo-X2 while the Verdin is
away; the brief as it stands): TE compare on `EXT_R32F` texels, PCF with
LINEAR, cube and 2D array, the SRC2 form and the one-lane destination of 4.4
(`texld` and `texldb` with SRC2, `texldlpcf` and `texldgpcf` are transcribed
from Mesa; only the first three have a reference listing); the 32f clamp
divergence (4.1). A board verdict is a slice directory under `tools/cts/log/`
(`*-x2-gles3-gc-texfn-*`), never a figure in this note. If the compare fails
on the board, the choices are the `D24X8`/`D16` sample of `gc-depth-sample.md`
or the shader route (4.3, a per-draw key beside `LodKey`).

Ordering against running work: `wide128-shader` (touches `src/gl/draw.rs`) and
`etc2-srgb-desc` (`src/vivante/texture.rs`) first; `gc-shadow-sampler` and
`gc-swizzle`/`gc-wrap-r` all edit `texture.rs` and should be merged one at a
time; `gc-shadow-compiler` does not touch `texture.rs` and can run beside any of
them.

## 8. After the fixes (HOST-ONLY)

What the tree does now, read from the code, not from a run. HOST-ONLY: the
words are what the in-process compiler emits and what the sampler word
holds on the host; no picture and no GPU judged them here. Any board verdict
belongs to the Armadillo-X2 (the Verdin i.MX8MP being away) and is its own
slice directory under `tools/cts/log/` (for the GC texture work,
`2026-12-20-x2-gles3-gc-texfn-2ede3eda/`, which says it was measured on the
X2). No count or score is repeated here.

**Which look-ups compile.** The shadow family is `src/shaderc/online/select/tex_shadow.rs`;
every `sampler2DShadow`, `samplerCubeShadow` and `sampler2DArrayShadow`
look-up reaches it before the projective and offset families, and the
by-name refusal of section 3 is gone. They select through
`builtins::tex_instr`:

- `texture(s, P)`: a plain `texld` with the reference (the comparator) in
  SRC2, read broadcast. `texture(s, P, bias)` is `texldb`, bias in SRC1,
  reference in SRC2.
- `textureLod` (and `texture` in a vertex shader, level 0): `texldlpcf`,
  the level in SRC1, the reference in SRC2.
- `textureGrad`: `texldgpcf`. Following Mesa's `legalize_txd_derivatives`
  and `legalize_txd_comparator`, SRC0 is the coordinate with the reference in
  w, SRC1 is `P + dPdx`, SRC2 is `P + dPdy`. For a cube and a 2D array that
  w is where the IR already has the reference; a 2D coordinate is read
  `xyzz`. `sampler2DArrayShadow` carries the layer in its coordinate lane
  and the reference in w.
- `textureProj*` (the divide takes the comparator along, as `project_src`
  does) and the offset forms run in the same family in Mesa's pass order,
  then select one of the four above.

**The sampler word.** The texture engine does the comparing; the
instruction only hands it the reference. `samp_ctrl0_word`
(`src/vivante/texture.rs`) sets `SAMP_CTRL0` COMPARE_ENABLE (bit 17,
`GC_SAMP_COMPARE_ENABLE`) and COMPARE_FUNC (bits 18-20) from
`GlesTextureBind::compare_op`, mapped by name through `GC_COMPARE_FUNC`
(GL NEVER..ALWAYS to 7, 2, 4, 0, 3, 5, 1, 6). It does so only under
GL_COMPARE_REF_TO_TEXTURE (`compare_op & 16 == 0`) and only for a depth
binding (`compares_depth`); a LINEAR mip filter becomes NEAREST for it, as
Mesa does for a depth view. With the compare off the word is bit for bit
what it was before. A float depth that the shader compares (section 10) gets
no engine compare bits (`shader_compares_owned_depth`), though its LINEAR
mip filter still becomes NEAREST.

**Reconciled with 7c35f9fb0 (history: `depth_sample.rs`, its view, the CPU
resolve of an owned depth texture and the refusal described here are gone;
`samples_rendered_depth` answers no on this GPU, `src/vivante/hooks.rs`, and
an owned depth texture is sampled where it was rendered).** That commit makes
the depth-view route
(`depth_sample.rs` `view_binding`) refuse, with -ENOTSUP, a binding for
which `exact_depth_reader` holds: COMPARE_REF_TO_TEXTURE with a function
other than NEVER and ALWAYS. The reason stands: a D24X8 view may return fewer
than 24 bits, and a compare must read the depth's exact value. The two do not
conflict. The compare is done by the texture engine on the sampler word above, and
`compares_depth` accepts the R32F texels the CPU resolve produces and the
depth view or copy alike. A binding that reads the depth (LESS .. NOTEQUAL)
is refused on the view, so its exact 24 bits can only come from the resolve;
NEVER and ALWAYS, constants whatever the depth, take the view and keep their
compare bits in its word (`shadow_compare_through_the_depth_view`); with the
compare off the view is taken with no compare bits. Both decisions read the
same `compare_op`. (The R32F texels themselves are no longer what the
texture engine compares: section 9.) Left open: `gc_depth_sampled` cannot see the
compare mode, so a draw that does both is refused by name rather than routed
to the resolve (needs the GL core to pass the binding's compare, #397).

**Pinned by** `tests/es3_shadow_gc.rs`, `tests/es3_shadow_offset_proj_gc.rs`
and the `shadow_compare` lib tests; the texture-function half is in
`gc-texture-functions.md`.

## 9. A compared depth texture is sampled as D24X8

Item fix-gc-shadow-depth-format of plan #432 (issue #24). Board check (a)
of section 5 has its answer: the Armadillo-X2 trace of x2-gles3-rerun4
(the slice `tools/cts/log/2026-12-24-x2-gles3-05352bac-rows52-52/` and the
rule gc-shadow-wrong-value, since retired) found that
with the depth texture's R32F texels sampled as `EXT_R32F`, the texture
engine hands back the texel itself: SAMP_CTRL0's COMPARE_ENABLE and
COMPARE_FUNC, and the reference in SRC2, have no effect, for 2D and cube
alike. Mesa never asks the engine to compare on that format: it samples
`Z16_UNORM` as `D16` and `X8Z24_UNORM` / `S8_UINT_Z24_UNORM` as `D24X8`
(`F:113`, `F:179-180`) and compares there (`D:112-113`), and its
`Z32_FLOAT` rows are `EXT_R32F` "emulated" formats compared in the shader
(section 2).

**What the code does now** (`src/vivante/owned_desc.rs`,
`src/vivante/texture.rs`): a depth texture is owned D24S8 storage, sampled in
place with and without a compare. `owned_descriptor` names
`TEXTURE_FORMAT_D24X8`, TILED addressing and HALIGN SUPER_TILED,
`descriptor_swizzle` gives (d, 0, 0, 1) or the luminance (d, d, d, 1), and no
copy is made (`tests/gc_tiled_storage_depth_sample.rs`). SAMP_CTRL0 is section
8's.

**What the code did at first (history: `tiled_copy.rs`, its `depth24` copy and
`depth_sample.rs` are deleted):**

* `tiled_copy::depth24(t)`: a binding of the R32F class (where the GL
  core keeps every `DEPTH_COMPONENT*` and `DEPTH*_STENCIL8` texture) under
  GL_COMPARE_REF_TO_TEXTURE (`compare_op & 16 == 0`; the sampler object's
  mode replaces the texture's in the GL core), not sampling a depth surface
  in place (`depth_id == 0`: depth_sample.rs's view is already D24X8) and
  not owned. Such a binding always wants a tiled copy (`wanted`), whatever
  its type and levels, in either stage.
* The copy is the usual 4x4-tiled one (HALIGN FOUR, the layer step
  `align4(w) * align4(h) * 4`), made on the CPU from the R32F storage;
  then every word is turned into D24X8 (`depth24_word`): the depth clamped
  to [0, 1], converted to 24-bit unorm with rounding to nearest (ES 3.0.6
  2.1.6), shifted into bits 31..8 where `TEXTURE_FORMAT_D24X8` reads it
  (the PE's D24S8 word); bits 7..0 are 0. The resolve engine never makes
  such a copy (it would move the float bytes as they are). The copy's key
  carries `depth24`, so the same texture sampled without a compare is a
  different copy, and two units of one draw that sample it both ways keep
  both (`refresh` frees an older copy of the storage only when the draw
  does not hold it).
* The descriptor (`fill_descriptor`, through `format_words_as`): CONFIG0
  FORMAT `TEXTURE_FORMAT_D24X8` (0x11, `X:60`), no FORMAT_EXT, TILED
  addressing, the type of the texture (2D, CUBE_MAP, or 3D with CONFIG1
  TEXTURE_ARRAY for a 2D array), no INT_FILTER (`F:320`), and the swizzle
  (R, 0, 0, 1): `descriptor_swizzle` reads 0 in G and B of a D24X8 format
  unless the binding is luminance (`depth_luminance`, the ES 2.0 depth
  texture and depth_sample.rs's view, which read (R, R, R, 1)). The
  application's GL_TEXTURE_SWIZZLE_* composes on top as for any binding.
* SAMP_CTRL0 is section 8's: COMPARE_ENABLE (bit 17) and COMPARE_FUNC
  (bits 18-20) from `GC_COMPARE_FUNC[compare_op & 7]`, a LINEAR mip filter
  made NEAREST (`D:324-328`), MIN and MAG as bound (the engine filters the
  compare results).
* A depth texture sampled with GL_NONE is unchanged: no copy for a plain
  2D one, its `EXT_R32F` words, no compare bit; the look-up returns the
  stored depth exactly.

**Why D24X8 for every depth format.** The binding does not say how many
bits the depth has: `compare_op` bit 3 tells fixed from float, not 16 from
24. D24X8 holds a `DEPTH_COMPONENT16` value (the GL core's `v / 65535`) to
within half a 24-bit step, and a 24-bit value exactly; Mesa's `D16` would
lose 8 bits of a 24-bit texture. `DEPTH_COMPONENT32F` and
`DEPTH32F_STENCIL8` take D24X8 too, which is **not** Mesa's choice (its
float depth compares in the shader without clamping, section 2 and 4.3):
the texel is rounded to 24 bits (an error of at most 2^-25, against the
float's finer steps below 0.5), and a reference outside [0, 1] is clamped
by the engine, where ES 3.0.6 3.8.15.1 leaves a float depth's reference
unclamped. dEQP's float shadow cases keep texels in [0, 1]; their
out-of-range references (`refOutOfBoundsUpper` 1.1, `refOutOfBoundsLower`
-0.1, `es3fTextureShadowTests.cpp:275-278`) differ from the clamped ones
only against a texel of exactly 0 or 1. Mesa's exact route for float depth
is the shader compare of section 4.3 with a per-draw key beside `LodKey`;
it is the follow-up if the board shows the 32F cases still failing.
(It did, and section 10 now takes float depth off this route; the
paragraph above is the record of the first cut.)

**What is not known from the host.** The host checks the emitted words
(`tests/es3_shadow_state_gc.rs`: the D24X8 descriptor, the compare bits
for each function, the D24S8 words of the owned storage, for
`sampler2DShadow`, `samplerCubeShadow` and `sampler2DArrayShadow`, a sampler
object's compare, and the plain depth sample through the same D24X8 words
without compare bits), not what the engine returns. The rest of this
paragraph is history, written for the rerun of the copy. Board points for the
rerun: that the engine
compares on a TILED D24X8 copy for 2D, cube and 2D array; the PCF of the
LINEAR cases; and the full 24 bits (gl_test `dtpu` verdict code 3 saw the
D24X8 *view* of a PE surface return 16 of 24 bits; whether the engine's
compare reads more than its filter returns is not measured). A depth
texture a draw rendered into and then samples with a compare (LESS ..
NOTEQUAL) is still refused on the depth view (section 8, #397), not routed
to this copy.

## 10. Float depth compares in the shader, unclamped

Item fix-gc-shadow-32f of plan #432 (issue #24). The Armadillo-X2 slice
`tools/cts/log/2026-12-25-x2-gles3-e75894ea-rows86-91/` (rerun5, measured
on the X2) showed section 9's D24X8 route working for 16- and
24-bit depth and every `*_depth_component32f` case of texture.shadow
failing. Two causes were named then; the first holds:

1. **The reference and the texel were clamped.** The engine clamps the
   reference to [0, 1] and the D24X8 copy clamped the texel; ES 3.0.6
   3.8.15.1 clamps neither for a float depth. dEQP's float cases
   (`es3fTextureShadowTests.cpp`) use references -0.1 and 1.1 against a
   grid texture whose texels reach exactly 0 and 1, and a gradient texture
   from -0.5 to 1.0; `tcuTexCompareVerifier.cpp` clamps only for a
   fixed-point format (`clampValues = isFixedPoint`). The copy also rounds
   to 24 bits, finer than which a float depth is compared exactly. (The
   copy is gone, but the owned D24S8 storage still holds a float depth as a
   clamped 24-bit word, `owned::z24_of`; only the reference stays unclamped.)
2. **The GL core's upload clamp was not a defect.** This item took
   `src/gl/texture.rs` `depth_texel`'s [0, 1] clamp of a GL_FLOAT depth for
   a second cause and removed it. That was wrong: ES 3.0.6 3.8.3 says of
   depth component groups that "the depth value is clamped to [0, 1]",
   float uploads included. 3.8.15.1's "no clamping" for a float depth is of
   Dt and Dref at the compare and does not undo the upload's conversion.
   dEQP's texture specification cases upload depths from -1.5 to 2.0 and
   expect the clamp. The clamp is back; a shader compare still takes the
   reference unclamped (cause 1).

**Mesa's route, which this follows** (section 2): a `Z32_FLOAT` view is an
`EXT_R32F` "emulated" format; under a compare `etna_get_fs` sets
`has_sample_tex_compare` and `shadow_compare_no_clamp` in the shader key,
and `nir_lower_tex_shadow(..., !shadow_compare_no_clamp)` replaces the
shadow look-up by a plain one and a float compare of the reference with the
depth it returns. The sampler state keeps COMPARE_ENABLE and the function
(etnaviv_texture_desc.c:112-113 reads the gallium state, not the format).

**What the code does.**

* One rule, both halves: `yakogl_core::gpu::vivante::float_depth_compare(t)`
  is a binding of the R32F class, `compare_op` bits 3 and 4 clear (float
  depth, GL_COMPARE_REF_TO_TEXTURE; the sampler object's mode where one is
  bound), complete, and with `depth_id` 0.
* The key: the GL core (`src/gl/draw.rs`, `wide128_select`,
  `shadow_compares`) keys every shadow sampler binding of a stage
  (`shadow_units`, from the shader's sampler table, worked out once after
  the link) whose bound texture meets the rule into the stage's per-draw
  plane key: `Wide128Planes::cmp_mask` and `cmp_func` (the function in
  `compare_op` order). It is a field of the 128-bit plane key, not a new
  key: the same kind of per-draw fact about the bound texture, with the
  same variant slots, compile, link and upload path
  (`w128_variant_for`); the record key chains `"shadow-cmp"` and the
  mask with the functions after the plane key (`planes_record_key`), and a
  key without a compare unit is the one it always was. Units are the
  stage's sampler bindings, as for the 128-bit key.
* The compiler (`src/shaderc/online/vivante/shadow_cmp.rs`, run in
  `codegen::compile` after the 128-bit split, before selection): every
  shadow look-up on a keyed unit becomes the same look-up with
  `shadow: false` (coordinate, level, gradients and offset unchanged; the
  reference rides in a lane the shape does not read), then `r FUNC t.x` as
  one `Flt` / `Fle` / `Feq` / `Fne` in GL's operand order (GREATER and
  GEQUAL swap the operands) and `b2f`. The reference is z of a 2D
  coordinate and w of a cube's and a 2D array's; for `textureProj` it is
  divided by q first (`rcp`, `mul`), as `nir_lower_tex`'s `project_src`
  divides the comparator. NEVER and ALWAYS are the constants 0.0 and 1.0
  and sample nothing. The selected code is a `texld` with SRC2 unused,
  then a `cmp` and an `and` that makes its boolean 0.0 or 1.0.
* The back end (`src/vivante/owned_desc.rs`, `src/vivante/texture.rs`): such
  a binding is sampled like any owned depth texture, D24X8 over its D24S8
  storage, but SAMP_CTRL0 has no compare bits
  (`shader_compares_owned_depth`), so that the shader gets the depth and not
  the engine's 0/1; a LINEAR mip filter is still NEAREST. (History: the first
  form, in the deleted `tiled_copy.rs`, sampled the float texels as
  `EXT_R32F` and kept the compare bits, which the engine ignores on that
  format, x2-gles3-rerun4.)
* Filtering: the engine filters the depth (MIN and MAG as bound, mip
  NEAREST) and the compare is of the filtered value, as Mesa's lowering
  does. ES 3.0.6 3.8.15.1 leaves a non-NEAREST compare's details to the
  implementation; dEQP's low-quality check accepts any value between the
  footprint's compare results (`isBilinearAnyCompareValid`), which a
  filtered-then-compared result is.
* Fixed-point depth (DEPTH_COMPONENT16/24, DEPTH24_STENCIL8) is not keyed
  and keeps section 9's route.
* A build without the in-process compiler (`shaderc-online`) has no
  per-draw key: the engine compares a float depth there as it does a fixed
  one (`shader_compares_owned_depth` is false), so the two halves never
  disagree.

**Limits.** A program whose fragment shader needs the GC7000's
front-facing twin (a blend variant) and a compare key at once is refused
by name, as for a 128-bit key (`wide128_select`). It does not occur in
texture.shadow.

**Host tests.** `tests/es3_shadow32f_gc.rs` (its own gate row): the
compiler's IR after the pass, run in the reference evaluator (`eval`)
against a one-texel model, gives GL's unclamped `ref FUNC texel` for all
eight functions on 2D, cube and 2D array, with texels and references
outside [0, 1] and one float step either side of 0.5 (pairs the D24X8
route gets wrong), and for `textureProj`, `textureLod` and
`textureOffset`; the keyed variant's words have a `texld` without SRC2
and a `cmp` after it (no look-up for NEVER and ALWAYS); and a draw
through the GL API on a stand-in OSAL shows the key, the D24X8 descriptor
and the owned storage's D24S8 words (the depths clamped by the store) for
DEPTH_COMPONENT32F (2D, cube, 2D array, every function), DEPTH32F_STENCIL8
and a sampler object's compare, while DEPTH_COMPONENT24 stays unkeyed with
the engine's compare bits.
`tests/es3_shadow_state_gc.rs` now draws its engine-compare cases on
DEPTH_COMPONENT24, the format that route is for.

**HOST-ONLY run.** `GPU=vivante MODULE=gles3 tools/cts/host-deqp-run.sh
texture.shadow.` at this change: no compile or link refusal in the group;
the host reads back black, so its render verdicts say nothing. What the
engine returned for the plain `texld` of a float depth (under COMPARE_ENABLE
in the first form), and the dEQP verdicts, are the board's (target x2, the
texture.shadow rows and row 52).

## 11. The design as it stands

The X2 slice `tools/cts/log/2026-12-26-x2-gles3-98fedc94-rows52p86-91/`
(measured on the Armadillo-X2) showed the `depth_component32f` Fails of
texture.shadow gone; the rule gc-shadow-wrong-value is retired and no
shadow case Fails for a wrong value. What code relies on:

| Depth texture | Compare | Route |
| --- | --- | --- |
| DEPTH_COMPONENT16, DEPTH_COMPONENT24, DEPTH24_STENCIL8 (fixed point) | texture engine | sampled as D24X8 from its owned D24S8 resource (`src/vivante/owned_desc.rs`); reference and texel clamped to [0, 1], as ES 3.0.6 3.8.15.1 asks of fixed point |
| DEPTH_COMPONENT32F, DEPTH32F_STENCIL8 (float) | shader | plain `texld` of the same D24X8 words with no engine compare, then a float compare of the unclamped reference (section 10, `src/shaderc/online/vivante/shadow_cmp.rs`, keyed per draw from `src/gl/draw.rs`; `float_depth_compare` in `src/core/gpu/vivante.rs`) |

Why two routes: the engine's compare clamps the reference to [0, 1], which
ES 3.0.6 does not allow for a float depth. The texel itself is the 24-bit
word of the owned storage on both routes. Mesa's etnaviv makes the same split
of the compare (section 2). The design commits are the depth-format route
(`fix-gc-shadow-depth-format`) and `e3cde06c4` (the 32F shader compare).

**MIP LINEAR runs as NEAREST for compared depth.** `samp_ctrl0_word`
(`src/vivante/texture.rs`) programs a LINEAR mip filter as NEAREST for any
compared binding, on both routes, as Mesa's `etnaviv_texture_desc.c` does
(`D:324-328`). The hardware therefore does not blend the compared results of
two mip levels: dEQP's `*_mipmap_linear` shadow cases end in
QualityWarning, not Fail. This is expected behaviour, not a defect to fix
here; the rule gc-shadow-mipmap-quality names it for the 16-bit and
24-bit cases.

**Remaining quality families** (rule files under
`tools/cts/x2-gles3-families/`):

* gc-shadow-mipmap-quality: the `*_mipmap_linear` cases of fixed-point
  depth, for the reason above.
* gc-shadow-float-compare-quality: the `depth_component32f` cases whose
  QualityWarning "Low-quality result" remains (the filters other than
  `*_mipmap_linear`, and those). Cause, traced on the host (plan #432 item
  float-quality-trace): the warnings come from the shader-side compare of
  `src/shaderc/online/vivante/shadow_cmp.rs` (the `Plan::Compare` arm that
  samples the plain depth texel and compares it once against the
  reference). It compares one filtered texel instead of comparing the four
  neighbouring texels and blending the results (percentage-closer
  filtering), so a linear or mip-blended look-up lands outside dEQP's strict
  bound but inside its lenient one. The two bounds are
  `isBilinearPCFCompareValid` (strict, `framework/common/tcuTexCompareVerifier.cpp`,
  line 281) and `isBilinearAnyCompareValid` (lenient: any outcome between
  the per-texel compares passes, same file, line 254). The rule file is right
  as written; the family is not a wrong value and not a defect to fix in
  the compare. Mesa's NIR lowering of shadow look-ups
  (`nir_lower_tex_shadow.c`, lines 84-117) does the same single compare;
  that source is not vendored in `third_party/mesa-26.2.1`, so this
  reference is not checkable in the tree.

Neither family is a wrong value.
