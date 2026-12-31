<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# ES 3.0 float colour targets: the decision, its options and the rows each moves

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`, `93bca01861b0e3ef3c387027a9791e6d065f900c`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Plan #343, item `an-float2`, written 2026-11-10 at `b385c667` (origin/main
`52662e6a` adds only a tools/v3d change). Read-only: no dEQP run for this
note, no code change. Facts from code carry `file:line` of that commit.
Facts from board runs say so. What came from a measurement of another item
(`deriv-host-v3d`) is marked with the item.

**Summary.**

1. The 15 `shaders.derivate` fails on an "incomplete framebuffer" are the
   `texture.msaa4` cases: a 4-sample RGBA8 renderbuffer. They are multisample
   (RC8, plan #339), not RGBA32F/RGBA16F. Claiming
   `GL_EXT_color_buffer_float` moves no derivate row. The premise in
   `docs/es3-cts-failures.md:81` and `:120` is wrong.
2. The ES 3.0 build **already claims `GL_EXT_color_buffer_half_float`**
   (`ALL_EXTENSION_NAMES` and `base_extension_string!` in
   `src/core/gl_extensions.rs`) and already answers NotSupported for the
   32-bit rows (183 "Format not supported" on the AM62P). It is not
   inconsistent in the way the plan assumed. Its one real defect was **R32F**:
   before the fix it was complete as a colour target without the extension
   (`is_color_format` in `src/gl/framebuffer.rs`), and dEQP
   `fbo.completeness.renderable.{renderbuffer,texture}.color0.r32f` fail
   "Framebuffer checked as complete, expected incomplete" on the AM62P
   (`fda14025b:docs/es3/am62p-gles3-notpass.tsv`) and the Pi 4 (image FB1).
   Today an ES 3.0 build has R32F colour-renderable only when
   `GL_EXT_color_buffer_float` is listed (`r32f_color_renderable`).
3. Chosen: option **A+B**, i.e. keep not claiming `GL_EXT_color_buffer_float`,
   keep claiming the half-float extension, and make R32F follow the same rule
   as RG32F and RGBA32F (section 5). No back end work. Section 7 later
   replaced the "not claiming" part for the V3D.

## 1. The derivate rows, by sub-group and real class

dEQP source: `es3fShaderDerivateTests.cpp` at the pinned `93bca01` was **not
checked out** (no VK-GL-CTS under the deps cache; `tools/cts/README.md`
pins it). It was read through a web fetch summary, without line numbers, so
the statements below on the source are second-hand; the case logs confirm
them. The log lines give `es3fShaderDerivateTests.cpp` line 757 for the incomplete
check.

What the source does (second-hand):

- `fbo_msaa2` / `fbo_msaa4` / `texture.msaa4`: the target is a **GL_RGBA8**
  renderbuffer made with `glRenderbufferStorageMultisample(4, GL_RGBA8)`,
  resolved by a blit into a one-sample renderbuffer.
- `fbo_float`, `float_fastest`, `float_nicest`: the target is **GL_RGBA32UI**
  (the source says floating-point targets are not core), the shader packs the
  float with `floatBitsToUint`.
- `GL_RGBA32F` (highp) and `GL_RGBA16F` (mediump, lowp) appear only as the
  **sampled** texture of the `texture.*` cases, never as a render target.

So no derivate case renders into an RGBA32F or RGBA16F framebuffer.

`tools/cts/gles3-mustpass.txt` holds 282 `shaders.derivate` names. Count:
`grep -c shaders.derivate tools/cts/gles3-mustpass.txt`.

| GPU, source | sub-group | rows | class |
|---|---|---|---|
| AM62P, `fda14025b:docs/es3/am62p-gles3-notpass.tsv` | `texture.msaa4` (dfdx, dfdy, fwidth x float/vec2 highp+mediump, vec4 mediump) | 15 | **multisample**: `checkFramebufferStatus` is not complete (`:757`) |
| AM62P | `texture.basic`, `texture.float_fastest`, `texture.float_nicest` (dfdx 2, dfdy 4, fwidth 2) | 8 | image compare, message "Fail" |
| Pi 4, `tools/cts/log/2026-11-pi4-gles3-b/S10.console.txt` (the TSV has no derivate row: image S10 is not one of its 21) | `texture.msaa4` | 15 | multisample, same `:757` message |
| Pi 4, S10 | `texture.basic` 15, `texture.float_fastest` 20, `texture.float_nicest` 20 | 55 | image compare, message "Fail" |
| host GPU=v3d (item `deriv-host-v3d`, tip `f62bcfe1`, HOST-ONLY) | whole group | 167 Fail of 282 | 15 incomplete FBO (all 4-sample RGBA8), 0 GL error, 152 image compare (read-back is black, so only compile and link outcomes count) |

The Pi 4 count is mustpass names that failed in S10: 70 = 15 + 20 + 20 + 15.
The AM62P count is 23 = 15 + 8. Every failing derivate row is in
`texture.*`. The `fbo_float` cases are not among them on either board and
on the host V3D they fail at the compare, not on a framebuffer.
`GL_RGBA32UI` (`fbo_float`, 88 names per item `float-rows`) is the integer
render target work, see the last part of this section.

### Why the msaa4 target was incomplete at the note's commit

**Today:** `YakoglBackend` has a `max_samples` field (`src/core/backend.rs`)
and `Cargo.toml` has the `msaa-fbo` feature, off by default. With it the
PowerVR, V3D 4.2, GC7000UL and arch-10 Mali tables say 4 and the GL core
stores 4x renderbuffers (`stored_samples` in `src/gl/msaa.rs`). Without it,
and on the V3D 7.1 and the arch-7 Mali (`jm_table` in `src/mali/backend.rs`)
even with it, they say 0, and `glRenderbufferStorageMultisample` still refuses
`samples > 1` with `GL_INVALID_OPERATION`. The rest of this part describes the
state at the note's commit, before #339's code landed.

This was **not** a #339 defect and not a float problem. It was the documented
capability-off state, because #339's code part had not landed:

- `GL_MAX_SAMPLES` was the literal 1.
- `glRenderbufferStorageMultisample` answered `samples > 1` with
  `GL_INVALID_OPERATION` before it stored anything. The Pi 4 log shows it:
  "GL error 0x502 in glRenderbufferStorageMultisample" for the `fbo_msaa4`
  cases of S10.
- The renderbuffer then had no storage, so `attachment_storage` returned
  `None` for it and `check_status` answered
  `GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT`. dEQP does not look at
  `GL_MAX_SAMPLES` for these cases, so it failed at `:757` instead of
  NotSupported. (The `fbo.msaa` cases do look, and were NotSupported:
  "Maximum sample count ... is only 1", 32 rows on the AM62P.)
- What main had of #339 was the design (`docs/notes/es3-msaa-renderbuffers.md`),
  the pure rules (`src/gl/msaa.rs`, "not wired yet") and the `es3_msaa_*`
  pins. `YakoglBackend` had no `max_samples` field and `Cargo.toml` had no
  `msaa-fbo` feature.

How c4 ("no `shaders.derivate` case log contains a framebuffer-incomplete
failure on the host for any GPU") is met: **only by #339's items**
`gl-msaa-cap` and each `*-msaa-fbo`, run with `msaa-fbo` in
`host-deqp-run.sh` (`tools/cts/README.md` 2b, `6bc6913b`). Float work
cannot meet it, and no float option changes a derivate row. One more thing
the plan should know: the msaa note's row table (section d) does not list
`shaders.derivate.*.texture.msaa4` (grep: no `derivate` in that note), so
the RC8 row draft undercounts by 15 rows per GPU. Text of an issue for #339 is
in the report of this item.

### RGBA32UI and GL_INVALID_OPERATION on the host

`deriv-rgba32ui` traced it; re-traced here. It is a draw or clear refused by
name, after the framebuffer is complete:

- `refuse_undrawable_targets` returns `GL_INVALID_OPERATION` for a target
  whose surface `backend::rt_format_drawable` says the back end cannot render
  (`src/gl/draw.rs:2442`, called at `:2775` and `:3697`; the predicate is
  `src/core/backend.rs:559-580`).
- The integer surfaces a back end renders are `INTEGER_RT_FORMATS`
  (`src/core/backend.rs:513-530`). PowerVR and V3D have all 19, so RGBA32UI draws.
  The GC7000UL has 17: RGBA32I and RGBA32UI are `GC_INT_RT_128BPP`
  (`src/vivante/backend.rs:359`, "a hardware limit"). The Mali has 0
  (`src/mali/backend.rs:102`).
- So the host answer comes from a GPU=vivante (or mali) build, and it is
  the integer-target gap of `docs/es3/int-rt-gc.md` and
  `docs/notes/gc-128bit-render-targets.md`, owned by #335/#333. Class: back
  end limit, integer. Not float, not multisample. Not decided by this note.

## 2. The dEQP rows that need a float colour target

dEQP-GLES3 decides NotSupported from the extension string: with
`GL_EXT_color_buffer_float` absent, the 32-bit and `r11f_g11f_b10f` rows are
NotSupported, and the 16-bit rows run when `GL_EXT_color_buffer_half_float`
is listed. The AM62P run shows it (`fda14025b:docs/es3/am62p-gles3-notpass.tsv`): 183
"Format not supported", 30 "Format not supported, requires
GL_EXT_color_buffer_float", 6 `pbo.renderbuffer` "Renderbuffer format not
supported", and `rg16f`/`rgb16f`/`r16f` rows that ran and failed on content
(for example `fbo.color.blend.rg16f_src_over` "Image comparison failed").
The dEQP side (the format-to-extension map of `es3fFboColorbufferTests`,
`es3fFragmentOutputTests`) was read second-hand (item `float-rows`), so only
the AM62P rows are measured.

Recount (non-derivate names of `tools/cts/gles3-mustpass.txt` that carry a
float token in the case name and sit in a group that renders):

```
grep -E 'functional\.(fbo|fragment_out|pbo\.renderbuffer)' tools/cts/gles3-mustpass.txt \
  | grep -E '(rgba32f|rg32f|r32f|rgb32f|rgba16f|rgb16f|rg16f|r16f|r11f_g11f_b10f)'
```

628 names, of which 250 carry a 32-bit token and 378 only a 16-bit or
`r11f_g11f_b10f` token. This is an upper bound: `fbo.blit.conversion` names
carry both formats, and a name that mentions a float format may not render
into it (depth32f, msaa). The `~530` of the plan is a narrower count of
the same set. By sub-group (names with a token):

| sub-group | names | sub-group | names |
|---|---|---|---|
| `fbo.blit` | 228 | `fbo.completeness` | 58 |
| `fbo.render` | 102 | `fbo.msaa` | 27 |
| `fragment_out.basic` | 84 | `pbo.renderbuffer` | 10 |
| `fragment_out.array` | 84 | `fbo.invalidate` | 9 |
| `fbo.color` | 69 | `fbo.depth` / `fbo.stencil` | 6 / 2 |

Measured on the AM62P, the NotSupported rows in those groups: `fbo.blit` 134,
`fragment_out.basic` 48, `fragment_out.array` 48, `fbo.color` 33,
`fbo.render` 30, `fragment_out.random` 19, `fbo.msaa` 12, `pbo.renderbuffer`
6, `fbo.invalidate` 4: about 334. Those are the rows that become real tests if
`GL_EXT_color_buffer_float` is claimed (options C, D). Texture-only groups
(`texture.format.sized` 72, `texture.specification.*`, `texture.filtering.*`)
mention float tokens but need no float target, and no option moves them.

## 3. The hardware

What each GPU can render, Mesa 26.2.1 (`third_party/mesa-26.2.1` holds only a
table; the tree is `mesa-pan/mesa-26.2.1` in the deps cache) against ours.

| GPU | Mesa: renders | ours today | to render RGBA32F / RG32F |
|---|---|---|---|
| PowerVR BXS-4-64 (AM62P) | all of R16F, RG16F, RGBA16F, R32F, RG32F, RGBA32F: `src/imagination/vulkan/pvr_arch_formats.c` `pvr_pbe_format_table` (line 195), rows at lines 245 (RGBA16F), 248 (R32F), 251 (RG32F), 257 (RGBA32F). Blendable per item `float-caps-pvr` (not re-read here) | RGBA16F (with RGB16F, RG16F as it), R16F, R32F surfaces (`src/pvr/backend.rs:1654`, `:3649`). No RG32F, RGBA32F surface; an RGBA32F texture is stored as halves (`TEXF_RGBA32F` is sampled for shadow compare only, `src/pvr/backend.rs:1240`) | medium-large: new 32-bit RG and RGBA surfaces, four-dword outputs, 32-bit texture storage; `src/pvr/**`, `src/shaderc/online/powervr/**`, `src/core/backend.rs`, `src/gl/framebuffer.rs`. First verify the R32F PBE source format (we say F16 per channel, Mesa F32, `pvr_arch_formats.c` line 248) |
| V3D 4.2 (Pi 4) | R16F, R32F, RG16F, RG32F, RGBA16F, RGBA32F: `src/gallium/drivers/v3d/v3dx_format_table.c` lines 90-101; RGBA32F uses the 128-bpp internal format (`V3D_INTERNAL_BPP_128`); vertex-format list `v3d_screen.c` lines 432-447 | rows RGBA16F, R16F, R32F only (`src/v3d/state.rs:469-471`, `rt_format`); no RG32F, RGBA32F row though the file already names the 128-bpp class (`B128`, `:437`) | small-medium: a 128-bpp tile buffer row, 32-bit TLB writes in the compiler; `src/v3d/**` (plan #330) |
| GC7000UL (i.MX8MP) | RGBA32F as the emulated `G32R32F` two-plane format: `src/gallium/drivers/etnaviv/etnaviv_format.c` line 233 | R32F (`GC_PE_FORMAT_R32F`) and RGBA16F (`src/vivante/backend.rs:319-321`); RG32F and RGBA32F not rendered | the full two-plane path of `docs/notes/gc-128bit-render-targets.md`, board first; `src/vivante/**` (#328, #333, #335), `src/gl/framebuffer.rs`, `src/gl/draw.rs` (#335, #339) |

The V3D line numbers of Mesa are for the table rows, read here; the
two-plane GC path and the PowerVR costs are the estimates of items
`float-caps-gc` and `float-caps-pvr`.

GL core at the note's commit, before the R32F fix (all in
`src/gl/framebuffer.rs`; today's rule is in section 7):

- `is_color_format` (`:622`) lists the colour attachment formats. It has
  RGBA16F, RGB16F, RG16F, R16F **and R32F** (`:646`). It has no RG32F, RGBA32F,
  RGB32F or R11F_G11F_B10F.
- A texture attachment of those four gets `GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT`
  (`check_status`, `:772-778`: `is_color_format` false). ES 3.0 4.4.4.1 asks
  exactly that for a non-colour-renderable image; `UNSUPPORTED` would be wrong.
  RGBA32F is stored as halves and reported as RGBA32F (`:546-551`,
  `GlTexture::rgba32f`, `src/gl/context.rs:532`).
- A renderbuffer of them is `GL_INVALID_ENUM` at storage
  (`renderbuffer_storage_args_ok`, `:2622`; `is_renderable_format` false).
- The extension string: both builds list `GL_EXT_color_buffer_half_float`
  (`ALL_EXTENSION_NAMES` and `base_extension_string!` in
  `src/core/gl_extensions.rs`). At the note's commit neither listed
  `GL_EXT_color_buffer_float`; now the same file lists it where
  `COLOR_BUFFER_FLOAT_EXTENSION` is true (section 7). The ES 2.0 report
  further gates the 16F renderbuffers on the extension (`:2607-2608`).
- Mismatch: R32F needs `GL_EXT_color_buffer_float` in ES 3.0 (table 3.13: R32F,
  RG32F, RGBA32F, R11F_G11F_B10F need the extension, the 16F ones need it or
  the half-float one) yet it is complete. Pinned as complete by
  `src/gl/framebuffer.rs:6976` and `:7195` and by several
  `tests/es3_*_v3d.rs`.

## 4. Options

Sections 4 and 5 are the record of the problem and the decision, written
before the fix. In today's code R32F is colour-renderable in an ES 3.0 build
only when `r32f_color_renderable` is true, and RG32F, RGBA32F and
R11F_G11F_B10F follow `ext_float_color_renderable` (both in
`src/gl/framebuffer.rs`); RGB32F is not a colour target.

The row groups are those of section 2.

**A. Claim nothing new; refuse every float target the build cannot render
consistently.** The status is `INCOMPLETE_ATTACHMENT` (texture) and
`INVALID_ENUM` (renderbuffer), as ES 3.0 says, not `UNSUPPORTED`. Needs only
R32F moved into the refused set.
- Moves: `fbo.completeness.renderable.{renderbuffer,texture}.color0.r32f`
  Fail to Pass (2 rows per GPU, measured as Fail on the AM62P and the Pi 4).
  The 32-bit and r11f rows stay NotSupported (about 334 on the AM62P). No
  new Fail expected: dEQP gates those rows on the extension. One risk, not
  measured: a non-float group that uses an R32F colour target without the
  extension (`fragment_ops`, `transform_feedback`, `shaders`): the host
  rerun of item `rerun-*` finds it.
- Files: `src/gl/framebuffer.rs` (`is_color_format`,
  `is_renderbuffer_color_format`, `attachment_storage` R32F case), tests.
  Plan owners: #335 and #339 hold `framebuffer.rs`; #330 holds
  `tests/es3_*_v3d.rs` that pin R32F as renderable.

**B. Claim `GL_EXT_color_buffer_half_float` only.** That is the state at the
note's commit (the list is `ALL_EXTENSION_NAMES` in
`src/core/gl_extensions.rs`). Moves nothing now; keeping it is why the 16F rows
(`rgba16f`, `rg16f`, `r16f`, `rgb16f`, 378 names with no 32-bit token, upper
bound) run. Files: none. Risk: those rows are real tests; their fails
(`fbo.color.tex3d.*16f`, `texcube.*16f`, `blend.rg16f_src_over`, ...) are
back-end work of #325, #330 and #335, not of this plan.

**C. Claim `GL_EXT_color_buffer_float` per back end, after the 32F paths exist.**
- Moves: about 334 NotSupported rows (AM62P count) to real tests, each Pass
  or new Fail. Fail until the back end renders: PowerVR and V3D RG32F,
  RGBA32F, GC7000UL RGBA32F, RG32F, plus R11F_G11F_B10F everywhere
  (nothing renders it; Mesa has the V3D and PowerVR formats, ours does not).
  Also `fbo.msaa` float rows, which wait for #339.
- Files: `src/core/gl_extensions.rs` (extension), `src/core/backend.rs`/`backend.h`/
  `abi_layout*` (a capability field, which every `YakoglBackend {` literal
  of `tests/` and `src/` needs), `src/gl/framebuffer.rs`, per back end
  `src/pvr/**`, `src/shaderc/online/powervr/**`, `src/v3d/**`,
  `src/vivante/**`. Owners: #325, #330, #333/#328/#335, #339. Not before
  they are done, and board-first on the GC7000UL.

**D. Per-GPU mix.** Claim the extension on a GPU only when that GPU has all
of R32F, RG32F, RGBA32F, R11F_G11F_B10F as targets (a capability, as C), and
keep A on the others. Moves: C's rows on that GPU alone. Files: C's.
In practice no GPU is there yet; D is C's end state per GPU.

## 5. Choice for item fix-float

**A+B**, the smallest change that makes the build consistent: the half-float
extension stays claimed (B, no change), the 32-bit float targets stay refused,
and R32F joins them (A). Reasons:

- It is the only option with a measured row gain (2 rows per GPU) and no
  hardware dependency; C and D need 32F paths that exist on no back end
  and live in files other plans hold.
- It meets "NotSupported or a working target, never an incomplete FBO" for
  dEQP: dEQP sees NotSupported for every 32-bit row because the extension is
  absent, and `INCOMPLETE_ATTACHMENT` only where it asks for it
  (`completeness.renderable`).
- The route to C stays open: one predicate (below) reads the extension string,
  so a back end that learns 32F later adds the name to the list and the
  predicate changes nothing else.

**Contract of fix-float** (it waits for #335 and #339 on `framebuffer.rs`):

- `src/gl/framebuffer.rs`: one predicate `float32_color_renderable(f)` true for
  R32F, RG32F, RGBA32F, RGB32F, R11F_G11F_B10F only when
  `state::extension_listed("GL_EXT_color_buffer_float")`; the 16F family is
  unchanged. `is_color_format` and `is_renderbuffer_color_format` use it
  (R32F leaves the lists at `:646` and its twin), `attachment_storage` keeps
  RGBA32F and R32F mapped to their sized names (`:550-553`) so the status is
  `INCOMPLETE_ATTACHMENT`, never a silent RGBA16F.
- No `YakoglBackend` field, no change to `src/core/backend.rs`, `state.rs` or any
  back end. (Should a field become necessary, grep `tests/` and `src/` for
  `YakoglBackend {` and check against the latest main.)
- Texture side: `R32F` textures stay creatable and sampled; only the colour
  attachment changes. Verify that no depth path attaches an R32F colour
  texture (depth-luminance storage, `docs/notes/v3d-depth-storage.md`).
- Tests: new `tests/es3_float_target.rs` (host, ES 3.0 build, no GPU gate
  needed because the rule is GL core): (1) the extension string lacks
  `GL_EXT_color_buffer_float` and has `GL_EXT_color_buffer_half_float`;
  (2) for R32F, RG32F, RGBA32F, RGB32F, R11F_G11F_B10F: texture attachment is
  `INCOMPLETE_ATTACHMENT`, renderbuffer storage is `INVALID_ENUM`; (3) RGBA16F,
  RGB16F, RG16F, R16F: complete, both kinds; (4) R32F texture still
  sampleable and `glReadPixels` of it through a complete one-sample RGBA8
  target is unaffected. Update the pins that said R32F is a complete target
  (`src/gl/framebuffer.rs:6976`, `:7195`, and `tests/es3_rb_formats_v3d.rs`,
  `es3_clearbuffer_formats_v3d.rs`, `es3_srgb_blit_v3d.rs`,
  `es3_formats_v3d.rs`, `es3_gl_core.rs`: those that render or clear into R32F
  need a host-only switch like `HOST_SRGB_RT` (`src/core/backend.rs:562`) for the
  extension, which belongs to the item but touches #330's test files).
- Gate: the pull request's CI (`src/gl` reach means the local set). No
  generated file moves.
- Rows: `fbo.completeness.renderable.renderbuffer.color0.r32f` and
  `texture.color0.r32f` Fail to Pass on the host and boards. The rerun item
  must also look for R32F users among non-float rows.

Not in fix-float: the 15 `msaa4` derivate rows (#339), RGBA32UI (#335,
integer targets), any 32F render path (C, D), the `docs/es3-cts-failures.md`
rows `:81` and `:120`, which should read "15 `texture.msaa4`: multisample
(RC8)" and drop the Float targets row except for R32F.

## 6. Host `shaders.derivate` per GPU

Incomplete-FBO cases of a whole-group host run (282 mustpass names), HOST-ONLY.

| GPU | run | incomplete-FBO cases (float / msaa) |
|---|---|---|
| v3d | `f62bcfe1`, vendored V3D reference build, item `deriv-host-v3d`: 115 Pass, 167 Fail, 0 NotSupported, 0 Crash | 0 / 15 |
| powervr | `467add49`, item `after-v3d` (HOST-ONLY): 115 Pass, 167 Fail, 0 NotSupported; of the Fails, 152 are image compares (black read-back) and the 15 `texture.msaa4` rows are the incomplete FBOs | 0 / 15 (`:757`, all `texture.msaa4`) |
| vivante | `467add49`, item `after-v3d` (HOST-ONLY): 54 Pass, 228 Fail, 0 NotSupported; of the Fails, 15 are the incomplete `texture.msaa4` rows, 88 are `Draw` GL_INVALID_OPERATION refusals on RGBA32F-sampled or RGBA32UI-target cases (the GC7000UL limit of section 1) and the rest image compares (black read-back) | 0 / 15 (`:757`, all `texture.msaa4`) |

Expected and now measured (0 float / 15 msaa on all three GPUs): the cause is
`glRenderbufferStorageMultisample` in the GL core (section 1), not the back
end. Board lists agree: AM62P 0 float / 15 msaa, Pi 4 0 / 15.
c4 holds on the host once `msaa-fbo` is on for the GPU.

## 7. Plan #360 decision

Plan #360, item `note-decision`. Supersedes section 5's option choice (A+B,
"keep not claiming `GL_EXT_color_buffer_float`") **for the V3D**: option D
of section 4 is now the end state, per GPU. Sections 1 to 4 and 6 stand.
The rule and the per-GPU facts are in `docs/es3/sized-formats.md:103`
("Float colour targets") and `docs/es3/backend-caps.md:261`
(`GL_EXT_color_buffer_float`); this section stays consistent with both.

| GPU | float formats drawn | claim | evidence |
|---|---|---|---|
| V3D 4.2 (Pi 4) | R16F, RG16F, RGBA16F, R32F, RG32F, RGBA32F, R11F_G11F_B10F: 128-bpp TLB, 32-bit TLB writes | `GL_EXT_color_buffer_float` behind the Cargo feature `color-buffer-float`, off by default (planned: items `core-claim`, `core-surf`, `v3d-arm`) | Mesa `v3dx_format_table.c:90-101,146` (`docs/es3/backend-caps.md:68-69`); `docs/es3/backend-caps.md:240-241` |
| PowerVR BXS-4-64 | RGBA16F, R16F, R32F today (`src/pvr/backend.rs`) | **not claimed**: Mesa pco's R32F is not 32-bit precise | `docs/es3/pvr-formats.md:334,500` (R32F row, F32 `:248`); `docs/es3/backend-caps.md:264` |
| GC7000UL (i.MX8MP) | RGBA16F, R32F | **not claimed**: RGBA32F needs two `G32R32` planes | `docs/notes/gc-128bit-render-targets.md:35,50`; `docs/es3/backend-caps.md:101,265` |

Rules for every build:

- `GL_EXT_color_buffer_half_float` stays claimed in every ES 3.0 build
  (`ALL_EXTENSION_NAMES` and `base_extension_string!` in
  `src/core/gl_extensions.rs`).
- Without `GL_EXT_color_buffer_float`, R32F is incomplete like RG32F, RGBA32F
  and R11F_G11F_B10F. This is what the code does today: R32F is
  colour-renderable only when `GL_EXT_color_buffer_float` is listed
  (`r32f_color_renderable` in `src/gl/framebuffer.rs`, asked by
  `is_color_format`; a host-test switch stands in for the extension).
  Status `FRAMEBUFFER_INCOMPLETE_ATTACHMENT`, renderbuffer storage
  `GL_INVALID_ENUM` (section 3).
- `report-es2` builds claim nothing new (`tests/es2_report_guard.rs`).
- PowerVR and GC7000UL arms are issue drafts until their paths
  (`src/pvr/**`, `src/vivante/**`) are free; this note does not decide them.
- No board run here; the stage-4 board trees (#313, #316, #320) take the
  board steps.

## 8. Host dEQP before/after (HOST-ONLY)

Host dEQP is HOST-ONLY (`tools/cts/README.md` 2b): API, completeness and
compile verdicts count, pictures do not (the linux OSAL reads black). Each
cell is `pass/fail/notsupported`. Before cells were measured at
commit `ab924857` (the tree before any commit that claims
`GL_EXT_color_buffer_float`: `src/gl` has none yet), with `MODULE=gles3`,
`MESA_V3D_TREE` unset, no `EXTRA_FEATURES`, one `OUT=` per run, VK-GL-CTS at
`93bca01861b0e3ef3c387027a9791e6d065f900c`. Every `Fail` of a picture case
here is the linux OSAL's black read-back and means nothing; the cells count
verdicts, they do not claim the GPU renders. No other status (QualityWarning,
InternalError, Crash, Timeout, Incomplete) occurred in any run. The powervr
and vivante `after` cells were measured by item `after-v3d` at commit
`467add49` (core-surf merged, `color-buffer-float` off: neither GPU claims
`GL_EXT_color_buffer_float`), with the same CTS commit, `MODULE=gles3`,
`MESA_V3D_TREE` unset, no `EXTRA_FEATURES` and one `OUT=` per run. The v3d
`after` cells were measured by item `docs` at commit `f025c639` (`core-surf`
and `v3d-arm` merged), same CTS commit, `MODULE=gles3`, `GPU=v3d`,
`MESA_V3D_TREE` unset, one `OUT=` per run (`build/host-deqp/cbf-<group>-{off,on}`),
twice per glob: `off` with no extra feature, `on` with the feature
`color-buffer-float`. The `on` library was built through
`--lib-cmake-arg=-DYAKOGL_EXTRA_FEATURES=yakogl/color-buffer-float`, because
`capi/Cargo.toml` has no `color-buffer-float` feature to forward (cargo refuses
plain `EXTRA_FEATURES=color-buffer-float` and `-DYAKOGL_COLOR_BUFFER_FLOAT=ON`
with "the package 'yakogl-capi' does not contain this feature"; `msaa-fbo` has
no entry there either). The README 2b recipe needs the `yakogl/` prefix until
`capi/Cargo.toml` forwards the feature.

Group globs (all under `dEQP-GLES3.functional.`):

- derivate: `shaders.derivate.*`
- completeness: `fbo.completeness.*`
- colour: `fbo.color.*`
- float read-pixels: `pbo.renderbuffer.*` (the `rg16f`, `rgba16f`, `rg32f`,
  `rgba32f` `_clears` and `_triangles` cases; `read_pixels.*` has no float
  case in `tools/cts/gles3-mustpass.txt`)

| GPU | `shaders.derivate.*` | `fbo.completeness.*` | `fbo.color.*` | `pbo.renderbuffer.*` (float) |
|---|---|---|---|---|
| v3d | before: 115/167/0; after: off: 115/167/0; on: 115/167/0 | before: 539/14/7; after: off: 541/12/7; on: 541/12/7 | before: 0/269/33; after: off: 0/269/33; on: 0/302/0 | before: 4/0/4; after: off: 4/0/4; on: 8/0/0 |
| powervr | before: 115/167/0; after: 115/167/0 | before: 551/2/7; after: 553/0/7 | before: 0/269/33; after: 0/269/33 | before: 4/0/4; after: 4/0/4 |
| vivante | before: 54/228/0; after: 54/228/0 | before: 531/22/7; after: 543/10/7 | before: 0/269/33; after: 0/269/33 | before: 4/0/4; after: 4/0/4 |

Expected, and measured on all three GPUs:
expected: the 15 derivate `texture.msaa4` rows do not move (multisample,
section 1); `fbo.completeness.renderable.*.color0.r32f` moves from Fail to
Pass on every GPU; the 32-bit rows stay NotSupported on PowerVR and vivante
and become real tests on v3d with the feature on. The powervr completeness
after cell moved by exactly the two r32f rows; the vivante one by those two
plus ten integer rows (`renderable.texture.{depth,stencil}.{rgb32i,rgb32ui,rgba32i,rgba32ui}`
and `renderable.texture.color0.{rgb32i,rgb32ui}`: "Expected no error but got
GL_INVALID_OPERATION" at `ab924857`, where `glTexImage2D` refused those
classes on the GC7000UL) that the wide-128 integer-texture work (`8f019dae`,
`docs/notes/gc-128bit-texture-sampling.md`) fixed between `ab924857` and
`467add49` — not float, not this plan. The ten integer Fails that remain
(`renderable.texture.color0.{r8i,r8ui,r16i,r16ui,rg8i,rg8ui,rg16i,rg16ui,rgba32i,rgba32ui}`)
were failing at `ab924857` too.

v3d `after` facts, measured (HOST-ONLY, commit `f025c639`):

- `shaders.derivate.*`: identical with the feature off and on, case for case
  (0 changed). No derivate case fails on a float framebuffer: the 15
  incomplete-FBO Fails are `texture.msaa4`
  (`es3fShaderDerivateTests.cpp:757`, RC8, #339), and the other 152 Fails are
  image compares (black read-back, meaningless on the host).
- `fbo.completeness.*`: off and on are identical (0 changed). Against the
  `before` run the two `renderable.*.color0.r32f` rows moved Fail to Pass (the
  off rule of section 7). dEQP appears to accept either verdict (inferred from the identical runs) for a format whose
  extension is not claimed, so these rows do not show the claim. The 12
  remaining Fails are the integer `renderable.texture.color0.*` rows of
  section 8 above (not float); the 7 NotSupported are `samples.*`.
- `fbo.color.*`: 33 rows move NotSupported to Fail, none to Pass: the
  `r32f`, `rg32f`, `rgba32f` and `r11f_g11f_b10f` rows of `clear`, `tex2d`,
  `tex2darray`, `tex3d`, `texcube`, `repeated_clear.*` and
  `blend.r11f_g11f_b10f_src_over`. All 33 are image compares (none is an
  incomplete FBO), so with the
  feature on dEQP runs the cases instead of excusing them. The 72
  `GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT` Fails are the same off and on.
- `pbo.renderbuffer.*` float rows: `rg32f_{clears,triangles}` and
  `rgba32f_{clears,triangles}` move NotSupported to Pass (API and
  read-back-format verdicts); the 16F rows Pass in both.
