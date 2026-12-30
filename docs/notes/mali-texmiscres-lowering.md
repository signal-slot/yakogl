<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): TexVertex, TexKind and FragCoordMediump residue at `f7b9a2229`: steps and Mesa references

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01861b0e3ef3c387027a9791e6d065f900c`, `e8327e42`, `81b3ce19`, `ae2fe717c`, `d5c762215`, `9ce264f3b`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

**HOST-ONLY.** Plan #387 item `texmiscres-refs` (issue #7, ROADMAP stage 5;
issue #32 for the texture look-up kinds). No change under `src/`. The item
measures the three texts again at the integration tip, puts every
first-refusal case into a step, and draws the Mesa 26.2.1 references for the
shapes that no `deqp_texmisc_*` / `deqp_fmaloc_*` reference covers
(`tools/mali/testdata/deqp_texmiscres_*`, pinned by
`tests/mali_deqp_e/mali_deqp_texmiscres.rs`). It builds on the design
[`mali-texmisc-lowering.md`](mali-texmisc-lowering.md) (TV1, TK1-TK3, FC0-FC2)
and the reference note [`mali-deqp-texmisc.md`](mali-deqp-texmisc.md), whose
section 4 has the six steps the schedule calls `texmisc-lower-1..6`
(`mali-lowering-schedule.md` 2.10 and 4b item 10). Step numbers below are
those six. The G310 needs no separate work
([`mali-g310-vs-g610.md`](mali-g310-vs-g610.md)).

## 0. Summary

1. **Tip:** `f7b9a2229` (the integration tip this item's workspace began
   from). Since the fourth measure at `14a8225c` it holds 12 more commits
   under `src/shaderc/online/mali/`: train 3c (mixprec2 M2-1 `e14f06ffb`
   and M2-3 `e25f38538`, opform O4/O6/O8), the mixprec3 / mixprec4 /
   varyload lowering `a263c846b`, the kept fragment loop `857cdeb2d`, the
   uniform-array rest `d7741d6e6`, the libm fold `f7ac95cf3` and two more
   (`61b58efbd`, `e5cae672d`). **162 cases** have one of the three texts as their
   first refusal: TexVertex 61, TexKind 64 and FragCoordMediump 37. At
   `14a8225c` they were 61, 59 and 40 (160). TexVertex is the same case
   set. 6 cases left the other two texts, 8 joined and 1 moved from
   FragCoordMediump to TexKind (2.2). All 162 are board Fail (NanoPC-T6,
   slices `37305608`). None is NotSupported.
2. **Each refusal site was measured, not read.** Section 3 lists the site of
   each case, from `eprintln!(line!())` at every `Err(MaliError::{TexVertex,
   TexKind, FragCoordMediump})` in a scratch copy that was thrown away:
   - TexVertex: one site for all 61.
   - TexKind: two sites (the fallback look-up arm 57, the cube bias arm 7).
   - FragCoordMediump: three sites. `alu16`'s catch-all refuses 33 of the
     37: an `Fabs` (the `isOk` harness's `abs(a - b)`), an `Fadd` of 1 or 3
     lanes and, new, an `Fexp2` of 4 lanes. The pair arms refuse 4.
3. **The walk now refuses at Mesa's live look-up.** At `14a8225c` 12 cases
   were refused at a look-up Mesa drops as dead. `live_values` (mixprec2
   M2-1 `e14f06ffb`: a replaced `gl_FragColor` store is dead) is in the
   tree now and the walk skips them (which of the 12 commits did it was
   not bisected): in
   all 64 TexKind cases the refused kind is the kind of Mesa's live
   `TEX_SINGLE`, except the 3 zero-bias cases of step **TM1** (4.3). The two
   cases with no live look-up at all (`random.texture.{41,108}`) left the
   text.
4. **27 references** (section 5): the 23 of the earlier measures and **4
   drawn at this tip** for the inflow (`tk_rnd_proj_sub_int`,
   `tk_allf_proj_atan`, `tk_rnd_bias_sum_dead_cubes`,
   `fcm_rnd_exp_int_lanes`). All 27 are refused at the tip; 25 with one of
   the three texts, `fcm_rnd_cmp_ops` with the mediump-uniform text (its 3
   cases left with it, 2.2) and `fcm_rnd_cube_bias_neg` with TexKind
   instead of FragCoordMediump (its case moved with it). Every one of the
   162 cases is in a step row whose shape has a reference (section 4).
5. **Steps** (4.2): step 1, 61; step 2, 32; step 3, 28; step 4, 26; step 5,
   7; step 6, 4; **TM1** (a bias that folds to zero), 3; **TM2** (new here:
   `exp` of fp16 lanes in `alu16`), 1. fmaloc T1 (train 4) has no case of
   these texts as a first refusal; it is a dependency of step 5 and TV1c.
6. **Order** (section 6):
   - TV1 (step 1, 61) can start now: its dependency `intval-vs16` M4 has
     landed (`vsapi_mat2` is byte-equal, `vs_cmp_and`).
   - Then step 2 (32) with its `alu16` `Fabs` and odd-width arms.
   - Then steps 3 (28) and 4 (26) with TM1 (3) as one look-up session; the
     liveness pass they needed first is in place.
   - Then step 5 (7), step 6 (4) and TM2 (1).

   No text reaches 100 alone. Together they are 162.

## 1. Method

- **Tip and tree:** this workspace at `f7b9a2229` (`git describe`:
  `f7b9a2229`, clean when the measure began). Every command below ran on
  the tree as committed. This is the fifth measure of the item: the earlier
  ones were at `349f989f`, `41be7d36`, `7183f671` and `14a8225c`. The one
  at `14a8225c` is on the tip as `8bc016a79`; this one replaces its counts.
- **CTS:** VK-GL-CTS `93bca01861b0e3ef3c387027a9791e6d065f900c`, prepared by
  the measure script itself into `$CONNECTED_DEPS_DIR/VK-GL-CTS-host`
  (sparse fetch at that commit, `external/fetch_sources.py`,
  `tools/cts/cts-yakogl-target.patch`).
- **Command** (4 cores):

```sh
tools/mali/deqp-host-measure.sh --cts "$CONNECTED_DEPS_DIR/VK-GL-CTS-host" \
    --out "$PWD/build/measure" --jobs 3 --chunk 100
```

- **Result:**
  - All 10,597 cases of the slices `2026-11-15-t6-gles2-S{1..4}-37305608`
    began; no chunk recorded a crash (no `c_NNN.crashed`).
  - 4,249 cases have a host refusal. The earlier counts were 4,473 at
    `14a8225c`, 4,490 at `7183f671`, 4,566 at `41be7d36`, 4,709 at
    `349f989f`, and 4,693 at `9dd0be67` (`mali-deqp-families.md` 20).
  - The first refusal per case is `measure.tsv`'s `host_refusal`, mapped to
    its `MaliError` by the message's opening words (section 19's rule).
- **Sites:** each case's refusing program (`programs.tsv`; one program per
  case for all 162, 121 distinct programs) was compiled through
  `tests/mali_ref`'s `compile_pair` in a scratch copy of the tip
  (`git archive` into `$TMPDIR`, outside the tree, not committed), with a
  throw-away probe test. The copy had an
  `eprintln!("SITE {}:{}", file!(), line!())` in front of every
  `Err(MaliError::{TexVertex, TexKind, FragCoordMediump})` of `nir.rs` and
  `nir_fs.rs` (23 sites, the `ok_or` of `nir_fs.rs:5483` included; one edit
  per line, so the line numbers are the tip's). It also printed:
  - the `Es100Tex` kind at the fallback look-up arm (`nir_fs.rs:9430`);
  - the `AluOp` and width at `alu16`'s catch-all (`nir_fs.rs:4333`).

  All 162 reproduce their text this way. The last `SITE` line before the
  error is the refusing site.
- **Where the joining cases came from:** the 8 joining programs were also
  compiled by the compiler of `14a8225c` (a second scratch copy, the same
  probe test). Their texts there are in 2.2.
- **Shapes by Mesa's words:**
  - The 159 cases of `349f989f` were drawn once then
    (`tools/mali/deqp_ref.sh --instrument shim`). Their live look-ups and
    `TEX_SINGLE` modes were read from `fs.fragment`.
  - The one case added at `41be7d36` was drawn there, the two TV-R4 cases
    at `7183f671`.
  - The 8 joining cases were drawn here (scratch draws, disassembled with
    `tools/mali/va_disasm_ref.sh`); 4 of them are committed as references
    (section 5), the other 4 have the words of an existing reference's
    shape (4.1).
- **Pairs:** each of the 27 committed pairs (`.vert`, `.frag`) is
  byte-identical to its case's pair in this run's `programs/` (checked with
  `cmp` against the case named in each `.license`).

## 2. The counts at the tip

### 2.1 By text

| Text | Stage | Cases | Fail | NS | dEQP groups |
|---|---|--:|--:|--:|---|
| `TexVertex` | vs | 61 | 61 | 0 | `uniform_api.value` 44, `uniform_api.random` 11, `uniform_api.info_query` 6 |
| `TexKind` | fs | 64 | 64 | 0 | `shaders.random` 54, `shaders.texture_functions` 6, `texture.mipmap` 4 |
| `FragCoordMediump` | fs | 37 | 37 | 0 | `shaders.conversions` 32, `shaders.random` 4, `shaders.functions` 1 |
| | | **162** | 162 | 0 | |

### 2.2 Against `14a8225c`

**TexVertex** is the same set: the 44 `uniform_api.value`, the 6
`info_query` and the 11 `uniform_api.random` numbers
(`0, 6, 11, 14, 22, 30, 32, 33, 55, 95, 96`), at the same arm (3.1).

**TexKind** 59 to 64:

| Case (`dEQP-GLES2.functional.shaders.random.`) | At `14a8225c` | At `f7b9a2229` |
|---|---|---|
| `texture.fragment.1` | TexKind (TK-B4) | fs: `Arithmetic` ("arithmetic other than +, -, * ...") |
| `texture.fragment.41` | TexKind (TK-D, every look-up dead) | fs: `FcLane` ("a `gl_FragColor` lane other than the varying's own lane or a constant") |
| `texture.fragment.108` | TexKind (TK-D) | no host refusal: both shaders compile and the program links |
| `texture.fragment.37` | FragCoordMediump (FC-G, a lone `Fneg`) | TexKind at the cube bias arm (TK-C): its `Fneg` was in a replaced store |
| `texture.fragment.{18,45,61}` | fs: `MixedPrecision` | TexKind, projection (TK-P1, TK-P2) |
| `texture.fragment.{73,75,102}` | fs: `TexCoord` | TexKind: `.73` bias (TK-B3), `.75` zero bias (TK-Z), `.102` projection (TK-P2) |
| `all_features.fragment.74` | fs: `Arithmetic` | TexKind, projection (TK-PA) |

3 left, 8 joined (7 from other texts, 1 from FragCoordMediump). The other
56 are the same cases.

**FragCoordMediump** 40 to 37:

| Case (`dEQP-GLES2.functional.shaders.random.`) | At `14a8225c` | At `f7b9a2229` |
|---|---|---|
| `comparison_ops.fragment.26`, `scalar_conversion.{fragment,combined}.26` | FragCoordMediump (FC-E6) | fs: `FsUniform` ("a mediump fragment shader uniform other than ...": the last store's mediump uniform read as an int) |
| `texture.fragment.37` | FragCoordMediump (FC-G) | TexKind (above) |
| `exponential.fragment.15` | fs: `Arithmetic` | FragCoordMediump at `alu16`'s catch-all, `Fexp2` of 4 lanes (FC-X) |

4 left, 1 joined. The 32 `shaders.conversions`,
`functions.misc.argument_eval_order_1_fragment`,
`scalar_conversion.{combined,fragment}.40` and `texture.fragment.88` are the
same cases at the same arms.

The "at `14a8225c`" texts of the joining cases are from the probe of that
commit's compiler on this run's programs (section 1), the "at `f7b9a2229`"
texts of the leaving cases from this run's `measure.tsv`.

### 2.3 The earlier measures (as written at `14a8225c`)

In this subsection "here" and "this tip" mean `14a8225c`, the fourth
measure. Its group names are those of that measure (TK-D, FC-E6 and FC-G
have no case left at `f7b9a2229`).

**At `7183f671`** (the third measure) the counts were the same, and so are
the case sets: the 50 `shaders.random.texture.fragment` numbers, the 11
`uniform_api.random` numbers (`0, 6, 11, 14, 22, 30, 32, 33, 55, 95, 96`),
the other random cases (`all_features.fragment.60`,
`comparison_ops.fragment.26`, `scalar_conversion.{fragment,combined}.{26,40}`),
the 6 `texture_functions`, the 4 `texture.mipmap.2d.bias`, the 32
`shaders.conversions` and `functions.misc.argument_eval_order_1` were
checked case by case against section 4's rows. The refusing site of every
case is the same arm (section 3; only the line numbers moved, by the 126
lines `26fa9b4b` added to `nir_fs.rs` before them). The two compiler commits
since `7183f671` moved no case in or out of the three texts.

**At `41be7d36`** (the second measure) the counts were the same too:
TexVertex 61, TexKind 59 and FragCoordMediump 40, with the same refusing
sites per case. TexKind and FragCoordMediump are the same case sets. This
was checked against that note's named cases (every `shaders.random` number,
`texture_functions`, `mipmap`) and its per-group counts.

TexVertex is the same set too, but that note's lists were wrong in two
places. Its TV-R1 / TV-R2 rows named `uniform_api.random.49` and `.78`. Its
11 random cases should instead have included `.55` and `.96`:

- **`.49` and `.78`:** a 2D or cube compare beside `bool` / `bvec3` and
  float-array compares. Their first refusal is the vertex shader's "an
  integer or boolean value" (at `41be7d36`, `7183f671` and `14a8225c`). They are not
  TexVertex cases.
- **`.55` and `.96`:** TexVertex at `nir.rs:7576` here, and the same text
  at `41be7d36` and `7183f671`.
  - `.55` is one 2D compare beside `ivec4`, `ivec3` and `ivec2` `==`
    compares.
  - `.96` is one cube compare beside an `ivec2` `==` and a float compare
    (an unused `mat2` and a second unused cube sampler).

  No earlier reference covered either shape. Both were drawn at `7183f671`
  as group TV-R4 (sections 4 and 5).

**At `349f989f`** (the first draw of this item, 159 cases) the TexVertex
and TexKind case sets are the same as here, case for case. FragCoordMediump
has one more case here:

- `shaders.random.scalar_conversion.combined.26`. Its fragment shader is
  that of `scalar_conversion.fragment.26` (FC-E6), its vertex shader writes
  constant varyings. At `349f989f` its first refusal was another text.
  Mesa drops the varyings (the fragment shader reads none of them after
  folding). The draw's `fs.fragment` (9 words) and `vs.position` (24 words)
  are word-for-word those of `deqp_texmiscres_fcm_rnd_cmp_ops`; only one
  uniform value in the FAU differs. So it joins FC-E6 with no new reference.

The commits from `349f989f` to `14a8225c` (train 2, train 3a, fsint, the
vsconst / vsuarr / vsunif steps, intval3/4/5 and the others) moved none of
the 159 cases and none of the earlier references to another text. They
moved one case in (above).
The first draw of this item expected the pending trains to move four pins
(`tk_rnd_cube_bias_dead2d`, `tk_rnd_proj_bias_comp` to `Arithmetic` by
lower-fsint, `fcm_rnd_cmp_ops` to `FsUniform` and `fcm_rnd_cube_bias_neg` to
`TexKind` by lower-mixprec3), measured on those branches' commits of the
time (`e8327e42`, `81b3ce19`, not on main). As landed on main (`4289bd9d` for fsint, train 2 `a27396fa`), the
four keep their texts at this tip. `refusals_pinned` passes with every
`REFUSED` entry unchanged.

**Against `ca7cdc52`** (the texmisc notes, 144 cases):

- **TexVertex** 60 to 61: `uniform_api.random.6` is new. It is a cube
  `compare_vec4` beside int, `bvec4`, `vec3` and struct `mat4` uniform
  compares, and its vertex varying program is 118 words.
- **TexKind** 42 to 59:
  - 18 are new: `shaders.random.all_features.fragment.60`,
    `shaders.random.texture.fragment.{1,6,13,14,29,66,70,76,77,81,119,123,132,139,143}`,
    `shaders.texture_functions.fragment.texture2dproj_vec{3,4}_bias`.
  - 1 left: `.55`.
  - Inflow from the lowerings since `ca7cdc52`: these cases met an earlier
    refusal before.
- **FragCoordMediump** 42 to 40: the 32 `shaders.conversions` and the
  function case are unchanged.
  - New: `shaders.random.scalar_conversion.combined.{26,40}`.
  - Left: `exponential.fragment.87`, `scalar_conversion.combined.68`,
    `scalar_conversion.fragment.68` and `texture.fragment.87`.

## 3. The measured refusing sites at `f7b9a2229`

### 3.1 TexVertex: one site, all 61

`src/shaderc/online/mali/nir.rs:7885` is the vertex walk's generic
`IrOp::Alu(a, s)` arm. It refuses a `Prec::Medium` operation that has an
operand lane of a `Kind::VsTex { medium: true }` look-up. These are the
`compare_vec4` harness's `fsub`, `fabs`, `flt` and `bcsel` of the fp16 texels.

The look-ups themselves (2D and cube at level 0) are taken. Every one of
the 61 is refused here, as at `14a8225c` and `7183f671` (`:7576` then),
`41be7d36` (`:6875`) and `349f989f` (`:6516`). The other two
`TexVertex` sites (`:8704` a reuse at another width, `:8712` a look-up
without a level) are reached by none of the 61.

### 3.2 TexKind: two sites

| Site | What it refuses | Cases |
|---|---|--:|
| `nir_fs.rs:9430` | the fallback `ir::Op::Tex` arm: `es100_tex()` other than `Tex2D`. The kind printed is `Tex2DBias` (a bias, with or without projection) in 29 cases and `Tex2DProj` (projection, no bias) in 28 | 57 |
| `nir_fs.rs:9221` | the mediump `textureCube` bias arm, `f.uniform_dword(bias).is_none()`: a cube bias that is not a uniform lane | 7 |

At `14a8225c` the two sites were `:9012` (54: `Tex2DBias` 32, `Tex2DProj`
22) and `:8803` (5). The split moved because the walk no longer meets the
dead look-ups (4.3): `.78` and `.99` are refused at their live projection
now, `.139` at its live cube look-up.

### 3.3 FragCoordMediump: three sites, all in `Fs::alu16` (`nir_fs.rs:4168`)

| Site | Condition | Cases |
|---|---|--:|
| `:4333` | `alu16`'s catch-all `_ =>`: `Fabs` of 2 lanes (12) or 4 lanes (5); `Fadd` of 1 lane (5) or 3 lanes (10) whose operand is not `lone16`, or whose width is odd (the `Fmul \| Fadd if w % 2 == 0` arm takes pairs only); `Fexp2` of 4 lanes (1, new) | 33 |
| `:4269` | the pair arm: neither half is a texel or a narrowed value (`own(p) \|\| own(q)` false) | 1 |
| `:4274` | the pair arm's second operand: a constant half beside a non-constant one | 3 |

At `14a8225c` these were `:4232` (33, with an `Fneg` of 1 lane where the
`Fexp2` is now), `:4168` (4) and `:4173` (3). The three FC-E6 cases left
`:4168` (now `:4269`) with their text. The other cases keep their arm,
`AluOp` and width.
`vec16_of`, `:4117`, `:4182`, `:4278`, `:4329` and `:12228` are reached by
none. Section 3.3 of the design guessed the pair arm or `vec16_of` for the
conversions. The measure shows that for 31 of the 32 conversion cases the
walk builds the int round trip and the narrowing, and then refuses the
**harness**: the `isOk` function's `abs(a - b)` (`Fabs`) and the subtraction
of an odd number of lanes. The int lanes are not what it refuses.

The text of the one `Fexp2` case is not about `gl_FragCoord` or a harness:
`alu16`'s catch-all is where any fp16 operation it has no arm for ends, and
`exp` of fp16 lanes is such an operation (FC-X, step TM2).

## 4. Every case in a step row

Step numbers 1-6 are `mali-deqp-texmisc.md` section 4 (`texmisc-lower-1..6`).
TM1 (from the measure at `349f989f`) and TM2 (new at this tip) are this
note's. "Refs" are the references a step must byte-match:

- `fm_` is `deqp_fmaloc_`;
- `tm_` is `deqp_texmisc_`;
- **bold** is this item's (`deqp_texmiscres_`).

### 4.1 The table

| Group | Step | Cases | Mechanism (one line) | Site | Refs | Top dEQP groups |
|---|---|--:|---|---|---|---|
| TV-2 | 1 | 14 | `vs_cmp_and`'s fp16 compare fold with texel operands: `FADD(.._IMM).v2f16` of the texel pair and a constant pair, `FMAX.v2f16 .abs` chain, one `FCMP_OR.v2f16.lt`, `S16_TO_S32`, `CSEL`, `FMA.f32 r, r, 0, r` | `nir.rs:7885` | `tm_tv_2d_compare` | `uniform_api.value` 12, `.info_query` 2 |
| TV-A | 1 | 22 | the same over three sampler-array look-ups joined by `FMAX` before one compare | `nir.rs:7885` | `tm_tv_2d_array_compare` | `uniform_api.value` 20, `.info_query` 2 |
| TV-C | 1 (TV1c) | 14 | the same after the unfolded constant-direction cube sequence (`CUBEFACE1 r0, 0x0, 0x0, 0x0` ...) | `nir.rs:7885` | `tm_tv_cube_compare` | `uniform_api.value` 12, `.info_query` 2 |
| TV-R1 | 1 | 6 | random 2D: both constant pairs immediates | `nir.rs:7885` | `tm_tv_rnd_2d` | `uniform_api.random.{0,14,22,30,32,95}` |
| TV-R2 | 1 (TV1c) | 2 | random cube sampler array, the other uniforms' compares in the same chain | `nir.rs:7885` | `tm_tv_rnd_cube_array` | `uniform_api.random.{11,33}` |
| TV-R3 | 1 (TV1c) | 1 | a single cube compare joined with int, `bvec4`, `vec3` and struct `mat4` compares (the vs16 M3/M4 uniform words beside the texels) | `nir.rs:7885` | **`tv_rnd_cube_mixed`** | `uniform_api.random.6` |
| TV-R4 | 1 (TV1, TV1c) | 2 | one texel compare beside `ivecN ==` compares (vsuarr VA1's select chain): a 2D look-up with `ivec4`/`ivec3`/`ivec2` compares, a cube look-up with an `ivec2` and a float compare | `nir.rs:7885` | **`tv_rnd_2d_ivec`**, **`tv_rnd_cube_ivec2`** | `uniform_api.random.{55,96}` |
| FC-A | 2 | 4 | scalar harness: a lone `Fadd` of the narrowed `I2f` lane and a uniform (`lone16` must accept the narrowed int lane) | `:4333` `Fadd` w=1 | `tm_fcm_int_to_float` | `conversions.{scalar,vector}_to_scalar` |
| FC-B | 2 | 12 | `Fabs` of two fp16 lanes in `alu16` (the harness's `abs(a - b)` as `.abs` on the `FCMP_OR`/`FMAX` source); `ftrunc` and `F16_TO_S32` forms of the round trip | `:4333` `Fabs` w=2 | `tm_fcm_ivec2_to_vec2`, `tm_fcm_int_bool_to_vec2`, `tm_fcm_int_to_mat2` | `conversions.{vector_to_vector,vector_combine,scalar_to_vector,scalar_to_matrix,matrix_combine}` (`*vec2`, `*mat2`) |
| FC-C | 2 | 10 | an odd width (3) in `alu16`: a pair plus a lone lane (`FADD.v2f16 r0, r0^, u.neg` and `FADD.v2f16 r1, r1^.h00, u.neg.h00`), the two compare masks joined by `LSHIFT_AND.v2i16` | `:4333` `Fadd` w=3 | **`fcm_ivec3_to_vec3`**, **`fcm_bool_ivec2_to_vec3`**, **`fcm_int_to_mat3`** | `conversions.*_to_vec3`, `*_to_mat3` |
| FC-D | 2 | 5 | `Fabs` of four lanes: two pair harnesses, three `LSHIFT_AND.v2i16` | `:4333` `Fabs` w=4 | **`fcm_ivec4_to_vec4`** | `conversions.*_to_vec4`, `ivec4x4_to_mat4` |
| FC-E | 2 | 1 | `mat4(int)`: the pair of a zero half and a narrowed `ftrunc` lane (`MKVEC.v2i16 r1, 0x0.h0, r0.h0`, `U16_TO_U32`) is refused before it is built | `:4269` | **`fcm_int_to_mat4`** | `conversions.scalar_to_matrix.int_to_mat4` |
| TK-P1 | 3 | 7 | projection of a varying read whole: `FRCP.f32` of `.z`/`.w`, two `FMA.f32 .. 0x0.neg`, `2d.computed` | `:9430` `Tex2DProj` | `fm_tk_proj_vec3`, `fm_tk_proj_vec4`, `fm_tk_rnd_proj`, `tm_tk_rnd_proj_swizzle` | `texture_functions.texture2dproj_vec{3,4}`, `random.texture.{18,19,23,56,131}` |
| TK-P2 | 3 | 18 | projection of a built or computed coordinate: fp16 sum or `FMA.v2f16` (or fp32 products or differences beside an int lane), `F16_TO_F32`, then TK-P1; a constant lane `true` makes the reciprocal itself a coordinate lane (`.61`, `.123`); 4 of them (`.34`, `.102`, `.115`, `.144`) also hold a dead cube look-up | `:9430` `Tex2DProj` | `tm_tk_rnd_proj_sum`, **`tk_rnd_proj_mul`**, **`tk_rnd_proj_const_lane`**, **`tk_allf_proj_fma`**, **`tk_rnd_proj_sub_int`** | `random.texture.{34,45,61,69,80,91,94,97,98,102,115,119,123,132,136,142,144}`, `random.all_features.60` |
| TK-DP | 3 | 2 | a dead bias look-up first, which the walk now skips; the live look-up is a projection of an fp16 sum (`2d.computed`) | `:9430` `Tex2DProj` | **`tk_rnd_bias_dead_proj`** | `random.texture.{78,99}` |
| TK-PA | 3, then the arithmetic family's `atan` | 1 | `atan(texture2DProj(a, b))`: TK-P1's look-up (`.wait1`), then Mesa's fp16 `atan` kernel on the two texel pairs (`FRCP.f16`, `FCMP_OR.v2f16.ge`, `CSEL.v2u16`, six `FMA.v2f16` each, `MUX.v2i16`, the sign by `LSHIFT_AND`/`LSHIFT_OR.v2i16`) | `:9430` `Tex2DProj` | **`tk_allf_proj_atan`** | `random.all_features.74` |
| TK-B1 | 4 | 5 | 2D bias of a uniform or a varying read whole: the 8.8 pack (`FMA.f32.clamp_m1_1` by 1/16, `FMA.f32` by 4096, `F32_TO_S32.rtz`, `U16_TO_U32`), `2d.computed_bias` | `:9430` `Tex2DBias` | `fm_tk_bias_uniform`, `fm_tk_bias_varying` | `texture_functions.texture2d_bias`, `texture.mipmap.2d.bias.*` 4 |
| TK-B2 | 4 | 2 | projection **and** bias: TK-P1's divide, then TK-B1's pack as the third staging word | `:9430` `Tex2DBias` | **`tk_proj_vec3_bias`**, **`tk_proj_vec4_bias`** | `texture_functions.texture2dproj_vec{3,4}_bias` |
| TK-B3 | 4 | 14 | random 2D bias (computed coordinate, folded constant bias as a FAU word, `b * b` or `b + b` in fp16 before the pack); 3 of them (`.73`, `.125`, `.127`) also hold dead cube look-ups | `:9430` `Tex2DBias` | `fm_tk_rnd_bias`, `tm_tk_rnd_bias_fragcolor`, **`tk_rnd_bias_sum_dead_cubes`** | `random.texture.{7,13,14,17,31,48,59,63,66,73,84,124,125,127}` |
| TK-B4 | 4 | 5 | random projection with bias: a varying read whole or a computed coordinate, a bias sum or constant | `:9430` `Tex2DBias` | **`tk_rnd_proj_bias_whole`**, **`tk_rnd_proj_bias_comp`** | `random.texture.{6,29,76,81,143}` |
| TK-Z | **TM1** | 3 | a bias that folds to `0.0` (`float(bool(b))` of a constant 0, `float(false) * x`, `float(e) - float(true)`): Mesa's look-up is the plain `2d.computed`, no bias word; `.26` and `.75` also have a dead cube look-up and an all-constant coordinate (`MOV.i32 r0, u2.w0` / `r1, u2.w1`; in `.75` the projection is folded into it) | `:9430` `Tex2DBias` | **`tk_rnd_bias_zero`**, **`tk_rnd_bias_zero_dead_cube`** | `random.texture.{26,70,75}` |
| TK-C | 5 | 7 | cube with a computed bias (a varying, a sum, `x + 0.75`, `x * x`): the cube sequence (constant `1.0` / `-3` direction lanes as FAU words), the 8.8 pack, `cube.computed_bias`; `.37`, `.77` and `.139` hold replaced stores or a dead 2D look-up first, which the walk skips | `:9221` | `fm_tk_cube_bias`, `tm_tk_rnd_cube_bias`, **`tk_rnd_cube_bias_const`**, **`tk_rnd_cube_bias_dead2d`**, **`fcm_rnd_cube_bias_neg`** | `texture_functions.texturecube_bias`, `random.texture.{37,52,77,121,139,147}` |
| FC-F | 6 | 3 | random: `S32_TO_F32` of an int uniform or a highp lane beside a constant half (`MKVEC.v2i16 r1, u4.w0.h0, r1^.h0`) | `:4274` | `tm_fcm_rnd_int_lanes`, **`fcm_rnd_conv_const`** | `random.scalar_conversion.{combined,fragment}.40`, `random.texture.88` |
| FC-H | 6 | 1 | the function call's int arithmetic behind a scalar harness | `:4333` `Fadd` w=1 | `tm_fcm_eval_order` | `functions.misc.argument_eval_order_1` |
| FC-X | **TM2** | 1 | `exp` of a vec4 of two `ftrunc` lanes and two zeros: `FROUND.f32.rtz`, `MKVEC.v2i16 r, 0x0.h0, r.h0`, `FMA.v2f16` by a FAU word (log2 e), then per lane the fp32 kernel `F16_TO_F32`, `FMA_RSCALE.f32`, `F32_TO_S32`, `FEXP.f32`, and `V2F32_TO_V2F16` per pair | `:4333` `Fexp2` w=4 | **`fcm_rnd_exp_int_lanes`** | `random.exponential.15` |
| | | **162** | | | | |

The 4 joining cases without a reference of their own, from their scratch
draws at this tip:

- `.18`: `texture2DProj(a, b)` of a `vec3` varying read whole. Its 7
  instructions up to and with `TEX_SINGLE` are those of `fm_tk_proj_vec3`,
  operand for operand (TK-P1).
- `.61`: `texture2DProj(a, vec3(c, true, b))`, the expression of
  `tk_rnd_proj_const_lane`'s case `.123`. Here both `c` and `b` are
  varyings, so the one `FMA.f32` reads a register where `.123` reads a FAU
  word (TK-P2).
- `.102`: `texture2DProj(a, vec3(-13, d, c) + b)` after a dead cube
  look-up: `V2F32_TO_V2F16`, `FADD_IMM.v2f16`, `FADD.v2f16`, three
  `F16_TO_F32` and the divide: the pattern of `tm_tk_rnd_proj_sum` (TK-P2).
- `.75`: `fs.fragment` is, word for word in its mnemonics and operands,
  that of `tk_rnd_bias_zero_dead_cube` (two FAU coordinate words, the plain
  `2d.computed`); only the FAU values differ (TK-Z).

### 4.2 Per step

| Step | Cases (at `14a8225c`) | Groups | Text |
|---|--:|---|---|
| 1 `texmisc-lower-1` (TV1, TV1c) | 61 (61) | TV-2 14, TV-A 22, TV-C 14, TV-R1 6, TV-R2 2, TV-R3 1, TV-R4 2 | TexVertex |
| 2 `texmisc-lower-2` (FC1) | 32 (32) | FC-A 4, FC-B 12, FC-C 10, FC-D 5, FC-E 1 | FragCoordMediump |
| 3 `texmisc-lower-3` (TK1 projection, TK2) | 28 (21) | TK-P1 7, TK-P2 18, TK-DP 2, TK-PA 1 | TexKind |
| 4 `texmisc-lower-4` (TK1 bias) | 26 (30) | TK-B1 5, TK-B2 2, TK-B3 14, TK-B4 5 | TexKind |
| 5 `texmisc-lower-5` (TK3) | 7 (6) | TK-C 7 | TexKind |
| 6 `texmisc-lower-6` (FC2) | 4 (8) | FC-F 3, FC-H 1 | FragCoordMediump |
| **TM1** | 3 (2) | TK-Z 3 | TexKind |
| **TM2** (new) | 1 (0) | FC-X 1 | FragCoordMediump |
| fmaloc T1 (train 4) | 0 | none as a first refusal; T1's cube sequence and `cube_dir_measured` are a dependency of TK-C and TV1c | |
| | **162** (160) | | |

- Step 3 grew by 7: the 5 joining projections and TK-DP's 2, which were
  "step 4 then 3" while the walk still met their dead bias look-up.
- Step 4 shrank by 4: TK-DP's 2 went to step 3, TK-D's 2 left the text,
  `.1` left, `.73` joined.
- Step 6 shrank by 4: FC-E6's 3 left to the mediump-uniform text, FC-G's
  `.37` is a step 5 case now.

### 4.3 What Mesa does with the look-ups

The `TEX_SINGLE` modes of the 64 TexKind cases' `fs.fragment` (scratch
draws: 57 at the earlier tips, 7 here):

| Mode | Cases | Refused as |
|---|--:|---|
| `2d.computed` | 31 | `Tex2DProj` 28, `Tex2DBias` 3 (TK-Z) |
| `2d.computed_bias` | 26 (the 4 `texture.mipmap` ones `.wait1`) | `Tex2DBias` 26 |
| `cube.computed_bias` | 7 | the cube bias arm 7 |

- **Dead look-ups:** at `14a8225c` the walk's first refused look-up was not
  Mesa's live one in 12 cases. The tree now has `live_values`
  (`nir_fs.rs`, from mixprec2 M2-1 `e14f06ffb`): a replaced `gl_FragColor`
  store and what only it reads are dead before the walk. At this tip every one of the 64 is refused at the
  look-up Mesa keeps. The design's TK1 part 3 (a liveness pass before the
  refusing arms) is therefore not a step of its own any more. The 13 cases
  with a dead look-up beside the live one are `.26`, `.34`, `.73` (two),
  `.75`, `.77`, `.78`, `.99`, `.102`, `.115`, `.125`, `.127`, `.139` and
  `.144`.
- **Zero bias (TM1):** a bias Mesa folds to `0.0` gives `2d.computed`, a
  plain look-up with no bias word. The walk must take a constant-zero bias
  as `Tex2D`/`Tex2DProj`, not pack it.

## 5. The references

Drawn with `tools/mali/deqp_ref.sh <vert> <frag>
tools/mali/testdata/deqp_texmiscres_<shape> --instrument shim`. This is Mesa
26.2.1's gallium panfrost on drm-shim, one 64x64 draw with
`--uniform-values`.

- **Shim build:** `drm_shim_ref.sh build` from
  `$CONNECTED_DEPS_DIR/downloads/mesa-26.2.1.tar.xz`, with
  `LLVM_DIR=/usr/lib/llvm-21` (this host).
- **Shim check:** it reproduces
  `deqp_texmisc_tk_rnd_bias_fragcolor.expect.json` byte for byte.
- **`.nir.sha`:** from `tools/mali/nir_refs.sh 'deqp_texmiscres_*'`, each
  at `--uniform-values`. The first draw wrote 21 with 0 errors; the draw at
  `7183f671` wrote TV-R4's 2 and left the other 21 unchanged.
- **Recheck at `7183f671`:** a fresh shim build redrew all 21 earlier
  references byte for byte (`expect.json`), as at `41be7d36`.
- **At `14a8225c`:** not redrawn.
- **At `f7b9a2229`:** the shim was built again on this host
  (`$CONNECTED_DEPS_DIR/mesa-shim`, from the tarball of
  `third_party/mesa-26.2.1/UPSTREAM`). It reproduces
  `deqp_texmisc_tk_rnd_bias_fragcolor.expect.json` and all 23 earlier
  `deqp_texmiscres_*.expect.json` byte for byte. The 4 new references were
  drawn with it, and `nir_refs.sh` wrote their 4 `.nir.sha` with 0 errors.
- **Pairs:** verbatim from the measure's `programs/`. Each `.license` names
  the case.

| Reference `deqp_texmiscres_*` | Case (`dEQP-GLES2.functional.`) | FS words | Group | Mesa's words that matter |
|---|---|--:|---|---|
| `tv_rnd_2d_ivec` | `uniform_api.random.55` | 41 (vs.varying 36) | TV-R4 | vs.varying: `TEX_SINGLE.slot0.reserved.16.2d.zero` at `@r4:r5` (the constant coordinate as two `MOV.i32 .., 0x0`), the texel compare as two `FADD_IMM.v2f16` and three `FMAX.v2f16 .abs`, one `FCMP_OR.v2f16.lt.m1` and `S16_TO_S32`; the `ivecN ==` compares as `ICMP_OR`/`ICMP_AND.u32.eq.m1` of FAU words against byte-lane immediates (`0x7060504.b1`), every mask joined by `LSHIFT_AND.i32`, then `CSEL.u32.eq .. 0x3F800000` and `FMA.f32 r0, r0^, 0x0, r0^`. The fragment shader repeats the compares (`2d.computed`) |
| `tv_rnd_cube_ivec2` | `uniform_api.random.96` | 36 (vs.varying 33) | TV-R4 | vs.varying: the unfolded constant-direction cube sequence (`CUBEFACE1 r0, 0x0, 0x0, 0x0`, `FRCP.f32`, `CUBEFACE2_V9`, `CUBE_SSEL`/`CUBE_TSEL`, two `FMA.f32.clamp_0_1`, `MUX.i32.bit`), `TEX_SINGLE.slot0.reserved.16.cube.zero`, the texel compare as in TV-2; the `ivec2 ==` as `ICMP_OR`/`ICMP_AND.u32.eq.m1`; the float compare in fp16 (`FADD.v2f16 r2, u6.w1.h00, ..`, `FCMP_OR.v2f16.lt.m1 .abs`); the masks joined by `LSHIFT_AND.v2i16` |
| `tv_rnd_cube_mixed` | `uniform_api.random.6` | 10 (vs.varying 118) | TV-R3 | `TEX_SINGLE...16.cube.zero` at the constant direction, the texel compares in one `FMAX` chain with the int, `bvec4`, `vec3` and `mat4` member compares |
| `tk_proj_vec3_bias` | `shaders.texture_functions.fragment.texture2dproj_vec3_bias` | 18 | TK-B2 | `FRCP.f32 r3` (w), two `FMA.f32`, the pack from `r0` (`clamp_m1_1` by `u2.w0`, by `u2.w1`, `F32_TO_S32.rtz`, `U16_TO_U32`), `MOV.i32 r4..r6`, `2d.computed_bias @r4:r5:r6` |
| `tk_proj_vec4_bias` | `...texture2dproj_vec4_bias` | 15 | TK-B2 | the same, the divisor `r2`, staging in place `@r0:r1:r2` |
| `tk_rnd_proj_mul` | `shaders.random.texture.fragment.119` | 18 | TK-P2 | fp32: `F32_TO_S32.rtz`, `IADD.s32 .. u2.w0`, `S32_TO_F32` (the int lane), three `FMA.f32` products, `FRCP.f32`, `2d.computed` |
| `tk_rnd_proj_const_lane` | `.123` | 12 | TK-P2 | the constant lane `true` folded: `FRCP.f32` of the varying, one `FMA.f32 r1, u2.w0, r0`, the coordinate `@r2:r3` |
| `tk_allf_proj_fma` | `shaders.random.all_features.fragment.60` | 25 | TK-P2 | three varyings narrowed, `MKVEC.v2i16 r5, r1.h1, r2.h0`, two `FMA.v2f16` (`.h10` / `.h11` swizzles), three `F16_TO_F32`, `FRCP.f32`, `2d.computed` |
| `tk_rnd_bias_zero` | `.70` | 11 | TM1 | `FRCP.f32`, one `FMA.f32`, `MOV.i32 r1, 0x0` (the folded `false` lane), `2d.computed` (no bias) |
| `tk_rnd_bias_zero_dead_cube` | `.26` | 9 | TM1 | no cube; the all-constant coordinate as FAU words `MOV.i32 r0, u2.w0` / `r1, u2.w1`, `2d.computed` |
| `tk_rnd_bias_dead_proj` | `.99` | 19 | TK-DP | the bias look-up dropped; `FADD_IMM.v2f16 #0x3C003C00`, `FADD.v2f16 .. u2.w0`, three `F16_TO_F32`, the projection, `2d.computed` |
| `tk_rnd_proj_bias_whole` | `.81` | 19 | TK-B4 | the bias `FADD.f32 r0, r1^, r0^` (c + b), the projection of the `vec4` varying, the pack, `2d.computed_bias` |
| `tk_rnd_proj_bias_comp` | `.76` | 25 | TK-B4 | `S32_TO_F32 u2.w0`, fp32 subtractions of the coordinate, `FRCP.f32`, the bias `b + 8.25` in fp16 (`FADD.v2f16 .. u2.w1`, `F16_TO_F32`), the pack, `2d.computed_bias` |
| `tk_rnd_cube_bias_const` | `.77` | 27 | TK-C | the dead 2D look-up dropped; `CUBEFACE1 r2, r1, 0x3F800000, u2.w1` (constant lanes 1.0 and -3), the bias `b + 0.75` in fp16, the pack, `cube.computed_bias` |
| `tk_rnd_cube_bias_dead2d` | `.139` | 31 | TK-C | the dead 2D projection dropped; the fp16 direction difference (`MKVEC.v2i16` of uniform halves, `FADD.v2f16 .neg`), `CUBEFACE1 .. u3.w1`, the bias `2.25 - c`, the pack, `cube.computed_bias` |
| `tk_rnd_proj_sub_int` | `.45` | 15 | TK-P2 | `S32_TO_F32 r0, u2.w0` (the int uniform lane), `FADD_IMM.f32 r1, r3^, #0xBF800000` and `FADD.f32 r0, r2^, r0^.neg` (fp32 differences), `FRCP.f32`, the constant lane as `FMA.f32 r2, u2.w1, r0, 0x0.neg`, `2d.computed` |
| `tk_allf_proj_atan` | `shaders.random.all_features.fragment.74` | 45 | TK-PA | the projection of the `vec3` varying, `IADD_IMM.i32 r2, 0x0, #0x20001800`, `2d.computed.wait1`; then per texel pair `FRCP.f16` twice, `MKVEC.v2i16`, `FCMP_OR.v2f16.ge.m1 .. 0x3C000000.h11, r.abs`, `CSEL.v2u16.eq`, six `FMA.v2f16` (the polynomial's FAU words `u2.w0`..`u4.w0`), `MUX.v2i16 .. u4.w1`, `FADD.v2f16 .abs`, and the sign by `LSHIFT_AND.v2i16` / `LSHIFT_OR.v2i16` with `u5.w0` / `u5.w1` |
| `tk_rnd_bias_sum_dead_cubes` | `.73` | 22 | TK-B3 | both cube look-ups dropped; `V2F32_TO_V2F16`, `FADD_IMM.v2f16 #0xC2000000` (the coordinate), the bias `FADD.v2f16 r2, r2^.h00, r2^.h00` (`b + b`), `F16_TO_F32`, the pack, `2d.computed_bias @r4:r5:r6` |
| `fcm_ivec3_to_vec3` | `shaders.conversions.vector_to_vector.ivec3_to_vec3_fragment` | 35 | FC-C | `V2F32_TO_V2F16`, `FMA.v2f16 * 0x3C03` for the pair and `FMA.v2f16 r1, r2^.h00, r1^` for the third lane, three `F16_TO_S32.rtz` / `S32_TO_F32` / narrowing, the harness as a pair and a `.h00` lane, `LSHIFT_AND.v2i16` twice, `MUX.v2i16` |
| `fcm_bool_ivec2_to_vec3` | `...vector_combine.bool_ivec2_to_vec3_fragment` | 32 | FC-C | the `ftrunc` form (`F16_TO_F32`, `FROUND.f32.rtz`, narrowing) for both int lanes, the bool lane `FCMP_OR.v2f16.ne.f1`, the width-3 harness |
| `fcm_int_to_mat3` | `...scalar_to_matrix.int_to_mat3_fragment` | 26 | FC-C | `ftrunc` form, `U16_TO_U32` / `MKVEC.v2i16 0x0.h0` columns, seven `FMAX.v2f16` (`.abs` of the column distances and of FAU words), one `FCMP_OR.v2f16.ge.f1` |
| `fcm_ivec4_to_vec4` | `...vector_to_vector.ivec4_to_vec4_fragment` | 40 | FC-D | two `V2F32_TO_V2F16`, two `FMA.v2f16`, four round-trip lanes, two pair harnesses, three `LSHIFT_AND.v2i16` |
| `fcm_int_to_mat4` | `...scalar_to_matrix.int_to_mat4_fragment` | 33 | FC-E | `ftrunc` form, `MKVEC.v2i16 r1, 0x0.h0, r0.h0` + `U16_TO_U32`, four `FADD.v2f16` column distances, `FMAX.v2f16` tree with FAU `.abs` words, two `FCMP_OR.v2f16.ge.m1` |
| `fcm_rnd_cmp_ops` | `shaders.random.comparison_ops.fragment.26` | 9 | FC-E6 | everything folded: `MKVEC.v2i16 r0, u2.w0.h0, u2.w1.h0`, `FADD.v2f16 r0, u3.w0, r0^.neg`, `FADD_IMM.v2f16 #0x48804000` |
| `fcm_rnd_conv_const` | `shaders.random.scalar_conversion.fragment.40` | 13 | FC-F | `S32_TO_F32 r1, u2.w0`, narrowing, `MKVEC.v2i16 r1, u4.w0.h0, r1^.h0`, three `FMA.v2f16` |
| `fcm_rnd_cube_bias_neg` | `shaders.random.texture.fragment.37` | 29 | TK-C (was FC-G) | `FMA.v2f16 r0, u2.w1, u2.w0, r0^.neg` (the fp16 negation folded into an FMA), the cube sequence of a computed direction, the bias `x * x` fp32, the pack, `cube.computed_bias` |
| `fcm_rnd_exp_int_lanes` | `shaders.random.exponential.fragment.15` | 32 | FC-X | `FROUND.f32.rtz` of the two varyings, `FADD.f32 r.h0` narrowing, `MKVEC.v2i16 r, 0x0.h0, r^.h0`, `FMA.v2f16 r, r^, u2.w0, 0x0.neg`; per lane `F16_TO_F32`, `FMA_RSCALE.f32 .. 0x3F800000, 0x0.neg, r3` (`r3` = `u2.w1`), `F32_TO_S32`, `FEXP.f32`; `V2F32_TO_V2F16` per pair |

All 27 are refused at the tip (`tests/mali_deqp_e/mali_deqp_texmiscres.rs` `REFUSED`;
`LOWERED` and `DIFFERS` are empty): 25 with their case's text of the three,
`fcm_rnd_cmp_ops` with the mediump-uniform text its case has now (its group
FC-E6 has no case left in section 4; the reference stays as the byte
target of that case), and `fcm_rnd_cube_bias_neg` with TexKind. Together
with the 17 `deqp_texmisc_*` and the 7 `deqp_fmaloc_tk_*`, every group of
section 4 has a reference.

## 6. Dependencies and order

| Order | Step | Cases | Needs | Can start |
|--:|---|--:|---|---|
| 1 | **1** TV1 / TV1c | 61 | `intval-vs16` M4, **landed** (`vsapi_mat2` is byte-equal in `tests/mali_deqp_e/mali_deqp_unitype.rs`, `nir.rs` `vs_cmp_and`): extend its fold to `VsTex { medium }` operands at `nir.rs:7885`. TV1c also needs a constant-direction cube sequence in the vertex walk that is not folded. TV-R3 needs vs16's uniform words beside it, and TV-R4 needs vsuarr VA1's `ivecN ==` select chain (landed, `00ec223e`) beside it. 21 `_both` cases also need their fragment partner (fclane / TexCoord, `mali-deqp-texmisc.md` 1.1) | now (`src/shaderc/online/mali/**` is held by the trains) |
| 2 | **2** FC1 | 32 | `alu16` arms for `Fabs` (2 and 4 lanes), an odd width (3 = pair + lone lane), `lone16` of a narrowed `I2f`/`Ftrunc` lane, the zero-half pair (`:4269`) for `mat4`. Smallest first: `tm_fcm_int_to_float`, then widths 2, 3 and 4. 3 bool-lane cases need `intval-rest`'s `i2b` (landed in train 1) | now |
| 3 | **3** and **4** (one look-up session) | 28 + 26 | the liveness pass is in place (4.3). The projection divide first (28, the larger half now), then the 8.8 pack for D2 (`LodMode::ComputedBias` for `dim: D2`). TK-P2's computed coordinates use fmaloc's `coord_lane` sums; the int lanes of `.45`, `.98` and `.119` are intval. TK-PA's case meets the arithmetic family's `atan` after its look-up (expected, not measured) | after step 2 or beside it (different functions of `nir_fs.rs`) |
| 4 | **TM1** | 3 | step 4's bias arm: a constant-zero bias is a plain look-up; `.75` also needs step 3's projection of constants folded | with steps 3 and 4 |
| 5 | **5** TK3 | 7 | step 4's pack on `cube.computed_bias`; fmaloc T1's cube sequence for computed directions (train 4) | after step 4 and T1 |
| 6 | **6** FC2 | 4 | step 2; `opform`/`mixprec` uniform halves (FC-F) | after step 2 |
| 7 | **TM2** | 1 | an `alu16` arm for `Fexp2`: the fp32 `exp` kernel of the arithmetic design (`mali-arith-lowering.md`, A1b) per fp16 lane, between `F16_TO_F32` and `V2F32_TO_V2F16`; the zero-half pair of step 2 (FC-E) for its `MKVEC` | after step 2 |

Forecast (HOST-ONLY: first refusals removed from these three texts; a case
can meet a later refusal): step 1, 61; step 2, 32; steps 3+4+TM1, 57; step
5, 7; step 6, 4; TM2, 1. Of the pinned references, these become
byte-compare targets:

- step 1: the 5 `tm_tv_*`, `tv_rnd_cube_mixed`, `tv_rnd_2d_ivec` and
  `tv_rnd_cube_ivec2`;
- step 2: the 4 `tm_fcm_*` conversion references and the 5 `fcm_*`
  conversion references of this item;
- steps 3/4/TM1: 13 `tk_*` here (`tk_allf_proj_atan` only together with
  the `atan` kernel), 6 `tm_tk_*` and the 6 2D `fm_tk_*`;
- step 5: `fm_tk_cube_bias`, `tm_tk_rnd_cube_bias`, the 2 `tk_rnd_cube_*`
  and `fcm_rnd_cube_bias_neg`;
- TM2: `fcm_rnd_exp_int_lanes`.

**The pins and the trains.** Two pins had moved when `a263c846b` landed,
which updated them in the same commit: `fcm_rnd_cmp_ops` to the mediump-uniform
text and `fcm_rnd_cube_bias_neg` to TexKind. The other 21 earlier pins keep
their texts at this tip, and the 4 new ones are pinned with theirs.
Three finished results had not landed when this was measured
(lower-train-3 `ae2fe717c`, lower-vsuniarr `d5c762215`, lower-mixprec3
`9ce264f3b`); they were not measured here. Whichever train moves a pin
updates its `REFUSED` entry in the same commit. Re-measure before starting
steps 5, 6 and TM2: they are small and their random cases move with every
train (2.2).

## 7. What this note does not know

- The words of a lowering at an odd fp16 width beyond the three FC-C
  references (`vec2_ivec2_float_float_int_bool_bool_to_mat3` and
  `float_bvec4_ivec2_bool_bool_to_mat3` mix bool, float and int lanes): draw
  them if the step's words differ.
- The two `uniform_api.random` TexVertex cube arrays and `random.6` carry
  vs16 uniform shapes (struct `mat4`, `bvec4`): whether TV1 finishes them
  alone depends on those arms.
- The TV-R4 cases are "both" programs: their fragment shaders repeat the
  compares, and they are refused too. With a trivial vertex shader in a
  scratch probe at `14a8225c`, `.55`'s fragment shader gave the FcLane text
  ("a `gl_FragColor` lane other than the varying's own lane or a
  constant") and `.96`'s gave TexCoord (the cube look-up at a constant
  direction). This was not probed again at `f7b9a2229`. So step 1 alone is
  not forecast to finish them.
- What the cases that left meet after their new first refusal, and what
  each case meets after its step: the measure gives first refusals only.
- The group of each of the 56 + 36 cases that stayed in TexKind and
  FragCoordMediump is the one of the earlier draws; their refusing site
  and kind were measured again here and agree with it, their Mesa words
  were not drawn again (the programs are the same dEQP sources and Mesa is
  the same 26.2.1).
- Counts are HOST-ONLY first refusals at `f7b9a2229`, never a render
  verdict.
