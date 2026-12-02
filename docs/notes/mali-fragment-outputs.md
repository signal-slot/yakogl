<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali: several fragment outputs (case 55) and the fragment operand shapes of cases 91 and 192

Study for plan #153 (the sweep refusals of `board-ref record 2026-10-23-s6-discard/`,
issue #31). Mesa 26.2.1, `$CONNECTED_DEPS_DIR/mesa-pan/mesa-26.2.1`; `M/` below
is its `src/`. Every word quoted is from a reference recorded with
`tools/mali/drm_shim_ref.sh` (Mesa's panfrost on drm-shim, GPU id 0xa867):

| prefix in `tools/mali/testdata/` | program | extra `gl_ref.py` options |
|---|---|---|
| `fsout_55_es3mrt` | `es300/mrt2.{vert,frag}` (case 55; see below) | `--mrt 2` |
| `fsout_106_mrt3` | `es300/mrt3.{vert,frag}` (case 106, three outputs) | `--mrt 3` |
| `fsout_91_hdrscale` | `tools/shaders/es100/hdrquad.vert` + `hdrscale.frag` (case 91) | |
| `fsout_91_hdrcolor` | `tools/shaders/es100/hdrquad.vert` + `hdrcolor.frag` (case 91, compiles today) | `--blend-func ONE,ONE_MINUS_SRC_ALPHA` |
| `fsout_192_uni`, `fsout_192_coord` | `tools/shaders/gltest/position_only.vert` + `predlive_fs_{uni,coord}.frag` (case 192) | `--uniform-values` |

Each has `.stdout`, `.stderr` (the NIR and the disassembly of both stages,
BIFROST_MESA_DEBUG=shaders), `.trace` (pandecode: programs, FAU, blend,
framebuffer and render target descriptors) and `.expect.json`
(`pan_ref_diff.py extract --draw`: the program bytes and FAU words).

`gl_ref.py` got `--mrt N` for this: an ES 3.0 context, N RGBA8 colour
attachments, `glDrawBuffers(0..N-1)`. (gl_test case 55 itself drew two
attachments without `glDrawBuffers` until 2026-12-02; Mesa then writes
attachment 0 only, and the reference wants both targets. The case calls
`glDrawBuffers` for both now, since a new framebuffer object here draws to
attachment 0 alone as well.) The second half of case 91 (blending into
an RGBA16F target) is not drawn: `gl_ref.py` has RGBA8 targets only.

**Why the first attempt had no references.** `drm_shim_ref.sh run` put the shim
on `LD_PRELOAD` and ran the draw under `stdbuf -o0`. The `stdbuf` of this host
(uutils coreutils, Ubuntu 26.04) *replaces* `LD_PRELOAD` with its own
`libstdbuf.so`, where GNU's appends: the shim never loaded into python and
`eglInitialize` failed (`failed to create dri2 screen`). Found by running
`gl_ref.py` without `stdbuf`, which draws. The script now puts the shim on
`LD_PRELOAD` inside `stdbuf` (`stdbuf -o0 sh -c 'LD_PRELOAD=shim:$LD_PRELOAD exec ...'`);
every other `run` works on such a host with it.

To record again, from the repository root (`W` = the Mesa drm-shim install, built by the commands in `docs/notes/mali-fs-vector-builtins.md`):

```sh
export MESA_PAN_TREE=$CONNECTED_DEPS_DIR/mesa-pan/mesa-26.2.1
W=$CONNECTED_DEPS_DIR/mesa-shim; T=tools/mali; D=$T/testdata
$T/drm_shim_ref.sh run $W tools/shaders/es300/mrt2.vert tools/shaders/es300/mrt2.frag $D/fsout_55_es3mrt --mrt 2
$T/drm_shim_ref.sh run $W tools/shaders/es300/mrt3.vert tools/shaders/es300/mrt3.frag $D/fsout_106_mrt3 --mrt 3
$T/drm_shim_ref.sh run $W tools/shaders/es100/hdrquad.vert tools/shaders/es100/hdrscale.frag $D/fsout_91_hdrscale
$T/drm_shim_ref.sh run $W tools/shaders/es100/hdrquad.vert tools/shaders/es100/hdrcolor.frag $D/fsout_91_hdrcolor --blend-func ONE,ONE_MINUS_SRC_ALPHA
$T/drm_shim_ref.sh run $W tools/shaders/gltest/position_only.vert tools/shaders/gltest/predlive_fs_uni.frag $D/fsout_192_uni --uniform-values
$T/drm_shim_ref.sh run $W tools/shaders/gltest/position_only.vert tools/shaders/gltest/predlive_fs_coord.frag $D/fsout_192_coord --uniform-values
$T/pan_ref_diff.py extract $D/fsout_<name>.trace --draw > $D/fsout_<name>.expect.json    # each
```

## Case 55 `es3mrt`: two outputs

**Shader.** `tools/shaders/es300/mrt2.frag` (= `gl_test_mrt_fs_src`): highp,
`layout(location = 0) out vec4 o_first; layout(location = 1) out vec4 o_second;`
`o_first = u_clear.first; o_second = u_clear.second;`. The `fsout_55_es3mrt`
reference was recorded from the shader case 55 linked before (#1509): the
same shape (a struct of two vec4 uniforms, two outputs), other names
(`ubuf.clearColor0/1`, `fragOutput0/1`). Record it again with the command
above when the shim is at hand. Case 106
(`tools/shaders/es300/mrt3.frag`, three constant outputs) has the same refusal.

**Refusal site.** `src/shaderc/online/mali/nir_fs.rs:1882-1884` in `layout()`:
`m.outputs.iter().any(|o| o.kind != IoKind::Colour || o.location != 0)` returns
`MaliError::FragOutput` (text `mod.rs:422`; the vertex-side twin is `nir.rs:1424`).
The frame is not reached.

**Mesa's NIR** (`fsout_55_es3mrt.stderr:201-216`):

```
%0 = load_cumulative_coverage_pan
%2 = load_ubo(0, 0) vec4                      ; clearColor0
%4 = atest_pan(%0, %2.w)                      ; ONE atest, on output 0's alpha
%5 = load_blend_descriptor_pan (base=0)
     blend_pan(%4, %5, %2)   FRAG_RESULT_DATA0
%6 = load_blend_descriptor_pan (base=1)
%8 = load_ubo(0, 16) vec4                     ; clearColor1
     blend_pan(%4, %6, %8)   FRAG_RESULT_DATA1   ; the same %4
```

`pan_nir_lower_fs_outputs.c` (`M/panfrost/compiler/`) makes this: one `atest_pan`
(on the alpha of colour 0: "alpha values refer only to the alpha component of
the output linked to colour number zero"), then per written slot `i` a
`load_blend_descriptor_pan(base = i)` and `blend_pan(coverage, desc, colour,
location = FRAG_RESULT_DATA0 + i)`. `outputs_written: 4-5`. There is no
`ST_TILE` on Valhall: every render target ends in one `BLEND`, blended or not.

**The words to match** (`fsout_55_es3mrt.expect.json`, "fs.fragment"):

```
MOV.i32 r0, atest-param
ATEST   r60, r60, u3[1], r0                     ; u3[1] = clearColor0.w
MOV.i32 r2, u3 ; MOV.i32 r3, u3[1] ; MOV.i32 r0, u2 ; MOV.i32 r1, u2[1]
BLEND.f32 r0:r1:r2:r3, r60, blend_descriptor_0, blend_descriptor_0[1], _.h00, sr_count:4, sr_count_2:2   ; target:0x2
IADD_IMM.i32 r48, program_counter.w0, #0x8 ; BRANCHZI.eq.absolute 0x0, blend_descriptor_0.w1
MOV.i32 r2, u5 ; MOV.i32 r3, u5[1] ; MOV.i32 r0, u4 ; MOV.i32 r1, u4[1]
BLEND.f32 r0:r1:r2:r3, r60, blend_descriptor_1, blend_descriptor_1[1], _.h00, sr_count:4, sr_count_2:2   ; .end, target:0x0
IADD_IMM.i32 r48, 0x0, #0x0 ; BRANCHZI.eq.absolute 0x0, blend_descriptor_1.w1
```

- Both `BLEND`s read the colour in **r0-r3** (it is moved in again before each
  `BLEND`) and the one coverage word `r60` that `ATEST` wrote. Only the alpha comes
  straight from the uniform (`u3[1]`); the colour is `MOV`ed into place.
- Each `BLEND` is followed by an `IADD_IMM r48 / BRANCHZI` stub through the
  descriptor's second word (the blend-shader call). **The stubs differ**: see
  "The BLEND word" below. Only the last `BLEND` has `.end`.
- FAU: `blend_descriptor_<rt>` is a 64-bit FAU slot, `BIR_FAU_BLEND_0 + rt`
  (`bifrost_compile.c:1626-1631`), after the uniform words; the uniforms are the
  8 words `u2..u5` (two vec4s).

### The BLEND word: `target`, the stub and the colour copy

Words are `fsout_55_es3mrt.expect.json` ("fs.fragment", byte offset = 8 x word
index) unless said otherwise; `fsout_106_mrt3` is the three-output twin. Checked
against Mesa 26.2.1 (`B/` = `src/panfrost/compiler/bifrost/`).

**1. `target:0x2` is `branch_offset >> 3`, not `blend_target`.** The disassembler
prints the 8-bit field at bits 8-15 of the word. In `va_pack.c`
(`B/valhall/va_pack.c:999-1010`) the `BLEND` case packs
`(I->branch_offset >> 3) << 8` (with errors for an offset that is unaligned or over
2040, `:1005-1008`), and nothing else goes there. `I->blend_target`
(`B/compiler.h:687`, set from the NIR `io.location` at
`B/bifrost_compile.c:1701`) is read only by the Bifrost packer (`B/bi_pack.c:678`);
`va_pack.c` never reads it. So the render target is chosen **only** by the
descriptor FAU slot, `src0`: low byte `0xf0 + 2 x rt`
(`VA_FAU_SPECIAL_PAGE_0_BLEND_DESCRIPTOR_0 + rt`, `va_pack.c:100-101`).
Words:

| program | word offset | word | byte 1 (`target`) | src0 byte |
|---|---|---|---|---|
| 55 `BLEND` rt 0 | 0x30 | `007f4008323c02f0` | `0x02` | `0xf0` |
| 55 `BLEND` rt 1, `.end` | 0x68 | `787f4008723c00f2` | `0x00` | `0xf2` |
| 106 rt 0 / 1 / 2 | 0x20 / 0x48 / 0x70 | `007f4004333c02f0` / `007f4004733c02f2` / `787f4004b33c00f4` | `0x02` / `0x02` / `0x00` | `0xf0` / `0xf2` / `0xf4` |
| 91 `hdrscale`, `hdrcolor` (one RT, `.end`) | 0x38 / 0x20 | `787f4004b33c00f0` / `787f4004333c00f0` | `0x00` | `0xf0` |

(`0x78` in the top byte of the `.end` words is the flow field; the others have
`0x00`.) rt 0 and rt 1 of 55 differ in four bytes only: byte 7 (flow `.end`),
byte 3 (`0x32` / `0x72`: bit 6 is the message slot, 0 / 1), byte 1 (`target`) and
byte 0 (`src0`). 55 and 106 differ further in bytes 3-4 (the register format:
f32 `0x08`, f16 `0x04`).

**2. A `BLEND` that is not the last skips its stub: `branch_offset` = 16.**
`va_lower_blend` (`B/valhall/va_pack.c:1173-1202`) puts `IADD_IMM r48 = pc + 8` and
`BRANCHZI.eq.absolute 0x0, desc.w1` after every `BLEND`; `prolog_length` is
`2 * 8` (`:1184`) and, if the `BLEND` is not `VA_FLOW_END`,
`I->branch_offset = prolog_length` (`:1199-1200`). The ISA text says why
(`B/valhall/ISA.xml:1745-1752`): with fixed-function blending a `BLEND` without
termination "acts as a relative branch, branching with the offset specified as
`target`", so that "the subsequent instructions" (the stub) "are skipped"; with a
blend shader the branch is ignored and the stub runs. The offset is relative to the
instruction after the `BLEND`: in 55 the `BLEND` at 0x30 jumps to
0x38 + 16 = 0x48, the first `MOV` of rt 1 (`0091c2000000008a`), over the
`IADD_IMM` at 0x38 (`0710f000000008fe`, immediate 8) and the `BRANCHZI` at 0x40
(`002fc1100000f1c0`). In 106, 0x20 -> 0x28 + 16 = 0x38 and 0x48 -> 0x50 + 16 =
0x60, both `MOV`s. The `IADD_IMM` immediate 8 is `prolog_length - 8` (`:1194`): the
return address of a blend shader, the instruction after the `BRANCHZI`.

**3. The last `BLEND` ends the shader.** `.end` (`VA_FLOW_END`), `branch_offset` 0
(no `target`), and its stub is `IADD_IMM r48, 0x0, #0x0` (`va_pack.c:1191-1192`;
word 0x70 `0110f000000000c0` in 55) then the same `BRANCHZI`; the call is taken
only if the descriptor's second word is non-zero.

**4. The colour copy is guarded.** `bifrost_compile.c:1686`,
`if (b->shader->nir->info.outputs_written >> FRAG_RESULT_DATA1)`, builds the colour
again with `bi_make_vec_to(b, rgba, {rgba x4}, {0,1,2,3}, 4, size)` (`:1687-1690`)
"since BLEND inputs are precoloured to R0-R3", just before `bi_blend_to` (`:1698`).
The guard holds for 55 (`outputs_written: 4-5`, `fsout_55_es3mrt.stderr:186`) and
106 (`4-6`, `:211`) and not for the one-output programs (`hdrscale`, `hdrcolor`: bit
4 only). It adds no instruction of its own that survives to the words: the BIR
shows one `COLLECT` per `BLEND` in both cases, and the words are `MOV`s into
r0-r3 (55: `r2, r3, r0, r1` for each target, 0x10-0x28 and 0x48-0x60; in 106: r0, r1).
What differs between one and many outputs is not seen in the words, so a compiler
that emits, per target, the colour in r0.. (as the existing single-output rows do)
needs no separate copy step.

**What `src/shaderc/online/mali` must emit** (consequence):
- Per target `rt`: the colour into r0..r3 (r0..r1 for fp16), the `BLEND` with
  descriptor slot `0xf0 + 2 x rt` (`Special::BlendDescriptor0` is rt 0 only,
  `pack.rs:30`, `nir_fs.rs:3586`, `:4201`, `:4331`, `preload.rs:72`: it needs the
  rt), and its `BRANCHZI` source `desc_<rt>.w1`.
- `pack.rs:lower_blend` (`:697-713`) refuses a `BLEND` that is not the last
  (`Defect::BlendNotLast`; its comment cites `va_pack.c:1172-1202`). It must insert the stub after every `BLEND` and give a
  `BLEND` without `.end` the offset 16 in `target` (`branch_offset` at
  `pack.rs:717` returns 0 for `Blend`); the `IADD_IMM` of a non-last stub is
  `r48 = program_counter + 8` (`IADD_IMM.i32 r48, program_counter.w0, #0x8`), the
  last one `r48 = 0`.
- Only the last `BLEND` carries `.end`; the `ATEST` is once, before the first.
- Test: the 55 and 106 words above, byte for byte.

**What the frame must build for an MRT framebuffer** (`fsout_55_es3mrt.trace`):

- **Blend array**: `Blend RT 0` and `Blend RT 1` (lines 533-598), consecutive 16-byte
  descriptors, identical but for `Fixed-Function: RT: <i>` (`Enable: true`, the
  src/zero opaque equation, `Color Mask: 15`, `Num Comps: 4`, RGBA8 conversion). Our
  `frame.rs:2847` hard-codes the `BLEND_DESC` pointer's count as 1
  (`tagged(blend.gpu, 1, ...)`); the tag is the count.
- **DCD1** `Render Target Mask: 0x3` (line 664; `0x7` for three, `fsout_106`); ours is
  `fs.meta.colour_outputs & 1` (`frame.rs:2942`).
- **Framebuffer descriptor**: `Render Target Count: 2` (line 709),
  `Color Buffer Allocation: 8192` (2 x 4096: 1024 pixels x 4 bytes per target; 12288
  for three), `Effective Tile Size: 1024` (unchanged by a second RGBA8 target).
- **Render target descriptors** (`Color Render Targets`, line 856): one per target in
  order; `Internal Buffer Offset` 0 for target 0, **4096** for target 1 (8192 for
  target 2), i.e. the previous offsets plus tile pixels x bytes per pixel. Each has
  its own writeback address/stride and clear colour (Mesa's are AFBC; ours are
  the single-RT frame's format, so only the offsets, addresses and clears are
  taken from this).
- Nothing else changes: one tiler context, the same jobs.

**Implementation order** (cases 55, 106):
1. Selector: `layout()` accepts `IoKind::Colour` at locations 0..7; the fragment
   program emits the `ATEST` on output 0's alpha and, per output, the colour copy
   to r0-r3 and one `BLEND` as above, with the `target`, stub and `.end` rules of "The BLEND word". Constant outputs (106) first: its `ATEST`
   takes the literal `0x3F800000` and the colours are `MOV`s of constants
   (`fsout_106_mrt3.trace`).
2. FAU: `blend_descriptor_<rt>` entries after the uniform words, one per output.
3. Frame: `BLEND_DESC` with `n` descriptors (`RT: i`), the mask, the RT count, the
   colour buffer allocation and the per-target offsets and RT descriptors
   (`Target` becomes up to 8); host tests against both traces.
4. Board: cases 55 and 106 x2 (a board item, not this study).

### What the compiler does now (cases 55 and 106, compiler only)

Steps 1 and 2 above are in `src/shaderc/online/mali`; the tests
`case55_two_fragment_outputs_are_byte_equal_to_mesa_26_2_1` and
`case106_three_constant_outputs_are_byte_equal_to_mesa_26_2_1` (tests.rs)
match `fsout_55_es3mrt` and `fsout_106_mrt3` ("fs.fragment") word for word,
with the FAU words, register count and preload.

- `nir_fs.rs`: the walk keeps the outputs at locations 1..7 in `Fs::targets`;
  `layout()` admits `IoKind::Colour` at locations below `MAX_TARGETS` (8) when
  each further one is a `vec4` of output 0's type. After output 0's `BLEND`
  each further target gets its own (`blend()`, descriptor `rt`) on the one
  `ATEST` coverage: the fp32 tail of `select_highp` (55) collects the words as
  computed; the fp16 pair path `select` (106) takes each target's two fp16
  words as constants.
- `bir.rs` `Special::BlendDescriptor(rt)` (src0 `0xf0 + 2 rt`) and
  `Special::ProgramCounter` (page 3, entry 15; `pack.rs` `tail` sets FAU page 3
  for the instruction that reads it). `pack.rs` `lower_blend` puts the stub
  after every `BLEND`: `r48 = program_counter + 8` for one without `.end`,
  `r48 = 0` for the last; `branch_offset` gives a `BLEND` followed by the
  first form 2 instructions (16 bytes, `target:0x2`). `Defect::BlendNotLast`
  is gone.
- The record states the targets: `MaliShader::colour_outputs`, bit i = target
  i (0b11 for 55, 0b111 for 106, 1 for every one-output program, 0 for a
  vertex shader). `src/mali/program.rs` `StageMeta::meta` still sets
  `ShaderMeta::colour_outputs` from the stage alone (1 for a fragment shader);
  wiring it to the record's value is the frame side's step.

Still refused with `FragOutput` (no reference of where Mesa puts the code):
a further target whose lanes are not all uniform words or constants (a
computed or varying value, a texel), one in a shader with an `if`, a loop, a
discard or a look-up, a further target in the fp16 mask-colour tail of
`select_highp`, a uniform word in a mediump further target, and an output
past location 0 that is not a `vec4` of output 0's type. A struct uniform's
member without a precision qualifier now takes highp in a highp shader (55's
`u_clear.first`; before, it counted as mixed precision).

## Case 91 `hdrblend`: `texture2D(hdr, v_uv) * 0.25`

**Shader that refuses.** `tools/shaders/es100/hdrscale.frag`
(`corpus-verdicts.txt:43`; `hdrcolor.frag` is `ok`):

```glsl
precision mediump float;
uniform sampler2D hdr;
varying vec2 v_uv;
void main() { gl_FragColor = texture2D(hdr, v_uv) * 0.25; }
```

**Refusal site.** `src/shaderc/online/mali/nir_fs.rs:2298-2300` in `select()`:
`f.prods & !ADMITTED != 0` returns `MaliError::FsOperandForm` (`mod.rs:416`).
Reading `ADMITTED` (`nir_fs.rs:263-`), the refused production is a `Tex` result
as a product operand: its admitted places are the output and the two sum
places only. (From the source; our compiler was not run on it.)

**Mesa's NIR and words** (`fsout_91_hdrscale.stderr:294-364`):

```
%4 = (float16)tex ... 2D                       ; 16x4
%5 = load_const 0.25 (0x3400)
%6 = fmul %4.xy, %5.xx ; %7 = fmul %4.zw, %5.xx          ; 16x2 each
%10 = atest_pan(coverage, %7.y)
blend_pan(%10, desc, vec4 %6.x, %6.y, %7.x, %7.y)        ; src_type float16
```
```
r0:r1 = LD_VAR_BUF_IMM.f32.v2.f32.f32.center.store r61, index:0
r2 = MOV.i32 u2 ; r3 = MOV.i32 u256
r0:r1 = TEX_SINGLE.skip.rgba.2d.f16.computed_lod r0:r1, r2, r3, sr_count:2
FMA.v2f16 r0, r0^, 0x34000000.h11, 0x0.neg
FMA.v2f16 r1, r1^, 0x34000000.h11, 0x0.neg
ATEST r60, r60^, r1^.h1, atest_datum
BLEND.f16 r0:r1, r60, blend_descriptor_0, ..., sr_count:2, sr_count_2:2
```

**The rule in Mesa.** None: `fmul(tex, 0.25)` matches no algebraic rule (the
special constants are `-1.0` and `2.0`, `nir_opt_algebraic.py:296,313-315`). A
product is `FMA(a, b, -0.0)` on Valhall; in the mediump pair form it is
`FMA.v2f16 t, c, -0.0`, with the constant the *inline* `0x34000000` (0.25 in the high
half, `.h11` for both lanes). The texel words are the `TEX_SINGLE` destination
and are the FMA's **first** source in place (no copy): the two FMAs write r0 and r1
over it, `BLEND` takes `r0:r1` as they are (no `MKVEC`/`MOV`), and `ATEST` reads
`r1.h1`, the second FMA's high half.

**Matching.** Admit `prod(Tex, MulA)` in `ADMITTED` and let `select()` place a `Tex`
leaf as the FMA's A source, writing over its own register; the constant is the
inline half pair the `Const x Half` rows already draw. Then `hdrscale.frag` moves
to `ok` in `corpus-verdicts.txt`. The femtovg shaders that multiply a texel by a
colour (`fill_image*`, `filter_image*`) share the production and may need more.

**Implementation order**: (1) `ADMITTED` + the operand code; (2) a host test of the
program against `fsout_91_hdrscale.expect.json` (bytes and FAU); (3) the RGBA16F
target and blend of the case's second half are the frame's and need their own
reference (`gl_ref.py` has RGBA8 only; a float target's `blend.float_equation`
is `pan_cmdstream.c:392-394`).

## Case 192 `predlive`: `a = u_q * 3.0; ... r = a * 2.0`

**Shader that refuses.** `tools/shaders/gltest/predlive_fs_uni.frag`
(`corpus-verdicts.txt:250`; its `_coord` twin refuses with another text,
`FragCoordMediump`, `:249`, the mediump-`gl_FragCoord` item; words in `fsout_192_coord`):

```glsl
precision highp float;
uniform float u_x, u_q, u_a, u_b;
void main() {
  float a = u_q * 3.0;   float b = u_a + 0.125;
  float r, s;
  if (u_x > 0.0) { r = a * 2.0; s = b - a; } else { r = b * 0.5; s = a + b; }
  gl_FragColor = vec4(r, s, a, b);
}
```

**Refusal site.** `src/shaderc/online/mali/nir.rs:1155-1160`: the `Alu::Fmul if
self.user && consts[..2]... && (self.is_const_product(a) || self.is_const_product(b))`
arm (`is_const_product`, `:1212`) returns `MaliError::ArithConstant` (`mod.rs:359`);
its comment says Mesa folds the two constants "in an order not transcribed".
The sibling arms (`:1128-1130` fneg of fneg in a product, `:1141`, `:1167-1170`
ffma by +-1.0) do not apply here.

**Mesa's NIR** (`fsout_192_uni.stderr:236-262`):

```
%3  = fmul u_q, 3.0                ; a
%5  = fadd u_a, 0.125              ; b
%7  = fmul 6.0, u_q                ; then-arm r = a*2.0, FOLDED: 6.0 * u_q
%8  = fneg %3
%10 = fmul %5, 0.5                 ; else-arm r
%11 = flt_pan 0.0, u_x
%12 = bcsel_pan %11, %8, %3        ; s = b + (c ? -a : a)
%13 = fadd %5, %12
%14 = bcsel_pan %11, %7, %10       ; r
```

Mesa **does** fold `2.0 * (u_q * 3.0)` to `6.0 * u_q`, although `a` has other uses.

**The rules in Mesa** (`M/compiler/nir/nir_opt_algebraic.py`):
- The fold is the constant-reassociation rule at **line 2406**,
  `(('~fmul', '#a', ('fmul', b, '#c')), ('fmul', ('fmul', a, c), b))`: the `~` marks the
  contractable (not `exact`) form, the match is commutative, so
  `fmul(fmul(u_q, 3.0), 2.0)` gives `#a = 2.0`, `b = u_q`, `#c = 3.0`. It has **no
  `is_used_once`**, which is why `a` staying alive for `gl_FragColor.z` does not stop
  it. `fmul(a, c)` is constant-folded to 6.0 and is the **first** operand of the
  new product. The neighbour at 2394 (`is_used_once` inner product of two
  non-constants, one constant outside) does not match.
- `s = b - a` and `s = a + b` in the two arms become `b + bcsel(c, -a, a)`: the
  `bcsel(c, fadd(b, x), fadd(b, y)) -> fadd(b, bcsel(c, x, y))` rules of the `fadd`
  loop near `nir_opt_algebraic.py:4139-4142` (one arm `is_used_once`), after
  `b - a` is `fadd(b, fneg(a))`.
- No `ffma` is made: each product has several uses and the sums take the
  `bcsel` result.

**Mesa's words** (`fsout_192_uni.expect.json`, "fs.fragment"; `.h0` = low half of a register):

```
MOV.i32.discard r0, u2.w1                      ; u_q into a register
FMA.f32 r0, u4.w0, r0^, 0x0.neg               ; 6.0 * u_q   (u4.w0 = 6.0): the folded r
FADD_IMM.f32 r1, u3.w0, #0x3E000000            ; b = u_a + 0.125
FMA.f32 r2, r1, 0x38000000.h1, 0x0.neg         ; b * 0.5 (inline half constant)
FCMP_OR.f32.lt.m1 r3, 0x0, u2.w0, 0x0          ; u_x > 0.0
CSEL.u32.eq r0, r3, 0x0, r2^, r0^              ; r = c ? 6*u_q : 0.5*b
MOV.i32 r2, u3.w1 ; FMA.f32 r2, u2.w1, r2^, 0x0.neg      ; a = u_q * 3.0 (3.0 = u3.w1 into a register)
FADD.f32 r4, r2.neg, 0x0.neg ; CSEL.u32.eq r3, r3^, 0x0, r2, r4^ ; FADD.f32 r3, r1, r3^   ; s
FADD.f32 r3.h0 / r0.h0 / r1.h0 / r2.h0, x, 0x0.neg      ; f32 to f16 narrowing of s, r, b, a
MKVEC.v2i16 r0, r0^.h0, r3^.h0 ; MKVEC.v2i16 r2, r2^.h0, r1.h0
ATEST r60, r60^, r1^.h0 ; MOV.i32 r1, r2^ ; BLEND.f16 r0:r1, ... (+ return stub)
```

FAU: `u2 = (u_x, u_q)`, `u3 = (u_a, 3.0)`, `u4 = (6.0, 0)`; `u_b` is unused.
Operand placement is the one the existing rows draw: the first NIR source of a
product stays in the FAU and the second goes through a `MOV` into a register
(a constant and a uniform are two FAU slots; one per instruction):
`fmul(u_q, 3.0)` is `FMA u2.w1, r(3.0)`, `fmul(6.0, u_q)` is `FMA u4.w0, r(u_q)`.

**How `src/shaderc/online/mali` matches it.** Do not refuse; apply Mesa's rule in
the NIR reader (`nir.rs`, at this arm): for `Fmul` with a constant `#a` and the
other operand a `Fmul` of a value `b` and a constant `#c`, build `Fmul(Const(a*c), b)`
with the f32 product (round to nearest, as NIR's constant folding does), the
constant *first*, and keep the inner product for its other uses. Mesa's condition
is only the non-`exact` form (every shader here) and no use count. Leave the
`fneg(fneg)` and `ffma(+-1.0)` arms refusing. The `bcsel` hoist is a second rule;
check it with the same reference.

**Implementation order**: (1) replace the `ArithConstant` return of this arm by the
fold; (2) a host test: `predlive_fs_uni.frag` against `fsout_192_uni.expect.json`
(words and FAU); (3) the `fadd`/`bcsel` hoist if the byte comparison stops there;
(4) `_coord` is the mediump `gl_FragCoord` item (`fsout_192_coord`:
`U16_TO_F32 r59.h00`, `FCMP_OR.v2f16.lt.m1` against `u4`, `S16_TO_S32`); (5) case
192 on the board is a sweep case.

## Summary

| case | refusal site | what the reference shows | first step |
|---|---|---|---|
| 55 | `nir_fs.rs:1882-1884` (`FragOutput`); frame `frame.rs:2847`, `:2942` | one `ATEST` on output 0's alpha, per RT the colour in r0-r3 and a `BLEND` on `blend_descriptor_<rt>` (src0 `0xf0 + 2 rt`; `target` = `branch_offset >> 3` = 2 unless last; stub skipped by offset 16); two blend descriptors (`RT: i`), mask 0x3, RT count 2, buffer offsets 0/4096 | accept locations 0..7, constant outputs (106) first |
| 91 | `nir_fs.rs:2298-2300` (`FsOperandForm`), (Tex, product) | `FMA.v2f16 r0, r0, 0x34000000.h11, -0.0` per texel pair, in place | admit `prod(Tex, MulA)` |
| 192 | `nir.rs:1155-1160` (`ArithConstant`), `is_const_product` | Mesa folds `2.0 * (u_q * 3.0)` to `6.0 * u_q` (`nir_opt_algebraic.py:2406`, no use-count condition) | do the fold instead of refusing |
