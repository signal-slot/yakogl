<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# PowerVR ETC2/EAC: the 320 NotSupported cases (NS-ETC) and the 40 that still fail

Cause NS-ETC of `docs/es3/am62p-gles3-notpass.tsv` (rule in
`tools/cts/am62p-notpass-causes.py`; `docs/es3/texture-failure-map.md`
section 3, `docs/es3/pvr-formats.md` section 2.4). Plan #400, item
design-etc2. Line numbers are of main at `857cdeb2` and drift; function
names are the address. Mesa is 26.2.1: the vendored `third_party/mesa-26.2.1`
holds `texstate.xml`; `pvr_arch_formats.c`, `pvr_arch_tex_state.c`,
`vk_format.h` and `u_format.yaml` were read in the full Mesa 26.2.1 tree
`pco_shc` is built from (`tools/cts/deps.toml`), which is not vendored.
dEQP's sources were not read; what is said about dEQP is the TSV's message
lines and `docs/notes/etc2-eac.md`.

Nothing here was measured for this note. The board figures are the TSV's.
The cause in section 4 is read from Mesa and is **not confirmed on the
board**.

`docs/notes/pvr-tex-format-sized.md` section 3.3 (F6) describes the same
failing format from the `texture.format` side and leaves three hypotheses
open. Section 4 here answers its H3 (Mesa does state one more bit for this
format) and section 4.1 says how its board check reads under this cause.

## 1. Summary

- The NS-ETC row was **320** cases in every version of the TSV up to
  `ee0c0025` (rows 39-45 from the whole tree of `ad2b5ed`, 2026-10-13/14). It
  is **0** since `0ddd88e3` (rows 39-45 on build `b25997e4`, run 2026-11-28):
  the refusal was removed before this item began. Of the 320, **280 now
  Pass and 40 Fail**.
- No PowerVR code refuses an ES 3.0 ETC2/EAC format at the tip. Four formats
  are sampled by the TPU as blocks, six are decoded by the GL core at upload
  (`docs/notes/etc2-eac.md`).
- The 40 that fail are all of `COMPRESSED_SRGB8_ALPHA8_ETC2_EAC`. The one
  difference found between yakogl's descriptor for it and Mesa's is
  `IMAGE_WORD1.alpha_msb`: Mesa sets it, yakogl leaves it clear.
- Chosen design: set `alpha_msb` for that class in `src/pvr/backend.rs`
  (section 5). Alternative: decode the format on the CPU into SRGB8_ALPHA8,
  a `src/gl` change named in section 6.

## 2. The cases

The rule is `^texture\.(?:wrap\.(?:etc2|eac)|format\.compressed)`, 404
mustpass cases: ten `texture.wrap.<format>` groups of 36 (360) and
`texture.format.compressed.*` (44: ETC1 4, the ten formats 4 each).

| TSV version | rows 39-45 build | NotSupported | Fail | Pass |
|---|---|---:|---:|---:|
| `381b0f09`, `818aa90d`, `ee0c0025` | `ad2b5ed` | 320 | 0 | 84 |
| `0ddd88e3` and the tip | `b25997e4` | 0 | 40 | 364 |

The 320 were eight formats, 40 cases each (36 `texture.wrap` and 4
`texture.format.compressed`: 2D and cube, pot and npot). The messages were
`Compressed texture format not supported at gluTexture.cpp:142` (2D) and
`... at gluTexture.cpp:345` (cube): dEQP did not find the name in
`GL_COMPRESSED_TEXTURE_FORMATS` and never issued a GL command.

| Format (dEQP name) | at `ad2b5ed` | at `b25997e4` | how it is held at the tip |
|---|---|---|---|
| `etc2_srgb8` | 40 NotSupported | 40 Pass | blocks, TPU `ETC2_RGB` + gamma |
| `etc2_eac_srgb8_alpha8` | 40 NotSupported | **40 Fail** | blocks, TPU `ETC2A_RGBA` + gamma |
| `etc2_rgb8_punchthrough_alpha1` | 40 NotSupported | 40 Pass | decoded to RGBA8 |
| `etc2_srgb8_punchthrough_alpha1` | 40 NotSupported | 40 Pass | decoded to SRGB8_ALPHA8 |
| `eac_r11` | 40 NotSupported | 40 Pass | decoded to R16F |
| `eac_signed_r11` | 40 NotSupported | 40 Pass | decoded to R16F |
| `eac_rg11` | 40 NotSupported | 40 Pass | decoded to RGBA16F |
| `eac_signed_rg11` | 40 NotSupported | 40 Pass | decoded to RGBA16F |
| total | **320** | 280 Pass, 40 Fail | |

`etc2_rgb8` and `etc2_eac_rgba8` (and `etc1`) were never in the row: they
passed at `ad2b5ed` and pass now.

The 40 fails are 36 `texture.wrap.etc2_eac_srgb8_alpha8.*` ("Image
verification failed") and 4 `texture.format.compressed.etc2_eac_srgb8_alpha8_*`
("Image comparison failed"). In the tree table the two families are rows 41
and 39. `am62p-notpass-causes.py` sorts the 4 into T-FORMAT and leaves the 36
unattributed.

## 3. The hardware and the refusal

### 3.1 The BXS texture state has all ten formats

`third_party/mesa-26.2.1/src/imagination/csbgen/rogue/texstate.xml:224-230`,
enum `FORMAT_COMPRESSED`, and Mesa's `pvr_arch_formats.c:158-167`:

| pipe format | TEXSTATE format | value |
|---|---|---:|
| `ETC2_RGB8`, `ETC2_SRGB8` | `ETC2_RGB` | 68 |
| `ETC2_RGBA8`, `ETC2_SRGBA8` | `ETC2A_RGBA` | 69 |
| `ETC2_RGB8A1`, `ETC2_SRGB8A1` | `ETC2_PUNCHTHROUGHA` | 70 |
| `ETC2_R11_UNORM` / `_SNORM` | `EAC_R11_UNSIGNED` / `_SIGNED` | 71 / 72 |
| `ETC2_RG11_UNORM` / `_SNORM` | `EAC_RG11_UNSIGNED` / `_SIGNED` | 73 / 74 |

`src/pvr/csbgen.rs:976-982` has the seven constants. The vendored DDK headers
(`third_party/ti-img-rogue-ddk-25.2`) do not name ETC2 or EAC. Mesa's
`pvr_physical_device.c:253` reports `textureCompressionETC2`. The sRGB
formats are the same TEXSTATE format with `IMAGE_WORD0.gamma`
(`pvr_arch_tex_state.c:208-228`).

### 3.2 Where a format is refused, and why none is now

The decision is the GL core's; the PowerVR's part is a mask.

- `src/gl/texture.rs:3626-3633` `stored_compressed_format`: a block format is
  stored unless it is an sRGB one and the build is `report-es2` or the back
  end's mask lacks the class (`:3629`). A `None` is `GL_INVALID_ENUM` at the
  upload.
- `src/gl/texture.rs:3855-3861` `stored_decoded_format`: the same test for the
  six decoded formats, on the class the decode lands in (`:3857`).
- `src/gl/texture.rs:3637-3650` `stored_compressed_formats`: the
  `GL_COMPRESSED_TEXTURE_FORMATS` list is exactly the names those two accept
  (`:3642`). This list is what dEQP's `gluTexture.cpp:142` reads.
- `src/backend.rs:215-220` `PVR_SAMPLED_TEXFMTS`: the PowerVR's mask. It holds
  `GLES_TEXFMT_ETC2_SRGB_RGB` (`:218`) and `GLES_TEXFMT_ETC2_SRGB_RGBA`
  (`:219`); the decode classes R16F, RGBA16F, RGBA8 and SRGB8_A8 are in it
  too.
- `src/pvr/backend.rs:6985-6995`: the descriptor's format per ETC2 class;
  `:1356-1362` the five `TEXF_ETC2_*` formats. No arm refuses.

So at the tip all eleven names (ETC1 and the ten) are listed and accepted on
the PowerVR. At `ad2b5ed` the list held three names (ETC1, `RGB8_ETC2`,
`RGBA8_ETC2_EAC`); that commit is not in this repository's history (it
begins at `381b0f09`, 2026-10-27), so its lines cannot be cited. The sRGB
pair was already stored on the PowerVR at `381b0f09`; the six decoded formats
came with `455c3bb5` (2026-11-13, plan #354).

`driver/src/pvr/*` has no part in this: the driver does not see texel
formats.

## 4. Why SRGB8_ALPHA8_ETC2_EAC fails (read from Mesa, not measured)

What the board shows:

| texture | descriptor | board |
|---|---|---|
| `RGBA8_ETC2_EAC` | `ETC2A_RGBA`, gamma off, `alpha_msb` 0 | Pass |
| `SRGB8_ETC2` | `ETC2_RGB`, alpha `SRC_ONE`, gamma on, `alpha_msb` 0 | Pass |
| `SRGB8_ALPHA8` (uncompressed, and the decoded sRGB punch-through) | `U8U8U8U8`, gamma on, `alpha_msb` 1 | Pass |
| `SRGB8_ALPHA8_ETC2_EAC` | `ETC2A_RGBA`, gamma on, `alpha_msb` 0 | **Fail** |

The failing one is the only texture that has gamma on, a real alpha channel
and `alpha_msb` clear.

yakogl: the twiddled `IMAGE_WORD1` of an ETC texture is packed with
`alpha_msb = !etc`, that is 0 (`src/pvr/backend.rs:1533-1541`
`tex_twiddled_image_word1`; called at `:7208` for 2D, `:7051` for a cube,
`:7115` for a native 2D array). The sRGB class differs from its linear twin
only by word 0 bit 3; the unit test
`a_compressed_srgb_texture_is_the_etc2_descriptor_with_the_tpu_gamma`
(`src/pvr/backend.rs:12097-12117`) pins exactly that.

Mesa: `pvr_arch_tex_state.c:308-309` sets `word1.alpha_msb` when
`vk_format_is_alpha_on_msb(format)` (`src/vulkan/util/vk_format.h:214-226`:
colourspace RGB or sRGB and `swizzle[3] == W`). From `u_format.yaml:997-1038`:

| pipe format | swizzle | Mesa `alpha_msb` | yakogl |
|---|---|---|---|
| `ETC2_RGB8`, `ETC2_SRGB8` | X, Y, Z, 1 | 0 | 0 |
| `ETC2_RGBA8` | X, Y, Z, W | 1 | 0 |
| `ETC2_SRGBA8` | X, Y, Z, W | 1 | **0** |
| `ETC2_RGB8A1`, `ETC2_SRGB8A1` | X, Y, Z, W | 1 | 0 (class not used) |

Mesa's comment at `pvr_arch_tex_state.c:220-223` says what the bit means to
the gamma decode: "If Channel 0 happens to be the Alpha Channel, the
ALPHA_MSB bit would not be set thereby disabling Gamma for Channel 0." The
TPU takes from `alpha_msb` which end the alpha channel is at, and leaves
that channel out of the decode. With gamma on and `alpha_msb` clear, the
reading is that red is left linear and alpha is decoded. That is invisible
without gamma (the linear twin passes) and Mesa's own value for the RGB
format (which passes), and wrong for the one failing format.

Not the cause, as far as the table shows: yakogl's pack info for compressed
textures is 0x11f where Mesa's is 0x1f (`docs/es3/pvr-formats.md` 2.4). The
three passing ETC2 rows carry the same word.

What would disprove it: the board still failing these 40 with the bit set.
Then section 6 is the fix.

### 4.1 Against the hypotheses of `pvr-tex-format-sized.md` 3.3

- **H3 (Mesa does something more): yes.** That note could not read
  `pvr_arch_tex_state.c` (it is not vendored). The file sets `alpha_msb`
  for this format, as above. `twocomp_gamma` and the format value are as
  yakogl has them.
- **H1 (the TPU gamma-decodes the EAC alpha) is what this cause looks like
  from outside**, with one addition: the channel left linear would be red.
  That note's board check (one flat block, R = G = B = 128, A = 128, read
  one pixel) then reads R 128, G and B about 55, A about 55, where H1 alone
  reads 55, 55, 55, 55 and the correct picture 55, 55, 55, 128. The check
  tells the three apart and is worth running with the fix: if red is not
  the odd channel, the bit means something else than read here.
- **H2 (gamma ignored)** is not supported by anything read: Mesa uses the
  same gamma bit for this format.

## 5. Chosen design: `alpha_msb` as Mesa states it

PowerVR only, `src/pvr/backend.rs`. No `src/gl` change, no generated file,
no driver change.

1. Give the ETC2 formats an `alpha_msb` of their own: `tex_etc`
   (`:1346-1355`) keeps `alpha_msb: false`, and `TEXF_ETC2_SRGB_RGBA`
   (`:1362`) becomes `TexFormat { gamma: true, alpha_msb: true,
   ..TEXF_ETC2_RGBA }`.
2. The three twiddled-word sites pass the format's bit instead of `!etc`:
   `:7208` (2D), `:7051` (cube) and `:7115` (2D array) call
   `tex_twiddled_image_word1_msb(etc, if etc { fmt.alpha_msb } else { true }, ...)`
   (`:1546`). Non-ETC twiddled words keep the `true` they have.
3. Only the failing class changes. `RGBA8_ETC2_EAC` passes 40 of 40 on the
   board with the bit clear and stays as it is; bringing it and the unused
   punch-through class to Mesa's value is a separate change with its own
   board run.

### Host test

In `src/pvr/backend.rs` `mod tests`, next to the test of `:12097`:
`an_srgb_etc2_rgba_texture_states_alpha_msb_as_mesa`. It builds the
descriptor (`desc`, `:12125`) for each of the five ETC2 classes as a 2D
texture with 1 and 4 levels, as a cube and as a native 2D array, and
asserts on `IMAGE_WORD1` bit 59 (descriptor dword 3, bit 27):

- set for `GLES_TEXFMT_ETC2_SRGB_RGBA` in all three shapes;
- clear for `ETC2_RGB`, `ETC2_RGBA`, `ETC2_RGB_PT` and `ETC2_SRGB_RGB`;
- every other dword of the sRGB RGBA descriptor equals the linear RGBA one
  but for word 0 bit 3 (gamma).

The same commit changes two existing pins: the assertion at `:12115`
(`s[1..] == l[1..]`) holds for the RGB pair only, and the reference model in
`src/pvr/backend_csbgen_tests.rs:75-94` and `:132-138` gains the bit for the
class.

```text
cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --lib pvr::backend::tests
```

The host test shows the word, not the picture: no TPU runs on the host.

### Cases expected to pass

The 40 of section 2, if section 4 is right: 36
`texture.wrap.etc2_eac_srgb8_alpha8.*` and 4
`texture.format.compressed.etc2_eac_srgb8_alpha8_*`. The board check is
those two filters (tree rows 41 and 39) on the AM62P; the other 364 cases of
the family must stay Pass. No other case of the TSV uses this class.

## 6. Alternative: decode it on the CPU (a `src/gl` change)

If the board still fails with the bit set, hold the format as the six are
held: decoded at upload into SRGB8_ALPHA8, a class the board samples
correctly (the uncompressed format's cases and the 40 decoded sRGB
punch-through cases pass). The decoder exists
(`src/gl/etc2.rs:298` `decode_rgba_block`). The changes, named exactly:

- `src/backend.rs:219`: remove `GLES_TEXFMT_ETC2_SRGB_RGBA` from
  `PVR_SAMPLED_TEXFMTS`. Alone this makes the name `GL_INVALID_ENUM` and the
  40 cases NotSupported again.
- `src/gl/texture.rs`, `enum Decode` (`:3808`): a new `RgbaSrgb`.
- `src/gl/texture.rs`, `decoded_format` (`:3834`): the arm
  `GL_COMPRESSED_SRGB8_ALPHA8_ETC2_EAC => (Decode::RgbaSrgb, GL_SRGB8_ALPHA8,
  GL_RGBA, GL_UNSIGNED_BYTE, GLES_TEXFMT_SRGB8_A8, 16, 4)`, taken only when
  `stored_compressed_format` returns `None` for the name, so the V3D and the
  GC7000UL keep their blocks. Every caller that asks `stored_decoded_format`
  before `stored_compressed_format` (`:4450`, `:6213`) keeps the block class
  first for this name.
- `src/gl/texture.rs`, `decode_block_texels` (`:3865`): the `RgbaSrgb` arm
  copies `etc2::decode_rgba_block` texels.
- The unit test at `:7425` (a name has a block class or a decode class, not
  both) changes to "stored as one of them".

Cost: 32 bits a texel against 8 (4x), and the rules of a decoded texture
(`docs/notes/etc2-eac.md` section 4). Host test: `tests/es3_etc2_eac.rs`
gains the name under `gpu-powervr`.

Why it is not the first choice: it needs `src/gl`, which a PowerVR fix of
this plan must not touch, it costs memory, and it leaves the descriptor
different from Mesa's.

## 7. Native EAC and punch-through (not proposed now)

The six decoded formats pass 240 of 240 on the board, so nothing is owed
here for ES 3.0. Going native would give back memory (R11 4x, the others 8x)
and upload time. It would take:

- `src/backend.rs`: five new `GLES_TEXFMT_*` classes (R11, signed R11, RG11,
  signed RG11, sRGB punch-through; class 3 `ETC2_RGB_PT` exists) and their
  bits in `PVR_SAMPLED_TEXFMTS`. A new class is a `src/gl` matter as well
  (`docs/notes/gl-texture-classes-es3.md`).
- `src/pvr/backend.rs`: `TEXF_*` formats over values 70-74 with swizzles
  (R, 0, 0, 1) and (R, G, 0, 1), Mesa's `alpha_msb` (1 for the punch-through
  pair, 0 for EAC), the arms at `:6985` and in `is_etc2` (`:1364`). The
  signed formats return values in [-1, 1]; their pack info and border colour
  (Mesa `pvr_arch_border.c:151-154`) have not been read for this note.
- `src/gl/texture.rs`: `compressed_format_info` arms for the six, which then
  leave `decoded_format` on a back end whose mask has the class.
- A board run of the 240 cases, since no native EAC or punch-through texture
  has ever been sampled by yakogl on the BXS.

## 8. What is not known

- Whether `alpha_msb` is the cause (section 4). Only the board can say.
- What the failing pictures look like: the records of the 2026-11-28 run
  were not available to this note, only the TSV's message lines.
- The refusal's lines at `ad2b5ed`: the commit is not in this history.
