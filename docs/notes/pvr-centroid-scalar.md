<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# PowerVR: the 7 `qualification_order.variables.valid` fails (S-E) are a repeated output write over the constant registers

Plan #400, item `cause-centroid`. Read-only: no code changes here. It gives
the cause of the seven AM62P (PowerVR BXS-4-64) dEQP-GLES3 Fail lines that
`tools/cts/am62p-notpass-causes.py` files under **S-E** ("centroid scalar
varyings, image wrong; cause open", `docs/es3/backend-caps.md` 11.8), the
host evidence, the code locations and the proposed fix.

Measured at `7183f6713` on the host only (HOST-ONLY: no board was used).
VK-GL-CTS `93bca01`, Mesa 26.2.1 `pco_shc`. Re-checked at `1b6ee0fbc`:
`src/shaderc/online/powervr` and `tests/usc_exec` are unchanged since
`7183f6713`, so the line numbers below hold, and our vertex programs of
section 2.2 and the `1.0, 4.0` and `2.0, 1.0` twins of section 2.4 were
listed again with the same result. The other measurements were not repeated.

**Short answer.** The cause is in the *vertex* shader, and it is neither
`centroid` nor the varyings being scalars. Each of the seven vertex shaders
ends `x0 = 1.0; x1 = 2.0;`. The hardware holds 1.0 and 2.0 in the adjacent
constant registers special 64 and special 65, and the two outputs sit at
the adjacent vertex output dwords 4 and 5. Our output-write epilogue fuses
them into **one `uvsw.write` with a repeat of 2 that starts at special 64**.
The reference compiler never repeats a group over the constant registers:
for the same shader it emits two writes of repeat 1. What a repeat does to
a special-register source is not known to us; the host model assumes it
steps to the next register, which is why the host shows nothing. The fix is
to stop the fusion at the special bank (section 5).

How sure: the cause is found by elimination and by an exact match of the
failing set, not by a pixel read on the board (section 4 says what is
proven and what is inferred, and section 6 gives the one board check that
settles it).

## 1. The cases

All of `dEQP-GLES3.functional.shaders.qualification_order.variables.valid.*`
(`data/gles3/shaders/qualification_order.test:8-295`), each "Image
comparison failed" in `docs/es3/am62p-gles3-notpass.tsv` (rows 11-21, build
`b25997e4`, run 2026-11-27):

| case | `x0` (vertex out / fragment in) | `x1` | `x2` |
|---|---|---|---|
| `invariant_interp_storage_precision` | `invariant smooth centroid` `lowp float` | `flat` `mediump float` | `uniform highp float` |
| `interp_storage_precision` | `smooth centroid` `lowp float` | `flat` `mediump float` | `uniform highp float` |
| `invariant_interp_storage` | `invariant smooth centroid` `float` | `flat` `float` | `uniform float` |
| `invariant_storage_precision` | `invariant centroid` `lowp float` | `mediump float` (smooth) | `uniform highp float` |
| `storage_precision` | `centroid` `lowp float` | `mediump float` (smooth) | `uniform highp float` |
| `interp_storage` | `smooth centroid` `float` | `flat` `float` | `uniform float` |
| `invariant_storage` | `invariant centroid` `float` | `float` (smooth) | `uniform float` |

Every case has the same bodies:

```glsl
// vertex
x0 = 1.0;
x1 = 2.0;
gl_Position = dEQP_Position;
// fragment
float result = (x0 + x1 + x2) / 3.0;
dEQP_FragColor = vec4(result, result, result, 1.0);
```

`values {}` sets no uniform, so `x2` is 0 and the expected picture is
(1 + 2 + 0) / 3 = 1.0, white.

What the seven share is not only the scalar `centroid` input that 11.8
named. They also share two scalar outputs written with the constants 1.0
and 2.0, in that order, at adjacent output dwords. `x1` is `flat` in four
cases and smooth in three, so the flat path is not the common factor.

## 2. What the host shows

A scratch test (not committed; the recipe is in section 7) built the seven
programs through the GL on the PowerVR online back end, with features
`host-test,gpu-powervr,shaderc-online`, and ran the programs a draw is
handed on the host byte model (`tests/usc_exec`).

**2.1 The records and the fragment program are right.** For all seven:

- vertex record: `x0` 1 component at vertex output dword 4, `x1` 1
  component at dword 5, output size 6;
- fragment record: the same two rows with the same `vtxout_off` (the link
  patched them), `uses_w` 1, one uniform dword (0);
- fragment program: `ditrp dest=0 coff=4 woff=0 mode=centroid count=1` for
  `x0`; for a smooth `x1`, `ditrp dest=1 coff=8 woff=0 mode=pixel count=1`,
  and for a flat `x1` the move from coefficient 10 (`coff + 2`); then
  `fadd`, `mbyp shared 0`, `fadd`, `fmul` by the constant 1/3, and the
  pack. This is the layout `coefficient_offsets` gives (W's four, then four
  per component in list order) and the mode pco uses for `centroid`
  (`pco_trans_nir.c:446-447`, `PCO_ITR_MODE_CENTROID`, unconditional);
- on the byte model, with the vertex outputs fed to the coefficients, the
  pixel is `0xffffffff` (white) for all seven, and for the two twins
  without `centroid` (smooth + smooth, smooth + flat).

So the three candidates the item named (varying packing, iterator setup,
the centroid flag) show no defect on the host. `backend-caps.md` 11.8's
proposed assertions (one `ditrp` or flat move per scalar, the two
coefficient sets, centroid on `x0` only) all hold today.

**2.2 The vertex program is where ours differs from the reference.** Ours,
for every one of the seven (32 bytes):

```text
[0000] uvsw.write  rpt=2  imm_addr=4  src special 64     <- x0 and x1 in one group
[000a] uvsw.write  rpt=4  imm_addr=0  src vtxin 0        <- gl_Position
[0018] uvsw.emit.endtask
```

`pco_shc vs` on the same vertex shader (as GLSL 310 es with explicit
locations, through `glslangValidator -V`; 40 bytes, dwords
`0x0800a055 0x00018004 0xa0553000 0x81050800 0x30000001 0x0806a056
0x00048000 0xfff13000 0x0580a044 0xff000000`), decoded with our listing:

```text
[0000] uvsw.write  rpt=1  imm_addr=4  src special 64     <- x0 = 1.0
[000a] uvsw.write  rpt=1  imm_addr=5  src special 65     <- x1 = 2.0
[0014] uvsw.write  rpt=4  imm_addr=0  src vtxin 0        <- gl_Position
[0020] uvsw.emit.endtask
```

The only difference in meaning is the fused repeat over the special bank.
Special 64 is 1.0 (`0x3f800000`) and special 65 is 2.0 (`0x40000000`) in
`prepare.rs` `CONST_REGS` (transcribed from pco's `pco_const_imms.c`), so
the two constants happen to be consecutive registers.

**2.3 The reference compiler never repeats over the constant registers.**

- `pco_shc` on `out vec2 v; v = vec2(1.0, 2.0);` uses 2 temporaries: two
  `mbyp` moves of the constants into temp 0 and temp 1, then
  `uvsw.write rpt=2` from temp 0. On `gl_Position = vec4(1.0);` it uses 4
  temporaries and four moves before the repeat of 4. It pays an
  instruction per component rather than repeat over a constant, even where
  all four components are the same register.
- In the offline reference table (`SHC_BLOB_TABLE`,
  `yakogl::shaderc::mesa_reference`) there are 2,406 non-control groups
  with a repeat above 1. None has a special register as a source, except
  1,241 `pck` groups whose slots 0 and 1 name special 0. No `uvsw.write`
  and no `mbyp` is among them. The 7 `uvsw.write` groups of the corpus
  that read the special bank (`assemble.rs:1091-1093`) all have repeat 1.
- Our own host model already refuses this for arithmetic:
  `tests/usc_exec/mod.rs:1128-1138`, "A constant under a repeat is refused
  rather than guessed at". Its `uvsw.write` arm (`:566-576`) has no such
  refusal and steps `s0.index + k` for any bank. That is the assumption
  that makes the host print white.

**2.4 The fused group picks out exactly the failing set.** The scratch
test compiled every vertex shader of `data/gles3/shaders/*.test` that has
no `${...}` template (197 blocks; 120 compile, 77 are refused, 135
templated blocks were not scanned) and looked for a group with a repeat
above 1 whose source is a special register. 14 programs have one, all
`uvsw.write rpt=2` from special 64:

- the 7 cases of section 1, which fail on the board;
- the 7 `variables.invalid.*_invariant_input` cases, which are
  `expect compile_fail` (the fragment shader is refused) and never draw.

No other scanned program has the group. Twins on the host confirm the
rule: `x0 = 1.0; x1 = 4.0;` (special 64 and 66) and `x0 = 2.0; x1 = 1.0;`
give two writes of repeat 1; `vec2(1.0, 2.0)` gives `rpt=2` from special
64; `vec4(1.0, 2.0, 4.0, 8.0)` gives `rpt=4` from special 64 (specials
64-67 are 1, 2, 4, 8); `vec4(1.0)` gives four writes of repeat 1.

## 3. Why vector `centroid` varyings pass and these scalars fail

It is not the vector/scalar difference.
`linkage.varying.interpolation.centroid` (a `centroid` vec4, not in the
TSV) writes `var = in0;`: its output comes from a vertex input, so the
write reads the vtxin or temp bank, where a repeat is what the reference
compiler emits too. The S-E cases write literal constants, and the
literals are the one pair (1.0 then 2.0) that sits in consecutive constant
registers in output order. A program shows this only when it has two
adjacent constant-valued output dwords whose constants are adjacent
registers. (The ES 2.0 shader library is not in the VK-GL-CTS checkout this
item used, so its `qualification_order` cases were not scanned.)

## 4. The cause, and what is proven and what is inferred

**Cause.** `build_output_writes` (`src/shaderc/online/powervr/assemble.rs:1203-1240`)
fuses a run of writes into one `uvsw.write` with a repeat whenever bank,
register and address are consecutive (`:1209-1218`). The test at `:1214`
does not look at which bank it is. `UVSW_WRITE_BANKS` (`:1094-1095`) admits
`Bank::Special`, and `vertex_output_writes` (`:1162-1164`) passes a
constant through as its special register. So two constants in adjacent
special registers written to adjacent dwords become a repeat over the
special bank, a group the reference compiler does not emit.

Proven on the host:

- the fragment program, the varying records, the link and the coefficient
  layout of the seven cases are as designed and give white on the model;
- our vertex program differs from pco's in exactly this one group;
- pco avoids the form in all three shapes tried, and the reference corpus
  has no instance of it in 2,406 repeated groups;
- the set of scanned dEQP programs that contain the group is the failing
  set (plus cases that never draw).

Inferred, not measured: that the hardware does not step a special-register
source under a repeat, so `x1` receives something other than 2.0. If the
source stays at special 64, both outputs are 1.0 and the picture is
(1 + 1 + 0) / 3 = 0.667, RGB 170 instead of 255. No board log with the
pixel values was available to this item, and the TSV keeps only "Image
comparison failed". If the dEQP log of row 15 shows another value, the
repeat reads something else, but the group is still the cause to remove.

Not excluded by the host: a hardware difference of `ditrp` at
`mode=centroid` with `count=1`. Nothing points to it. The same instruction
with `count=4` passes on the board, smooth scalars pass, the surface is
single-sampled (the dEQP image has no 4x config), and pco emits the same
word. The board check of section 6 separates the two.

## 5. Proposed fix (not applied here)

Owner: `src/shaderc/online/powervr`. No `src/gl` change and no `src/pvr`
or `driver/` change.

1. `src/shaderc/online/powervr/assemble.rs`, `build_output_writes`
   (`:1203`): a run never extends over the special bank. In the loop at
   `:1212-1218`, break when `w.bank == Bank::Special` (the run stays 1).
   The seven vertex shaders then become two repeat-1 writes from special 64
   and special 65 followed by the position write, which is pco's program.
   Update the function's doc comment (`:1183-1202`): "a run consecutive in
   both becomes one group" holds for temp and vtxin only. The fixed
   `backend_group` calls at `:2662-2663` read vtxin and need no change.
   The cost is one 10-byte group per extra constant component. Moving the
   constants into temporaries first, as pco does for a vector, is not
   needed: a repeat-1 write from a special register is in the corpus (7
   groups) and in pco's output above.
2. `tests/usc_exec/mod.rs`, the `uvsw.write` arm (`:566-576`): refuse
   `k > 0` on the special bank, as the arithmetic arm does at `:1136-1138`,
   so the model can no longer accept the group silently.
3. Host test, in `tests/es3_pvr_centroid.rs` (same header and features:
   `host-test,gpu-powervr,shaderc-online`), for example
   `constant_outputs_are_not_written_by_a_repeat_over_special`. It builds
   the seven vertex shaders verbatim plus `vec2(1.0, 2.0)` and
   `vec4(1.0, 2.0, 4.0, 8.0)`, and asserts that no non-control group with
   a repeat above 1 has a special-register source, and that the
   `storage_precision` vertex program decodes to the four groups of
   section 2.2 (pco's). With the model change of step 2 it also runs each
   vertex program on the byte model and checks dwords 4 and 5 are 1.0 and
   2.0.
4. Generated files: `tests/reference/*.rs` and `tests/fixtures/` hold
   compiled programs. Any vertex program there that has the fused group
   changes bytes and is regenerated in the same commit. None of the 120
   scanned dEQP programs outside `qualification_order` has it, so the
   expected churn is small, but the gate compares the bytes.
5. An audit worth its own item: other builders that fuse a run without
   looking at the bank. The fragment side is safe on the host today only
   because the model refuses the form, so a search of the built programs
   for "repeat above 1 with a special source" (the scan of section 2.4,
   extended to fragment shaders) would say whether any exists.

## 6. The board check that settles it

One run of row 15's `qualification_order` cases on the AM62P, either:

- at the current build, keeping the dEQP log: the result picture is
  uniform RGB 170 if the repeat does not step the special register; or
- after the fix: the seven cases pass and move from S-E to no cause.

A sharper A/B that needs no dEQP: a `gl_test` case that draws the
`storage_precision` program and a twin with `x1 = 4.0` (and
`(x0 + x1) / 5.0`). The twin has no fused group; if only the first is
wrong, the repeat is the cause and centroid is not.

## 7. How this was measured

All on the host, in a scratch test that was deleted afterwards (nothing but
this note is committed):

- the GL harness of `tests/es3_pvr_vout64.rs` (a stand-in back end that
  copies what a draw is handed), with `dEQP_Position` bound to location 0,
  the seven programs of section 1 and two twins without `centroid`; the
  vertex program run on `usc_exec::run_binary`, its output dwords fed to
  the fragment program's coefficients (`coeff[o + 4c]` and the flat
  constant at `+ 2`), W's set at 1.0, the fragment uniform block copied
  into the shared registers;
- the programs listed with `powervr::listing::group_text`;
- the dEQP scan: every `vertex "" ... ""` block of
  `data/gles3/shaders/*.test` without `${`, compiled with
  `SHC_ONLINE.compile`, each group decoded with `decode_group` and tested
  for `rpt > 1`, a non-control ALU type, a non-`pck` operation and a
  special-bank slot 0;
- the corpus scan: the same test over `SHC_BLOB_TABLE`;
- the reference: `glslangValidator -V -S vert` then `pco_shc vs`, the
  printed dwords decoded with the same listing.

Command: `cargo test --no-default-features --features
host-test,gpu-powervr,shaderc-online --test <scratch> -- --nocapture`.
