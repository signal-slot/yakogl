<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P: the dEQP-GLES3 texture.shadow not-pass lines (T-SHADOW), sub-causes and fix designs

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `ad2b5ed`, `93bca01`, `da14d65e`, `d7b2cf8b`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

> Status update, 2026-12-10, read at `9fc92e5a`: the fix section 4 designs
> has landed. `cc7e87483` wrote Mesa's gather sampler for the native 2D
> array's descriptor alone, and `66d2faafe` wrote it for every texture type
> and made every gather read it, so G-POINT and G-MIP are fixed on the
> host. Sections 1, 3 and 4 say so. Nothing is measured: no AM62P slice
> under `tools/cts/log/` names a `texture.shadow` case at a build carrying
> `66d2faafe`, and the board run of section 6 is still to come.

The AM62P `texture.shadow` not-pass lines (T-SHADOW): 198 lines at
`b25997e4` (192 Fail, 6 QualityWarning) by target and filter, the PCF gather
that reads the texture's sampler words instead of a gather sampler, the fix
designs and the expected result per row. Design only, nothing run.

Plan #400, item design-shadow. This is host-only reading at `7183f671`
(2026-11-29). There was no board run and no source change. Every
`file:line` below refers to that tree unless another commit is named; the
files cited (`src/pvr`, `src/shaderc`, the tests, the TSV, the tree file
and the two design notes) are the same at `e1d3d776`.

This text replaces the note's first version (`da0b914a`, 2026-11-28),
which split the 288 lines of `ad2b5ed` into SH-1 to SH-4 and called all of
them fixed on the host. The board's row-39 run at `b25997e4` contradicts
that for the mipmap filters; section 7 maps the old ids to the causes here.

The case list is cause T-SHADOW of
`python3 -I tools/cts/am62p-notpass-causes.py <(git show 4dcca78ac:docs/es3/am62p-gles3-notpass.tsv)`.
At `7183f671` that row is **198 lines: 192 `Fail` and 6 `QualityWarning`**.
They come from row 39 of `tools/cts/am62p-gles3-tree.txt`, which the TSV
header says was last measured at build `b25997e4`, run 2026-11-28
(`0ddd88e3`).

The plan item names 288 lines. That was the T-SHADOW row before
`0ddd88e3`, measured at `ad2b5ed`: 108 `Fail` (2d_array) and 180
`QualityWarning` (2d 90, cube 90). Section 2.3 gives the move from 288 to
198. A later board run changes the counts again; the rule of section 2.1
is meant to be applied to the new list.

Sources read:

- dEQP: `modules/gles3/functional/es3fTextureShadowTests.cpp` of VK-GL-CTS
  `93bca01`.
- Mesa 26.2.1 (`da14d65e`), `src/imagination/`: `vulkan/pvr_arch_sampler.c`,
  `pco/pco_nir_tex.c`, `pco/pco_trans_nir.c`.
- The design as built: `docs/notes/pvr-pcf.md`, `docs/es3/pvr-2darray.md`
  section 7.

## 1. Result in short

| sub-cause | family | filter | verdict | lines | status at `9fc92e5a` |
|---|---|---|---|---:|---|
| A-STACK | 2d_array | nearest, linear, linear_mipmap_nearest | Fail | 54 | **fixed at `02c5c9af`** (native 2D array by default); host only, not yet measured on the board |
| A-STACK + G-POINT | 2d_array | nearest_mipmap_nearest | Fail | 18 | **fixed at `66d2faafe`** over `02c5c9af`; host only, not yet measured on the board |
| A-STACK + G-MIP | 2d_array | nearest_mipmap_linear, linear_mipmap_linear | Fail | 36 | **fixed at `66d2faafe`** over `02c5c9af`; host only, not yet measured on the board |
| G-POINT | 2d | nearest_mipmap_nearest | Fail | 18 | **fixed at `66d2faafe`**; host only, not yet measured on the board |
| G-POINT + G-MIP | 2d | nearest_mipmap_linear | Fail 12, QualityWarning 6 | 18 | **fixed at `66d2faafe`**; host only, not yet measured on the board |
| G-MIP | 2d | linear_mipmap_linear | Fail | 18 | **fixed at `66d2faafe`**; host only, not yet measured on the board |
| G-MIP | cube | nearest_mipmap_linear, linear_mipmap_linear | Fail | 36 | **fixed at `66d2faafe`**; host only, not yet measured on the board |
| **total** | | | 192 Fail, 6 QualityWarning | **198** | every line fixed on the host (`02c5c9af`, `66d2faafe`); none measured on the board |

The three causes:

- **A-STACK**: on the stacked 2D-array image the look-up clamps T into the
  layer, so `GL_REPEAT` on T is lost. All 108 2d_array lines have it at
  `b25997e4`. Native arrays (`02c5c9af`) remove it.
- **G-POINT**: the per-texel compare gathers its four texels through the
  texture's **own** sampler words. With a NEAREST minification filter those
  words say POINT, and Mesa never gathers through a POINT sampler: it
  builds a separate gather sampler that is always LINEAR.
- **G-MIP**: the same gathers, with a `*_MIPMAP_LINEAR` filter. The own
  sampler words then have `mipfilter` set, which Mesa's gather sampler
  always clears.

G-POINT and G-MIP are one defect with one fix (section 4): give each
descriptor Mesa's gather sampler words and make the gathers read them.
**Landed at `66d2faafe`** (`cc7e87483` did the native 2D array's descriptor
alone). The fix needs no `src/gl` change.

G-POINT and G-MIP are **read from the code and from the board's pass/fail
pattern; they are not measured**. Section 3.3 shows that the pattern fits
every one of the 18 family-by-filter rows, and section 3.4 says what
remains unexplained.

Expected on the board with the default switches, if the reading holds:
144 lines (2d 54, cube 36, 2d_array 54) at a build that holds `02c5c9af`
and not `66d2faafe`. After `66d2faafe`: 0 `Fail`; a `QualityWarning`
remains possible (section 4.4). Neither has been read on the board: no AM62P
slice names a `texture.shadow` case at a build carrying `66d2faafe`.

## 2. How the 198 split

### 2.1 The rule

A case name is `texture.shadow.<family>.<filter>.<func>_<format>`
(`es3fTextureShadowTests.cpp:1027-1154`): 3 families, 6 filters, 8 compare
functions, 3 formats, 432 cases, all in the mustpass list.

1. `<family>` is `2d_array`: A-STACK. If `<filter>` is
   `nearest_mipmap_nearest`, also G-POINT; if it ends in `_mipmap_linear`,
   also G-MIP.
2. `<family>` is `2d`: G-POINT when the filter starts with `nearest_mipmap_`;
   G-MIP when it ends with `_mipmap_linear`; both for
   `nearest_mipmap_linear`.
3. `<family>` is `cube`: G-MIP when the filter ends with `_mipmap_linear`.
   (A cube does not have G-POINT, section 3.2.)

### 2.2 By family, filter, compare function, format and verdict

Lines per family and filter (each cell is at most 18: six functions times
three formats):

| filter | 2d | cube | 2d_array |
|---|---:|---:|---:|
| nearest | 0 | 0 | 18 Fail |
| linear | 0 | 0 | 18 Fail |
| nearest_mipmap_nearest | 18 Fail | 0 | 18 Fail |
| linear_mipmap_nearest | 0 | 0 | 18 Fail |
| nearest_mipmap_linear | 12 Fail, 6 QualityWarning | 18 Fail | 18 Fail |
| linear_mipmap_linear | 18 Fail | 18 Fail | 18 Fail |
| **total** | 54 | 36 | 108 |

- **Compare function.** `always` and `never` pass everywhere (the 6 of 24
  cases per cell that are not listed): the compare word is 7 or 0 and the
  result does not depend on any texel (`select.rs:3396-3412`). The other
  six functions fail together in every failing cell, with one exception:
  in `2d.nearest_mipmap_linear` the `equal` and `not_equal` cases (2 x 3
  formats) are `QualityWarning`, the other four functions `Fail`.
- **Format.** No split. `depth_component16`, `depth_component32f` and
  `depth24_stencil8` have the same verdict in every cell. The code reason:
  depth is stored and sampled as floats whatever the internal format, and
  the only format-dependent step is the clamp of the reference for a
  fixed-point depth (bit 3 of sampler meta word 12, `select.rs:3388-3393`).
- **Verdict.** 192 `Fail` ("Image verification failed": dEQP's low-precision
  check failed too, `es3fTextureShadowTests.cpp:392-407`) and 6
  `QualityWarning` ("Low-quality result": only the high-precision check
  failed, `:408-410`).

### 2.3 From the 288 of `ad2b5ed` to the 198 of `b25997e4`

Between the two builds the PCF arms landed (`d7b2cf8b`, `919db72b`,
`43af85d7`; `docs/notes/pvr-pcf.md`). At `ad2b5ed` the compare was made
after the TPU's filter.

| at `ad2b5ed` | at `b25997e4` | lines | which |
|---|---|---:|---|
| QualityWarning | Pass | 90 | 2d linear and linear_mipmap_nearest (36); cube linear, nearest_mipmap_nearest and linear_mipmap_nearest (54) |
| QualityWarning | Fail | 84 | 2d nearest_mipmap_nearest 18, nearest_mipmap_linear 12, linear_mipmap_linear 18; cube nearest_mipmap_linear 18, linear_mipmap_linear 18 |
| QualityWarning | QualityWarning | 6 | 2d nearest_mipmap_linear, equal and not_equal |
| Fail | Fail | 108 | 2d_array, every filter |

So the PCF arms fixed the filters whose gathers happen to read LINEAR,
unmipped sampler words, and made the others worse: a low-quality result
became a wrong one. That is the pattern G-POINT and G-MIP explain.

## 3. Code reasons

### 3.1 What a shadow look-up is on this back end

`src/shaderc/online/powervr/select.rs:1931-1984`: the depth is sampled by
the plain look-up, then the bilinear footprint is gathered (`pcf_taps`
`:3511`, a cube's `pcf_cube_taps` `:3697`) and `shadow_compare` (`:3375`)
compares each tap and weights the results. Which arm a pixel takes is read
from sampler meta dword 13 at run time (`:3463-3467`); the back end writes
that word in `shadow_filter_word` (`src/pvr/backend.rs:7308-7328`):

| dEQP filter (min, mag) | dword 13 | arm |
|---|---|---|
| nearest (NEAREST, NEAREST) | 0 | the TPU's one texel, compared |
| linear (LINEAR, LINEAR) | `1` | gathers at level 0 |
| nearest_mipmap_nearest (.., LINEAR) | `1\|4\|8` | gathers at the program's level, NEAREST within it |
| linear_mipmap_nearest (.., LINEAR) | `1\|8` | gathers at the program's level |
| nearest_mipmap_linear (.., LINEAR) | `1\|4\|16` | gathers at two levels, NEAREST within them |
| linear_mipmap_linear (.., LINEAR) | `1\|16` | gathers at two levels |

dEQP's mipmap cases all magnify with LINEAR
(`es3fTextureShadowTests.cpp:1044-1049`), so `ba2cc7d3` ("a
nearest_mipmap_nearest depth-compare sampler takes its own filter word"),
which changes the word only when both filters are NEAREST, moves none of
these cases.

### 3.2 G-POINT and G-MIP: the gathers read the texture's own sampler words

**What the code does.** Every `smp` the program emits, gathers included,
takes its sampler state from dword 8 of the descriptor:
`src/shaderc/online/powervr/chain.rs:2222-2230`, third source
`shared(TEX_DESC_DWORDS * slot + 8)`, with no test of `gather`. Dwords
8..9 are the texture's GL filters
(`src/pvr/backend.rs:7283-7285`):

```text
magfilter: filter(t.linear_filter)
minfilter: filter(t.min_linear)
mipfilter: levels > 1 && t.mip_filter == 2
```

At `7183f671` the descriptor's gather words 16..19 were never written
(`src/pvr/backend.rs:6853-6855` and `:9091`: "gather sampler 16..19
(unused)"), and `docs/notes/pvr-pcf.md` section 4 stated the choice: "The
gather reads the texture's own sampler words (8..11): the descriptor's
gather words 16..19 stay unused, as Mesa's gather sampler copies the main
sampler's address modes anyway".

**That is the state section 4 changes, and it has changed.** `cc7e87483`
wrote the gather words for the native 2D array's descriptor alone;
`66d2faafe` wrote them for every texture type (`tex_desc_gather`,
`src/pvr/backend.rs`) and made every gather name them
(`GATHER_SAMPLER_DWORD`, `src/shaderc/online/powervr/chain.rs`). The
`pvr-pcf.md` quote above and `docs/es3/pvr-2darray.md` section 7.2 still
describe `7183f671`; neither moved with `66d2faafe`.

**What Mesa does.** The gather sampler copies more than the address
modes. `pvr_arch_sampler.c:220-232`:

```c
/* Setup gather sampler. */
ROGUE_TEXSTATE_SAMPLER_WORD0_unpack(&sampler->descriptor.words[0], &word0);
word0.mipfilter = false;
word0.minfilter = ROGUE_TEXSTATE_FILTER_LINEAR;
word0.magfilter = ROGUE_TEXSTATE_FILTER_LINEAR;
ROGUE_TEXSTATE_SAMPLER_WORD0_pack(&sampler->descriptor.gather_words[0], &word0);
memcpy(&sampler->descriptor.gather_words[1], &sampler->descriptor.words[1], ...);
```

and a `tg4` loads those words, not the main ones: `pco_nir_tex.c:516-521`
(`nir_load_smp_state_pco(..., .flags = tex->op == nir_texop_tg4)`) and
`pco_trans_nir.c:1719-1723` ("Gather sampler words come after standard
sampler state and metadata", an offset of 4 + 4 dwords past the sampler
words, which is dword 16 of the combined descriptor). So the only raw-data
`smp` Mesa attests is one whose sampler is LINEAR both ways with
`mipfilter` clear. A raw-data `smp` through a POINT filter or with
`mipfilter` set is outside what Mesa drives, and at `7183f671` this back
end issued exactly those; `66d2faafe` stopped that (section 4).

**Why the filter chosen matters.** The TPU picks between `minfilter` and
`magfilter` from the clamped LOD: at most 0 magnifies, above 0 minifies
(`pvr_arch_sampler.c:88-97`, the same rule `src/pvr/backend.rs:7250-7258`
relies on). A gather replaces the LOD with the level the program picked
(`select.rs:3572`, `:3797`), so a gather at level 0 uses `magfilter` and a
gather at level 1 or more uses `minfilter`.

- **G-POINT.** With a `NEAREST_MIPMAP_*` filter, `minfilter` is POINT. A
  2D gather at level 1 or more is then a POINT sample that the program
  reads as four texels: (i0, j0), (i1, j0), (i0, j1), (i1, j1)
  (`select.rs:3584`). The program picks one of the four by rounding the
  weights (`:3455-3457`), so it reads registers a POINT sample is not
  attested to fill.
  A **cube** does not have this cause: each cube tap is a gather of its
  own, placed a quarter texel past one texel's centre, and only its first
  register is used (`select.rs:3765-3809`). A POINT sample at that point
  returns that texel. That is why `cube.nearest_mipmap_nearest` passes
  while `2d.nearest_mipmap_nearest` fails.
- **G-MIP.** With a `*_MIPMAP_LINEAR` filter, `mipfilter` is set. A raw
  gather with `mipfilter` set reads two levels; which registers the
  footprint of the named level arrives in is not attested. Both the 2D
  gather and the cube's one-texel gathers fail.

### 3.3 The reading against the board, row by row

Sampler words 8..9 for dEQP's filters, the gathers the program uses, and
the verdict of `b25997e4` for 2d and cube (2d_array is stacked there,
section 3.5):

| filter | minfilter | magfilter | mipfilter | gather as Mesa's? | 2d | cube |
|---|---|---|---|---|---|---|
| nearest | POINT | POINT | 0 | no gather used (word 0) | Pass | Pass |
| linear | LINEAR | LINEAR | 0 | yes | Pass | Pass |
| linear_mipmap_nearest | LINEAR | LINEAR | 0 | yes | Pass | Pass |
| nearest_mipmap_nearest | POINT | LINEAR | 0 | no: POINT at level 1 and above | **Fail** | Pass (first tap only) |
| nearest_mipmap_linear | POINT | LINEAR | 1 | no: POINT and mipfilter | **Fail / QW** | **Fail** |
| linear_mipmap_linear | LINEAR | LINEAR | 1 | no: mipfilter | **Fail** | **Fail** |

Every row whose gathers read words equal to Mesa's gather words passes, in
both families. Every row whose gathers read something else fails, except
the cube under POINT alone, where only the first tap is used.

What the passing rows also establish, on the board:

- the compare word, the reference clamp and the per-texel weighting
  (linear);
- the program's level of detail and nearest-level pick, and a gather at a
  replaced level above 0 (linear_mipmap_nearest; Mesa itself gathers only
  at level 0, `pco_nir_tex.c:645-649`);
- the seamless cube footprint and the TPU's first gather tap on a cube
  (cube linear and linear_mipmap_nearest), which `pvr-pcf.md` section 6
  left open.

So neither the level of detail nor the level pick is a likely second
cause for G-MIP: the same arithmetic passes under `*_MIPMAP_NEAREST`, and
the 2D quad's coordinates are affine, so its level of detail is one
constant.

### 3.4 What this reading does not explain or prove

- It is not measured. No record says what a raw-data `smp` returns
  through a POINT filter or with `mipfilter` set. The proof is the board
  run at a build carrying `66d2faafe` (section 6), which has not happened.
- The 6 `QualityWarning` lines (`2d.nearest_mipmap_linear`, `equal` and
  `not_equal`): why these two functions pass dEQP's low-precision check
  while the same functions fail under `2d.nearest_mipmap_nearest` is not
  explained. With `equal` and `not_equal` only texels at exactly 0.0 or
  1.0 can match the reference (`es3fTextureShadowTests.cpp:275-276`), so
  far fewer pixels depend on which texel was read; that is a likely
  reason, not a derived one.
- At `7183f671` the host tests could not see this cause. The byte model
  returned four texels for any raw-data `smp` without reading the sampler
  words (`tests/usc_exec/mod.rs:969`, `gather_model` `:1833`), so
  `tests/es3_pvr_pcf.rs` and `tests/es3_pvr_pcf_cube.rs` passed for every
  filter word. Section 5 closes that gap, and `66d2faafe` closes it on the
  host with `tests/pvr_shadow_gather.rs`: the test hands the byte model the
  descriptor `src/pvr/backend.rs` writes, and refuses a gather whose sampler
  words are not Mesa's gather sampler.

### 3.5 A-STACK: the stacked 2D array

`b25997e4` does not hold `02c5c9af`, and its board stage could not switch
the arm (`0ddd88e3`'s message), so all 108 2d_array lines ran on the
stacked image. There the look-up goes through `array_uv`
(`select.rs:4199-4244`):

```text
v  = clamp(c.y, 0.5 / h, 1.0 - 0.5 / h)
uv = (c.x, (v + l) / layers)
```

T is clamped into the layer, so `GL_REPEAT` on T becomes a clamp. Every
dEQP case uses REPEAT on both axes with coordinates far outside [0, 1]
(`es3fTextureShadowTests.cpp:1140-1141`; origins such as (-1.0, -2.7) and
(-1.5, -1.1), `:884-891`). The stacked PCF arm gathers at the same
clamped coordinate (`select.rs:1966-1977`). This is the same cause as
A-WRAP of `docs/notes/pvr-texture-functions-es3.md` and it is independent
of the filter, which is why NEAREST fails too.

**Fixed at `02c5c9af`** (`PVR_NATIVE_ARRAY_DEFAULT = 1`,
`src/shaderc/mod.rs:314`). The native arm samples one layer by address
override and leaves both wraps to the TPU: the plain look-up, and the PCF
arm `select.rs:1961-1965` (`pcf_taps` with the layer address, `tao` on
each gather, `:3558-3565`). The 32x64x8 array is a power of two, so K4
(`docs/notes/pvr-npot-array-levels.md`) does not apply.

After `02c5c9af` a 2d_array look-up is a 2D look-up plus the layer
address, with the same sampler words. So it is expected to follow the
`2d` column of section 3.3:

- nearest, linear, linear_mipmap_nearest (54): pass.
- nearest_mipmap_nearest (18): G-POINT.
- nearest_mipmap_linear, linear_mipmap_linear (36): G-MIP (and G-POINT
  for the first).

This is host-only: `tests/pvr_array_native_cases.rs` covers
`texture.shadow.2d_array` on the native arm in the byte model. The board
has not run 2d_array shadows on the native arm in a record that is in the
tree at `7183f671`.

## 4. Fix design (G-POINT and G-MIP; one change) — landed at `66d2faafe`

Do what Mesa does: a gather sampler in dwords 16..19, read by every
gather.

**Landed at `66d2faafe`**, with `cc7e87483` before it for the native 2D
array's descriptor alone. What follows is the design as written at
`7183f671`; the commit built it as designed, on the host, and nothing here
is measured on the board yet.

### 4.1 `src/pvr/backend.rs`: write the gather words

In `tex_desc_sampler_lod` (`:7237`), after words 8 and 9 are packed
(`:7262-7291`), pack a second `ROGUE_TEXSTATE_SAMPLER_WORD0` from the same
fields with three changes, and store it in `w[16..18]`:

```text
magfilter: ROGUE_TEXSTATE_FILTER_LINEAR
minfilter: ROGUE_TEXSTATE_FILTER_LINEAR
mipfilter: false
```

`dadjust`, `minlod`, `maxlod` and the three address modes stay as in
word 0, as in Mesa (`pvr_arch_sampler.c:222-228`). Keeping `maxlod` is
required: the program's gathers name levels up to `levels - 1`.

Dwords 18..19 are a copy of sampler word 1, dwords 10..11, as Mesa's
`memcpy` (`pvr_arch_sampler.c:230-232`). The only writer of 10..11 is the
native cube's `cemedge_dontfilter` under `REPORT_ES2`
(`src/pvr/backend.rs:7072-7080`); it writes 18..19 with the same two
values. In an ES 3.0 build 10..11 and 18..19 both stay zero.

Then correct the two comments that say "gather sampler 16..19 (unused)"
(`:6853-6855`, `:9091`).

With `mipfilter` clear the TPU rounds the replaced level to the nearest
one. That is the configuration `linear_mipmap_nearest` already passes
with on the board (section 3.3), level above 0 included.

### 4.2 `src/shaderc/online/powervr/chain.rs`: gathers read dword 16

At `:2222-2230`, the sampler-state source becomes

```text
shared(TEX_DESC_DWORDS * slot + if gather { 16 } else { 8 })
```

as `pco_trans_nir.c:1719-1723` offsets a `tg4`'s sampler state.
`TEX_DESC_DWORDS` is already 20 (`chain.rs:1873`,
`src/pvr/backend.rs:1596`), so the descriptor block does not grow.
`verify.rs` (`check_smp`, `:375`) and the listing must accept the new
source for a gather.

Nothing changes in `select.rs`: dword 13 still tells the program the GL
filter, and the program still does the NEAREST-within-level and
level-blend arithmetic itself. The plain look-up keeps dword 8.

The cube's one-texel gathers move to the LINEAR gather sampler too. They
already pass on the board under LINEAR words (cube linear,
linear_mipmap_nearest), so `cube.nearest_mipmap_nearest` keeps passing.

### 4.3 Files that move with it

- `docs/notes/pvr-pcf.md` section 4 ("The gather is a `smp`") and
  `docs/es3/pvr-2darray.md` section 7.2 state that the gather reads words
  8..11; they were to follow the change. `66d2faafe` did not move them: at
  `9fc92e5a` both still say the gather reads 8..11 and that dwords 16..19
  stay unused. They are a docs item of their own.
- Pinned programs and fixtures that list a shadow program's `smp` sources
  are regenerated in the same commit (CLAUDE.md, generated files). None
  moved with `66d2faafe`: its message says no `tests/reference` or
  `tests/fixtures` file moves (`tests/reference/blobs.rs` is pco_shc's
  output, and the online corpus was unchanged).
- **`src/gl`: no change.** `GlesTextureBind` already carries
  `linear_filter`, `min_linear`, `mip_filter`, `mip_levels`, the wraps and
  `compare_op`; the fix uses nothing else.

### 4.4 What to expect after `66d2faafe`

- The 144 open lines become Pass or `QualityWarning`. A `QualityWarning`
  is possible where the program's level of detail differs from dEQP's by
  more than `lodBits` 6 (2d, 2d_array) or 5 (cube) allow under a
  `*_MIPMAP_LINEAR` filter (`es3fTextureShadowTests.cpp:375-381`,
  `:692-698`); the blend weight between two levels was never measured on
  the board, because every case that blends fails today.
- If the mipmap-linear cases still fail after the change, the next thing
  to read is the blend weight `t` (`select.rs:3649-3670`), with the
  board's rendered and reference images of one failing case.

### 4.5 The 2d_array sub-causes

No design is needed beyond section 4 and `02c5c9af`:

- A-STACK alone (54): fixed at `02c5c9af`; the board run is still to
  confirm it.
- A-STACK + G-POINT (18), A-STACK + G-MIP (36): the fix of sections 4.1
  and 4.2, landed at `66d2faafe`, covers the native array's gathers, which
  go through the same `chain.rs` group. The stacked arm stays as it is (it
  is not the default).

## 5. Host tests to add

Feature set of each test: the one in its header
(`--no-default-features --features host-test,gpu-powervr,shaderc-online`
for the three files below).

| sub-cause | test | what it pins |
|---|---|---|
| G-POINT, G-MIP | `src/pvr/backend.rs` unit test `the_gather_sampler_is_linear_and_unmipped`, beside `the_shadow_filter_is_sampler_meta_word_1` (`:12165`) | For the six minification filters times the two magnification filters over six levels: dwords 16..17 unpack to `minfilter` and `magfilter` LINEAR, `mipfilter` false; `addrmode_u/v/w`, `dadjust`, `minlod` and `maxlod` equal those of dwords 8..9; dwords 18..19 equal 10..11; dwords 8..9 are unchanged by the fix. |
| G-POINT, G-MIP | `tests/es3_pvr_pcf.rs`: a shape test `gathers_read_the_gather_sampler` | In the compiled 2D, native-array and stacked-array shadow programs, every `smp` with `sbmode` rawdata names shared register `20 * slot + 16` as its sampler state and the plain sample names `20 * slot + 8`. |
| G-MIP (cube) | `tests/es3_pvr_pcf_cube.rs`: the same shape test | The eight one-texel gathers name dword 16, the plain sample dword 8, on the native cube and the stacked one. |
| G-POINT, G-MIP | `tests/usc_exec/mod.rs`: the byte model reads the sampler words of a gather | A raw-data `smp` whose sampler words (the source the instruction names, from the test's descriptor) say POINT for the filter the replaced level selects, or have `mipfilter` set, is an error ("a gather through a sampler Mesa never gathers with"). The existing filter sweeps of `es3_pvr_pcf.rs` and `es3_pvr_pcf_cube.rs` then fail without sections 4.1 and 4.2 and pass with them. This is the revert check; it needs the tests to hand the model real descriptors (`texture_descriptor`) for each filter word. |
| A-STACK + G-POINT, A-STACK + G-MIP | `tests/pvr_array_native_cases.rs`: the `texture.shadow.2d_array` case over the six dEQP filters | On the native arm, with the stricter model: 32x64x8, REPEAT both ways, coordinates outside [0, 1], the result against `texref.rs` `sample_layer_compare` for each filter. |
| A-STACK (fixed) | none to add | `tests/pvr_array_native_cases.rs` already covers the native shadow look-up; `tests/es3_pvr_shadow.rs` the stacked one. |

What `66d2faafe` landed, and where it differs from the table above. The
revert check is `tests/pvr_shadow_gather.rs`, not the model: the test hands
the byte model the descriptor `src/pvr/backend.rs` writes, refuses a gather
whose sampler words are not Mesa's gather sampler
(`tpu_gather_sampler`) and checks the pixel against the percentage-closer
value; `tests/usc_exec/mod.rs` only accepts a gather's sampler state at
dword 16 and does not read the words. `src/pvr/backend_csbgen_tests.rs`
builds the same words by hand and compares. `tests/es3_pvr_pcf.rs` pins
dwords 16..19 on the native array's and the native cube's descriptor
(`a_native_array_descriptor_carries_the_gather_sampler`,
`a_native_cube_descriptor_carries_the_gather_sampler`), and
`tests/es3_pvr_shadow.rs` and `tests/pvr_tex_lod_words.rs` carry the pinned
descriptors. Of the table's rows, the `src/pvr/backend.rs` unit test, the
two shape tests and the 2d_array case over the six dEQP filters are not
there: `tests/pvr_array_native_cases.rs` has the 2d_array compare with
NEAREST and LINEAR only, no mipmap filter.

The stricter byte model is the test that would have caught this before
the board did. It encodes a rule of evidence, not of hardware: a raw-data
`smp` is only trusted in the one sampler configuration Mesa drives.

## 6. Board check

Still to come. Run the tree rows that hold `texture.shadow` (row 39 at
`7183f671`; rows 40 and 41 of the 49-image tree at `9fc92e5a`, counted
from 0; item gen-resplit may split them) at a build carrying `66d2faafe`,
and compare per filter with section 2.2. No AM62P slice under
`tools/cts/log/` names a `texture.shadow` case at such a build today. The
expectations to check, in order:

1. 2d_array nearest, linear, linear_mipmap_nearest pass at any build that
   holds `02c5c9af`, before the fix (A-STACK alone). A build at `472630df`
   holds `02c5c9af` but not the fix: it should show 144 lines, as
   section 1 says.
2. With the fix: no `Fail` in `texture.shadow`.
3. `cube.nearest_mipmap_nearest` and the six passing rows of section 3.3
   stay Pass.

## 7. The first version's SH-1 to SH-4

| first version | lines at `ad2b5ed` | here |
|---|---:|---|
| SH-1, `2d.*` QualityWarning, "fixed at `919db72b`" | 90 | 36 pass at `b25997e4` (linear, linear_mipmap_nearest). 54 do not: G-POINT and G-MIP |
| SH-2, `cube.*` QualityWarning, "fixed at `43af85d7`" | 90 | 54 pass at `b25997e4`. 36 do not: G-MIP |
| SH-3, `2d_array.nearest.*` Fail, "fixed at `02c5c9af`" | 18 | A-STACK, unchanged: fixed on the host, not in `b25997e4` |
| SH-4, `2d_array` blending filters Fail, "fixed at `02c5c9af` + `919db72b`" | 90 | A-STACK for all; 54 of them (the three filters of section 3.5) keep G-POINT or G-MIP on the native arm |

The first version reasoned from the host tests, which cannot see which
sampler words a gather reads (section 3.4). Two things it settled stay
true and are used above: `ba2cc7d3` and `349f989f` do not move these cases
(section 3.1), and no `src/gl` change is needed.

Its board question for the cube (does the TPU's cube gather return the
direction's own texel as its first tap, `pvr-pcf.md` section 6) is answered
by the board: cube linear and linear_mipmap_nearest pass (section 3.3). Its
fallback design for that question, a POINT read through words 16..19, is
dropped: section 4 gives those words Mesa's LINEAR gather sampler instead.

Seen by the first version and still open, not a T-SHADOW cause (dEQP's
shadow group binds no sampler object): the native array copy and the
native cube copy decide `single` from the texture's own filters
(`src/gl/draw.rs:5146`, `:5115`, `sampling_fields(t)`), and a bound sampler
object replaces those filters only afterwards (`src/gl/draw.rs:5166`). With
a sampler object whose mipmap filter differs from the texture's, the
copy's chain and the descriptor's `mip_filter` / `mip_levels` can disagree.
That is a `src/gl` item for the planner.
