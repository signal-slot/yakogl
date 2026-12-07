<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# A 4x default framebuffer for the AM62P dEQP-GLES3 run (NS-MSAA-DEFAULT-FB)

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca018`, `e9901869a`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Why the 16 `multisample.default_framebuffer` cases are NotSupported (the
image does not choose the 4x EGL config), the design, the relation to
`YAKOGL_MSAA_FBO`, the host test `tests/pvr_msaa_default_fb.rs` and notes
for the planner. Design only, no code.

Design, no code. The 16 cases of `dEQP-GLES3.functional.multisample.default_framebuffer.*`
(`tools/cts/gles3-mustpass.txt:8398-8413`: common_edge_{big_quad,small_quads,
viewport_quad}, constancy_{alpha_to_coverage,both,both_inverted,
sample_coverage,sample_coverage_inverted}, depth, num_samples_{line,polygon},
proportionality_{alpha_to_coverage,sample_coverage,sample_coverage_inverted},
sample_coverage_invert, stencil) are NotSupported on the AM62P ("No
multisample buffers", `2c9e602f1:docs/es3/am62p-gles3-notpass.tsv` lines 765-780;
family `ns-default-fb-no-multisample`, `2c9e602f1:tools/cts/am62p-gles3-families.txt:34`;
cause rule `NS-MSAA-DEFAULT-FB`, `tools/cts/am62p-notpass-causes.py:165`;
`docs/notes/es3-msaa-renderbuffers.md` (d)). The cause rule's text "no 4x
EGL config on the dEQP image" is loose: the config is there, the image does
not choose it (1). This note gives the cause (1), where the EGL configs are
listed (2), what the PowerVR does with a 4x default framebuffer (3), how
this relates to `YAKOGL_MSAA_FBO` (4), the design (5), the host test to add
(6), the src/gl question (7) and notes for the planner (8).

Lines are those of commit `02e515b12` (origin/main tip this note was
written at). The cited source and tool files did not change since `7183f671`,
where they were first read, nor since the plan's pin `472630df` for
`driver/samples/zephyr/deqp/src/main.cpp` and `tools/cts/am62p-gles3-tree.txt`.
dEQP is cited at VK-GL-CTS `93bca018`, the deps cache's checkout, read from
its blobs; the lines are read, not copied. Nothing here was run on a board.
This note replaces an earlier, shorter version of the same design
(`dfd2b04d6`); the design and its outcome are the same, the dEQP lines and
the PowerVR path are now cited, and the host test has one name,
`tests/pvr_msaa_default_fb.rs` (not in the tree: removed or never committed).

## 1. The cause

dEQP picks the render config from its command line, and the AM62P GLES3
images give it none. So it takes the first EGL config, which is the
single-sampled one.

1. **The case.** `es3fMultisampleTests.cpp:439-440`: `MultisampleCase::init`
   throws `NotSupportedError("No multisample buffers")` when the case draws
   into the default framebuffer (`!m_fboParams.useFbo`, the 16
   `default_framebuffer` cases: `CASETYPE_DEFAULT_FRAMEBUFFER`, line 1688)
   and `getRenderTarget().getNumSamples() <= 1`.
2. **Where the count comes from.** `egluGLContextFactory.cpp:495-499`: the
   render target's sample count is the chosen config's `EGL_SAMPLES`.
3. **How the config is chosen.** `egluGLUtil.cpp:304-315` (`eglu::chooseConfig`)
   walks `eglGetConfigs` in order and returns the first config that matches
   (`configMatches`, lines 223-300). Each `RenderConfig` field that is not
   `DONT_CARE` must equal the config's attribute exactly (line 286:
   `numSamples` is `EGL_SAMPLES`). Without `--deqp-gl-config-name` every
   field is `DONT_CARE`, so the first config wins. `gluRenderConfig.cpp:103-112`
   parses the name's `ms4` into `numSamples = 4`.
4. **The image passes no name.** `tools/cts/am62p-gles3-tree.txt` has
   no `(with DEQP_GL_CONFIG_NAME=...)` marker, and `multisample.*` sits in
   row 4 (image 5, line 13) with the other single-sampled groups.
   `tools/cts/am62p-deqp-images.sh:112-113` reads the marker, and `:179`
   and `:183` pass an empty `CONFIG_DEQP_GL_CONFIG_NAME`. The sample then
   drops the empty option (`driver/samples/zephyr/deqp/src/main.cpp:227-231`
   and `:270-272`), so dEQP never sees a config name.
5. **The first config is 1x.** `src/gl/egl.rs:427-435`: the handle order is
   `CONFIG_1X` (id 1), `CONFIG_4X` (id 2), `CONFIG_565` (id 3).
   `offered_configs` (`src/gl/egl.rs:443-469`) returns all three on the
   PowerVR: only the V3D (`:448-454`) and the GC7000 (`:455-461`) hide the
   4x one. `config_attrib` (`src/gl/egl.rs:933-946`) gives `EGL_SAMPLES` 0
   and `EGL_SAMPLE_BUFFERS` 0 for id 1.

So the 4x config **exists** on the AM62P build. The GLES3 tree just never
asks for it. This is the GLES2 tree's situation exactly, and the GLES2 run
solved it with a second table: `tools/cts/am62p-ms4-tree.txt` has one
labelled image, `MS4: multisample.* (with DEQP_GL_CONFIG_NAME=rgba8888d24s8ms4)`.
The 16 ES 2.0 `multisample.*` cases pass on it (`2c9e602f1:tools/cts/RESULTS.md`, rows
"AM62P, ms4 image" and "AM62P combined", measured at `e9901869a`).

## 2. Where the EGL configs are listed

- **The list:** `src/gl/egl.rs` only. The three handles are at `:427-429`,
  `ALL_CONFIGS` at `:435`, the per-GPU filter `offered_configs` at
  `:443-469` and the attributes in `config_attrib` at `:898-983`. The
  sample count is `config_samples` (`:480-486`), the surface format
  `config_surf_format` (`:497-503`). `eglGetConfigs` (`:1017`) and
  `eglChooseConfig` (`:1236`) both walk `offered_configs()`.
- **Not in zephyr/ or driver/.** `zephyr/**` and `driver/**` have no config
  table. The Zephyr deqp sample (`driver/samples/zephyr/deqp`) only picks
  among the library's configs: Kconfig `DEQP_GL_CONFIG_NAME`
  (`driver/samples/zephyr/deqp/Kconfig:51-64`) becomes dEQP's
  `--deqp-gl-config-name` (`src/main.cpp:227-231`). The dEQP platform port
  (`tools/cts/cts-yakogl-target.patch`, `tcuYakoGLPlatform.cpp`) is the
  stock `eglu::GLContextFactory` over `EGL_DEFAULT_DISPLAY`. It registers no
  window factory, so `--deqp-surface-type=pbuffer` (`src/main.cpp:215`)
  makes the default framebuffer an `eglCreatePbufferSurface` surface of
  `CONFIG_DEQP_SURFACE_SIZE` (256) a side.
- **The config the cases need:** `rgba8888d24s8ms4`, which is R8 G8 B8 A8,
  depth 24, stencil 8, `EGL_SAMPLES` 4. It matches only `CONFIG_4X` (id 2:
  `config_attrib` gives 8/8/8/8, 24, 8, 4). `EGL_RENDERABLE_TYPE` has
  `EGL_OPENGL_ES3_BIT` (`:957`), and `configMatches` (`egluGLUtil.cpp:232`)
  checks that bit for an ES 3 context. `EGL_SURFACE_TYPE` has
  `EGL_PBUFFER_BIT` (`:948`). The `depth` and `stencil` cases need the d24s8
  part. The `MultisampleCase` viewport is at most 256
  (`es3fMultisampleTests.cpp:544`, the `desiredViewportSize` of the cases),
  and the 256x256 pbuffer covers it.

## 3. What a 4x default framebuffer is on the PowerVR

No new PowerVR mechanism is needed. The 4x window/pbuffer is the path the
ES 2.0 ms4 image measured, and ES 3.0 keeps it:

- `eglCreatePbufferSurface` stores `config_samples(config)` in the surface
  (`src/gl/egl.rs:1599`). `eglMakeCurrent` hands it to the GL core
  (`:2091-2114`), which keeps it as `default_samples`
  (`src/gl/context.rs:2184`).
- A draw into framebuffer 0 has `GlesDraw::samples = default_samples`
  (`src/gl/framebuffer.rs:1037-1040`). The PowerVR turns it into
  `b.samples = 4` (`src/pvr/backend.rs:6742-6748`): a CR_ISP_AA 4X kick
  whose end-of-tile store is the PBE with `downscale`. That store resolves
  the 4 samples into the pbuffer's single-sampled memory
  (`pbe_reg_words_gamma(.., b.samples > 1, ..)`, `src/pvr/backend.rs:11031`).
  The pbuffer is the resolved image.
- **Across kicks** (glReadPixels, glFinish or a full arena in mid-frame,
  which dEQP's constancy and proportionality cases do): a multisampled kick
  that is not a swap's also emits the tile unresolved into the one sample
  store, `MsStore` (`src/pvr/backend.rs:5992-6014`, condition at
  `:10774-10780`). The next kick's load quad reloads every sample from that
  store. This is the #1289 fix (`pvr-msaa-split`), so the window's samples
  survive a split.
- **Reads.** `glReadPixels` from framebuffer 0 reads the resolved pbuffer.
  The ES 3.0 4.3.2 refusal applies to framebuffer objects only
  (`framebuffer_samples` is 0 for framebuffer 0, `src/gl/framebuffer.rs:1023-1029`
  and `:3141-3146`). `GL_SAMPLE_BUFFERS` is 1 and `GL_SAMPLES` is 4 for
  framebuffer 0 (`src/gl/state.rs:1422-1438`), and `num_samples_*` and the
  logs read those.
- **Already pinned on the host and the board.** The ES 2.0 constancy fix
  (`a4f64950`) is pinned by `tests/es2_pvr_ms4_constancy.rs` and gl_test 198;
  the blit rules of a 4x window against FBOs are host-tested in
  `tests/es3_msaa_gl_window.rs`. None of them makes an ES 3 context on the 4x
  config through EGL, which is what the test of (6) adds.

So "a 4x render target resolved on swap" is already more than needed: the
PBE resolves at every tile store, and swap only drops the sample store's
validity.

## 4. Relation to `YAKOGL_MSAA_FBO` (items msaa-arm-fix, msaa-arm-build)

The two are **independent**:

- `YAKOGL_MSAA_FBO` (Kconfig `zephyr/Kconfig:756`, CMake option
  `CMakeLists.txt:110`, mapped at `zephyr/CMakeLists.txt:181`; the crate's
  `msaa-fbo` feature) only moves the PowerVR table's `max_samples` from 0 to 4
  (`src/pvr/backend.rs:11621-11624`). That is `GL_MAX_SAMPLES` and
  4x framebuffer objects: `fbo.msaa.*`, `multisample.fbo_4_samples.*`,
  `multisample.fbo_max_samples.*`, `state_query`, `implementation_limits`.
  It does not add, remove or change an EGL config: `offered_configs` has no
  `msaa-fbo` term for the PowerVR.
- The default framebuffer's 4 samples come from the EGL config alone. A
  4x-config image without `msaa-fbo` would pass the 16 cases with
  `GL_MAX_SAMPLES` 1 and `GL_SAMPLES` 4. ES 3.0 does not tie the two, and
  the 16 cases do not query `GL_MAX_SAMPLES`.
- Since `df59668d0` (2026-11-28, **after** the pin `472630df`)
  `tools/cts/am62p-deqp-images.sh:153` builds every gles3 image with
  `-DCONFIG_YAKOGL_MSAA_FBO=y`. msaa-arm-fix adds `YAKOGL_MSAA_FBO=0|1`
  after that default. The ms4 GLES3 image (5) goes through the same script,
  so it gets the same arm as the tree images it is combined with. Its
  record must name that arm.
- One shared resource: the single `MsStore` (`src/pvr/backend.rs:6011-6014`:
  "a second 4x target's split takes the store for itself"). With `msaa-fbo`
  on, a 4x FBO and the 4x pbuffer interleaved in one frame evict each
  other's samples. The next kick then reloads the resolved colour (correct
  pixels, lost edge samples). The 16 cases draw into framebuffer 0 only, so
  this does not touch them. The host test (6) pins the eviction so a later
  change to the store's key is seen.

## 5. The design

**One more GLES3 table with one labelled image on `rgba8888d24s8ms4`,
combined into the not-pass TSV in place of the 16 NotSupported lines of row
4.** This is the GLES2 ms4 pattern, carried over to `DEQP_MODULE=gles3`.

1. **`tools/cts/am62p-gles3-ms4-tree.txt`** (new): a header like
   `am62p-ms4-tree.txt`'s, then
   `# image MS4G3: multisample.default_framebuffer.* (with DEQP_GL_CONFIG_NAME=rgba8888d24s8ms4)`
   and the single line `dEQP-GLES3.functional.multisample.default_framebuffer.*`.
   It must be a separate table, not a 47th row of the main tree:
   `tools/board.sh` waits for `<label>.built` as soon as one row of a table
   is labelled (the reason `am62p-ms4-tree.txt` gives in its header), and
   `am62p-gles3-tree.txt` is unlabelled. The table holds only the 16
   `default_framebuffer` cases. `multisample.fbo_*` stays in the main tree on
   the 1x config: those cases draw into FBOs and gain nothing from a 4x
   pbuffer.
2. **The main tree stays as it is.** Row 4 still runs `multisample.*` on the
   1x config, and the 16 cases report NotSupported there. Moving the whole
   tree to the 4x config is wrong: `fbo.blit.default_framebuffer.*`
   (scaled blits from a multisampled default framebuffer are
   `GL_INVALID_OPERATION` by ES 3.0 4.3.3), `read_pixels`, `depth_stencil`
   clears and every other default-framebuffer group would change meaning.
   Listing `CONFIG_4X` first in `src/gl/egl.rs` is wrong too: it would make
   4x the first match for every `DONT_CARE` caller (dEQP's other images,
   glmark2's best-score walk, `tests/egl_bench_configs.rs`).
3. **Build.** `DEQP_MODULE=gles3 tools/cts/am62p-deqp-images.sh
   tools/cts/am62p-gles3-ms4-tree.txt <dir>` already does the right thing:
   the marker gives `-DCONFIG_DEQP_GL_CONFIG_NAME="rgba8888d24s8ms4"`,
   `check-deqp-images.py --ms4 --gles3` checks the resolved `.config`
   (`conformance_rules` takes both, `check-deqp-images.py:124-147`), and
   the gles3 arguments carry the `msaa-fbo` arm. Missing pieces, all in
   `tools/cts/**`:
   - `tools/cts/board-stage.sh am62p` gets a `gles3-ms4` set. Today `ms4`
     (`:421-427`) is hard-wired to `am62p-ms4-tree.txt` and gles2. The new
     set is `ms4` with the gles3 stage 1, `DEQP_MODULE=gles3`, the new
     table, `build/deqp/am62p-gles3-ms4-<sha8>` and
     `records/am62p/deqp-gles3-ms4-<sha8>`.
   - `check-deqp-images.py` rule 5 (`:398-403`) gets a sibling for the new
     table: one `MS4G3` image of `multisample.default_framebuffer.*` on
     `rgba8888d24s8ms4`.
   - `check-tree-log.py:154` maps a record whose name has `ms4` to
     `am62p-ms4-tree.txt`. It needs `gles3-ms4` to map to the new table.
   - The not-pass splice (`tools/cts/gles3-notpass.py --splice`) gets one
     option, for example `--ms4 <tally of the MS4G3 record>`. It replaces the
     16 `multisample.default_framebuffer.*` lines that came from row 4 with
     that record's results (none if all pass), and writes the record into
     the TSV header. `check-gles3-notpass-run.py` and
     `am62p-gles3-acceptance.sh` then accept the one extra record under the
     same build. `check-gles3-tree.py` keeps checking the main table only:
     the ms4 table repeats 16 cases, as the GLES2 one does.
4. **Board.** One image, 16 cases, on `resource:verdin-am62p` with
   `resource:serial-am62p`, at the same commit as the tree rows. It is short:
   the GLES2 ms4 image ran 16 cases of the same shape. A combined figure
   ("ms4 replaces the 16 1x `multisample.default_framebuffer.*`") is read
   from the two records, not written by this item.
5. **Expected outcome:** 16 Pass. The ES 2.0 versions of the same 16 cases
   (same `MultisampleCase` logic, ES 2.0 shaders) pass on this path, and the
   ES 3.0 differences are the GLSL ES 3.00 shaders (`layout(location = 0)
   out`, the ordinary single-target path) and the `msaa-fbo` arm (4).
   BOARD-UNVERIFIED: the ES 2.0 passes are from `e9901869a`, before the
   PowerVR's four colour targets, partial render and the 4x-FBO sample
   store landed. The host test below pins the path at the tip.

## 6. The host test to add

**`tests/pvr_msaa_default_fb.rs` (not in the tree: removed or never committed)**, features
`host-test,gpu-powervr,shaderc-online` with and without `msaa-fbo` (both
runs in the header, `not(feature = "report-es2")`). The rig is
`tests/es3_msaa_pvr.rs`'s `msaa-fbo` arm (the REAL `yakogl_backend_pvr` on
the host platform, a stand-in GPU that paints the 4x resolve into the
first emit's surface, kicks recorded), copied as `es3_msaa_pvr_life.rs`
copies it. The difference: the context comes from the **EGL entry points,
called as dEQP calls them**, not from `gl_context_create`:

1. `eglGetDisplay(EGL_DEFAULT_DISPLAY)`, `eglInitialize`, `eglGetConfigs`.
   Walk the list with dEQP's `configMatches` rule (exact equality of each
   given attribute, `EGL_OPENGL_ES3_BIT` in `EGL_RENDERABLE_TYPE`,
   `EGL_PBUFFER_BIT` in `EGL_SURFACE_TYPE`):
   - no attributes given: the first match is id 1 with `EGL_SAMPLES` 0.
     This pins the cause of (1);
   - R8 G8 B8 A8 D24 S8 `EGL_SAMPLES` 4 (`rgba8888d24s8ms4`): the first and
     only match is id 2, `EGL_SAMPLE_BUFFERS` 1.
2. `eglCreatePbufferSurface(id 2, 256x256)`,
   `eglCreateContext(.., EGL_CONTEXT_CLIENT_VERSION 3)`, `eglMakeCurrent`:
   all succeed. `GL_SAMPLE_BUFFERS` 1, `GL_SAMPLES` 4, `GL_DEPTH_BITS` 24,
   `GL_STENCIL_BITS` 8.
3. A `#version 300 es` program (`layout(location = 0) out vec4`) draws a
   triangle into framebuffer 0: one kick with CR_ISP_AA 4X, one colour
   emit to the pbuffer's memory with `downscale` set, `GlesDraw::samples` 4.
4. `glReadPixels(0, 0, 256, 256, GL_RGBA, GL_UNSIGNED_BYTE)` from
   framebuffer 0 is `GL_NO_ERROR` and returns the resolved colour the
   stand-in painted. After that, a second draw in the same frame is a kick
   with the second, unresolved emit into the `MsStore` and a load quad
   from it at the full sample rate (the `constancy_*` split).
5. The same with `GL_DEPTH_TEST` and `GL_STENCIL_TEST` on (the `depth` and
   `stencil` cases): the kick's depth/stencil plane is the 4x one.
6. `eglSwapBuffers` on the pbuffer, then a draw: no load from a stale sample
   store (the store is invalid after the swap's kick).
7. With `msaa-fbo` only: a 4x renderbuffer FBO draw and then a framebuffer 0
   draw in one frame. The framebuffer 0 kick does not load the FBO's samples
   (the store's key is the target), and its readback is the pbuffer's own
   colour. Without `msaa-fbo`: `GL_MAX_SAMPLES` 1 while `GL_SAMPLES` of
   framebuffer 0 is 4. This pins (4).

The test needs no src/gl or src/pvr change. Should one of 3-6 fail, the
PowerVR fix gets its own item in `src/pvr/**` with this test as its gate.

## 7. src/gl change

**None.** The GL core already reports the default framebuffer's samples
(`src/gl/state.rs:1422-1438`), reads a multisampled default framebuffer
(`src/gl/framebuffer.rs:3141-3146` refuses FBOs only), passes the surface's
samples to the draw (`src/gl/framebuffer.rs:1037-1040`,
`src/gl/context.rs:2184`), and the EGL lists the 4x config on the PowerVR
(`src/gl/egl.rs:443-469`). The whole change is the image table and the
tooling in (5).3, plus the host test (6).

## 8. For the planner

- The 16 are one small, low-risk board row once `tools/cts` can build it
  (5).3. The `tools/cts/**` pieces and the host test (6) are each their own
  item; this note changes no code.
- If a separate table is not wanted, the cheapest alternative is a config
  marker on the whole `multisample.*` row of the main tree. That also puts
  `multisample.fbo_4_samples.*` and `fbo_max_samples.*` on a 4x pbuffer,
  which they do not need, and makes the main table labelled (the
  `tools/board.sh` wait of (5).1), so it is not recommended.
- The cause rule's text in `tools/cts/am62p-notpass-causes.py:165` can say
  "the dEQP image does not choose the 4x EGL config" when that file is next
  touched; the rule's id and match stay.
