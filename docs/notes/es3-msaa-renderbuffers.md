<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# ES 3.0 multisample renderbuffers on all four back ends

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `e9901869a`, `aed962e2`, `93bca01861b0e3ef3c387027a9791e6d065f900c`, `93bca01`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Design, no code. `docs/notes/v3d-msaa-es3.md` (the V3D note) says what the GL
core makes of a multisample renderbuffer (1), how Mesa's v3d keeps four
samples (2), the V3D part (3), the GL-core part (4) and the dEQP rows (5). It
ends with a switch: the GL-core part must be gated per back end, because a 4x
FBO handed to a back end that cannot draw it is harmful. This note extends
that to the PowerVR (AM62P), the V3D (Pi 4), the GC7000UL (i.MX8MP) and the
Mali (NanoPC-T6), and fixes the decisions the plan's other items implement:
the capability and its feature (a), the contract between the GL core and a
back end (b), the four back ends (c), the dEQP rows (d), the open points and
the RC8 row draft (e). Reference: roadmap stage 4, plan #339.

Address is by function name; lines drift. Mesa is 26.2.1
(`third_party/mesa-26.2.1` holds only the format table; the full tree is the
deps cache's `mesa-pan/mesa-26.2.1`), described in words, not copied. What
is measured on a board is said so; everything else is a reading of code.

> Removed code: `src/vivante/ds_cache.rs`, the GC7000's table of
> depth/stencil surfaces, is deleted (issue #24): every depth and stencil
> image is its GL object's own owned resource (`gc-tiled-storage.md`
> section 6). What this note says of `ds_cache` and its functions, for the
> GC7000, is history.

## 0. Where the code is today

- The GL core: `GL_MAX_SAMPLES` is 1 (`state.rs`); `glRenderbufferStorageMultisample`
  answers `samples > 1` with `GL_INVALID_OPERATION` and stores 1 as plain
  storage with `rb.samples = 1`; `GlesDraw.samples` is the window's
  `default_samples` or the literal 1 for an FBO (`draw.rs`);
  `glBlitFramebuffer` (`blit.rs`) is a CPU copy that "resolves" one-sample
  data; `glReadPixels` from a framebuffer whose `framebuffer_samples > 0`
  is `GL_INVALID_OPERATION` (ES 3.0 4.3.2, already right).
- The back ends draw 4x only for the window (`EGL_SAMPLES 4` configs), each
  its own way, and each keeps the samples of **one** surface between jobs:
  see (c). Nothing hands any of them a 4x FBO.
- `YakoglBackend::attachment_gone(id)` already exists: the GL core calls it
  with `ds_object_id(serial, texture)` (`context.rs`) when an object is
  deleted or its storage specified again (`respecified`), so a back end that
  keeps depth/stencil per object frees that buffer. The colour samples of a
  renderbuffer need the same event and the same identity (b).
- The AM62P's ms4 dEQP image passes the 16 ES 2.0 `multisample.*` cases on
  the 4x config (`04ac35d3c:tools/cts/RESULTS.md`, row "AM62P, ms4 image", from
  `e9901869a`, measured): the PowerVR's 4x draw, coverage, alpha-to-coverage,
  depth and stencil work on the window. What an FBO adds is the
  identity of the samples across jobs, the renderbuffer's pitch and
  format, and the resolve into `rb.mem`.

## (a) The capability and its feature

- `YakoglBackend` gets a last field `max_samples: u32`: the most samples a
  renderbuffer can have on this back end. **0 = single-sampled only, the
  default for every back end.** 4 is the only other value a real back end
  sets (a request for 2 is rounded up, (b)). The value 1 is not used. The
  GL core does not clamp a larger value to 4 (src/gl/msaa.rs): a table that
  says 8 (tests/es3_msaa_gl_counts8.rs) reports GL_MAX_SAMPLES 8, lists
  GL_SAMPLES {8, 4} and stores a request of 5..=8 as 8.
- A cargo feature **`msaa-fbo`**, off by default, is the only thing that
  makes a back end's table say 4: each back end's `backend()` writes
  `max_samples: if cfg!(feature = "msaa-fbo") { 4 } else { 0 }`, and only
  after that back end's 4x FBO host test passes (items `v3d-msaa-fbo`,
  `pvr-msaa-fbo`, `gc-msaa-fbo`, `mali-msaa-fbo`). Until its item lands a
  back end writes 0 whatever the feature says. `Cargo.toml` and
  `tools/check.sh`'s feature lists get the name in the GL-core item
  (`gl-msaa-cap`).
- **The back ends' 4x code is not behind the feature.** The feature only moves
  the table's number. A back end's host test hands its `draw` a
  `GlesDraw { samples: 4, .. }` directly (as `backend_tests.rs` modules do
  for the window), and needs no feature; the GL core's host tests
  (`tests/es3_msaa_gl.rs`) use a stand-in table with `max_samples: 4`. So
  every host test runs in an existing check.sh row, and a build without the
  feature is byte-identical in behaviour to today's.
- Board images keep the feature off until a board session has run the
  regression set with it (CLAUDE.md: hardware-facing change ships opt-in).
  With it off `GL_MAX_SAMPLES` stays 1 and the dEQP rows do not move on a
  board. The GC7000UL is the one back end where the feature also has to
  stand for the knob (c3).
- Adding the field touches every `YakoglBackend {` literal (the four back
  ends, `src/abi_layout.rs`, `src/testutil.rs`, about 55 tests): one item
  (`gl-msaa-cap`) does it, and it recounts the size assert in `abi_layout.rs`
  (232 today).

## (b) The contract between the GL core and a back end

1. **Counts.** `glRenderbufferStorageMultisample(samples)` with
   `0 <= samples <= max_samples` stores `GL_RENDERBUFFER_SAMPLES = 0` for 0
   and **4 for any request 1..=max_samples** (ES 3.0 4.4.2.1: "at least"; Mesa
   rounds 2 to 4 the same way). `samples > max_samples` stays
   `GL_INVALID_OPERATION`, which is why the 8-sample dEQP rows stay
   `NotSupported` (they read `GL_MAX_SAMPLES` first). With `max_samples == 0`
   a request of 1 keeps today's behaviour (`rb.samples = 1`: "sample buffers"
   for completeness, one sample in fact), and every other count is refused as
   today. `GL_MAX_SAMPLES` is `max(max_samples, 1)`.
   `glGetInternalformativ(GL_SAMPLES / GL_NUM_SAMPLE_COUNTS)` answers 4 / 1
   for a multisample-renderable format and 0 counts for the others.
2. **Formats.** The ES 3.0 core list (RGBA8, SRGB8_ALPHA8, RGB10_A2, RGB8,
   RGB565, RGBA4, RGB5_A1, R8, RG8, and the depth/stencil formats) plus the
   float ones the back end draws single-sampled
   (`backend::rt_format_drawable`; the 32F and R11F ones stay out, as in the
   V3D note (2)). Integer formats with `samples > 0` stay
   `GL_INVALID_OPERATION`: ES 3.0 has no multisample integer format, so no
   back end ever keeps or resolves integer samples. A format a back end then
   cannot draw at 4x is refused at the draw (`-ENOTSUP`, `GL_INVALID_OPERATION`,
   counted as a back-end gap), not at storage time.
3. **Storage.** The GL core allocates **only the single-sample storage**
   (`rb.mem`, resolved size, as today). It never allocates samples. Size cap:
   `glRenderbufferStorageMultisample` with `samples > 1` and
   `width * height > 2048 * 2048` is `GL_OUT_OF_MEMORY` (the samples are four
   times the surface per attachment, 64 MiB at RGBA8); the cap is the GL
   core's, one constant, see (e).
4. **Draw.** `GlesDraw.samples` is `framebuffer_samples` for an FBO (4 or 1),
   in the draw and the clear builders alike; sample coverage, alpha-to-coverage
   and the sample mask then apply to an FBO through the same field. Every
   attachment of one FBO has the same count (completeness, below).
5. **Identity.** The back end keeps the samples itself, **keyed by the
   attachment, not by the address**: a freed `rb.mem` can come back at the
   same GPU address and size, so (address, w, h) (what the V3D's `MsBuf` uses
   today) would resurrect stale samples after a same-size respecification.
   Colour has no id in `GlesDraw` today (depth has `depth_id`/`depth_gen`).
   Name: `GlesDraw::target_id` (and `GlesDrawTarget::id` for `targets[1..]`)
   is `ds_object_id(rb.serial, false)` for a renderbuffer attachment, 0 for
   a window, a texture or an EGLImage; `target_gen` / `GlesDrawTarget::gen` is
   its `storage_gen`. Both are appended to the C-visible structs with their
   `abi_layout.rs` asserts, in `gl-msaa-cap`. A zero id means "not a
   multisample renderbuffer, the back end's own surface rule applies" (the
   window). Depth/stencil already carry `depth_id`/`depth_gen`/`stencil_*`.
6. **Dropping.** There is **no new back-end entry**: `attachment_gone(id)`
   is extended in meaning, "the contents of GL object `id` are gone, free
   what you keep for it, depth/stencil and colour samples". The GL core
   already calls it on deletion and in `respecified`; it also calls it from
   `glInvalidateFramebuffer` / `glInvalidateSubFramebuffer` (whole-attachment
   or not: a sub-rectangle invalidation is allowed to keep everything, so
   the GL core calls it only for a whole-attachment invalidate of a 4x
   attachment) and `glDiscard`-like paths. The back end may free after the
   kicks that still read the buffer have completed (`gpu_free`'s contract);
   an id it does not know is a no-op. `storage_gen` stays a guard in the draw
   (a gen that differs from the slot's drops the slot).
7. **End of a job: the resolved image is in `rb.mem`.** Whatever a back end
   keeps, when a job that drew into a 4x renderbuffer is complete (its fence
   passed), `rb.mem` holds the **resolved** colour of everything drawn so far.
   A back end resolves at the end of **every** job that touches the
   renderbuffer, not only at the last: one resolve store a tile per job is the
   price of a contract with no "is this the last job" question. The GL core
   flushes the pending job of the read renderbuffer the way `glReadPixels`
   does (`flush` + the existing `wait_kick`/`finish` path, then the read).
8. **Depth/stencil.** The back end keeps the depth and stencil samples per
   object (`ds_id`-style keys it has for the window), keyed by `depth_id` /
   `depth_gen`. The resolved depth or stencil is read through the existing
   entries (`depth_resolve`, `stencil_resolve`, `ds_write`), which at 4x
   return **one sample per pixel** (sample 0 of the pixel; ES 3.0 4.3.3 leaves
   which sample of a depth or stencil resolve to the implementation). Each
   back end item pins what its hardware stores and says so.
9. **Resolve and the other readers.** Blit, read-back and sampling then
   read resolved pixels on the CPU:
   - `glBlitFramebuffer`, a multisample read to a single-sample draw: after the
     flush above, the existing CPU copy of `rb.mem`, plus the ES 3.0 4.3.3
     errors the item `gl-msaa-resolve` adds (a scaled, format-mismatched or
     region-mismatched resolve, and a draw framebuffer with sample buffers,
     are `GL_INVALID_OPERATION`).
   - **Implicit resolve.** ES 3.0 has none for FBOs: no multisample
     textures, `glReadPixels` / `glCopyTexImage2D` / `glCopyTexSubImage*`
     from a multisample read framebuffer are `GL_INVALID_OPERATION` (the
     existing `framebuffer_samples(c) > 0` check, kept), a renderbuffer is not
     sampled. The blit is the only way out, so "implicit resolve" is the
     job-end resolve of item 7 (and, for the window, the swap's, which each
     back end already has). EXT_multisampled_render_to_texture is not part
     of ES 3.0 and not covered, though the Mali's frame is that form (c4).
   - A blit *into* a 4x framebuffer, and a 4x to 4x blit, are
     `GL_INVALID_OPERATION` (exists).
10. **Completeness.** `check_status` compares the samples of all attachments:
    all renderbuffers with the same count, and a texture (count 0) mixed with a
    4x renderbuffer is `GL_FRAMEBUFFER_INCOMPLETE_MULTISAMPLE` (the rule
    exists; with real counts the depth/stencil attachments take part).

What the contract costs a back end, in one sentence each: it must keep a
sample store per live 4x attachment (not per window surface), resolve at
every job end, and fall back to "start from the resolved image in every
sample" when it has no slot, which is lossy only for edge pixels drawn in an
earlier job (a back end with fewer slots than live attachments loses those
edges; it never loses correctness of the resolved colour).

## (c) The four back ends

Common numbers: a 4x target is 4 times the single-sample bytes per colour
attachment, at the format's own bytes a pixel; depth/stencil 4 times as well.
dEQP's renderbuffers (`fbo.msaa` 128x128, `multisample.*` 64..256 a side, the
`rasterization.fbo` ones 256x256) are small: 128x128 RGBA8 is 256 KiB of
samples; 1024x1024 is 16 MiB; the cap of (b)3 is 64 MiB.

### (c1) PowerVR (BXS-4-64, AM62P, `src/pvr`)

**Sample storage.** A 4x frame draws with `CR_ISP_AA.mode = AA_4X`
(`isp_aa`) and `CR_ISP_CTL` as `isp_ctl(samples, pixel_regs, ..)`, whose
`pipe_enable` is `isp_tiles_in_flight - 1`. The colour samples across kicks
live in `MsStore` (one slot, `ms_store_ready`, `ms_bytes`: samples times the
target's pitch, height and bytes a pixel): a kick that may not be the frame's
last emits each tile twice, the resolved colour into the target
(`downscale` on the PBE store, the end-of-tile resolve) and the unresolved
samples into the store as the TPU's `smpcnt` multisampled image; the next
kick's load quad binds the store and runs at the full sample rate
(`fs_sample_rate`). It is keyed by `(target_gpu, w, h, pitch, format,
samples)` with a `valid` flag. Depth is per `DsKey` at 4x (`ds_get(.., samples)`,
`ds_bytes`: twice the width and height, so 4x the plane); depth and stencil
are separate planes. **For an FBO:** the key becomes `(target_id,
target_gen)`, the slot count at least 2 (a pool, LRU), and `valid` drops
on `attachment_gone`; a 4x FBO's kick is "may not be the last" unless it ends
a swap, which an FBO never does, so **every FBO kick takes the two-store
path** (the cost: an unresolved write beside the resolved one every tile of
every FBO job; the sample store traffic is the 4x bytes).
The unresolved layout of the PBE against the TPU's `smpcnt` image and a
per-sample fetch of it are **unmeasured on the board** (#1289); a 4x FBO
rendered across kicks stands on that, a 4x FBO drawn and blitted in one kick
does not.
**Tile and memory.** 16x16 tiles. A USC partition is `pixel_regs x samples
x 256` dwords, the ISP has at most 6 tiles in flight: 6 at 1x with four
registers, **2 at 4x** (the BXS-4-64's reserved partition store), and `max(1)`
guards the rest. gl_test case 198's lock-up (1024 a2c triangles over 64x64)
was the over-commit of this number (`isp_tiles_in_flight`'s history); an FBO
at 4x with many objects a tile is the same shape and the same fix. A wider
pixel (`pixel_regs` 8, several attachments) at 4x is 8192 dwords a tile:
**multi-attachment 4x stays refused by name on the PowerVR** (one colour
attachment, plus depth/stencil, as `fbo.msaa` needs).
**Colour formats.** The GL core stores every format of 8 bits or less as RGBA8888
on the PowerVR (so the whole 8-bit group of (b)2 is the one existing 4x RGBA8
case), SRGB8_ALPHA8 draws (`SRGB_RT`, the PBE's gamma on store: whether the
PBE's downscale averages before or after the gamma is unmeasured; dEQP
compares with a tolerance), RGB10_A2 is its own 10/10/10/2 surface on this back
end (`docs/es3/pvr-formats.md` 10.1; the 4x store is host-tested only,
`tests/es3_msaa_pvr_formats.rs`): the `rgb10_a2` row is a risk, not a promise.
R16F, RG16F, RGBA16F follow the single-sample float RT rows.
**Resolve and implicit resolve.** The job-end resolve is the PBE's `downscale`
store (item 7 of (b)); no TPU resolve pass is needed. (Mesa's pvr is a Vulkan driver; this note did
not read how it resolves a multisample attachment.)
Depth/stencil blit reads `ds_write` / `stencil_resolve` / `depth_resolve`,
which exist; at 4x they must read the 4x plane (`ds_bytes` layout) and take
sample 0 (the 2x2 spread's first element).
**Implicit resolve.** A glReadPixels, glCopyTex* or sample of a 4x FBO first
flushes the pending render (`read_pixels_sync` / `gpu_idle_for_cpu`, the GL
core's flush before a CPU read). The job end then writes the resolved pixels
into the renderbuffer's single-sample `rb.mem` through the PBE `downscale`,
as the 4x window resolves today (`pbe_reg_words(.., b.samples > 1, ..)`,
`src/pvr/backend.rs`, the kick's PBE words). Today that holds for a 4x
window target only; an FBO taking it is the plan for `pvr-msaa-fbo`.
**dEQP rows** (04ac35d3c:docs/es3/am62p-gles3-notpass.tsv, same counts as the Pi 4): see (d). The
ms4 image's 16 passes say the window's 4x draw is conformant; fbo_4_samples
is the same draw into an FBO.

### (c2) V3D 4.2 (Pi 4, `src/v3d`, `driver/src/v3d`)

Everything of the V3D note applies (sections 2 and 3, which this note does not
repeat); the decisions here are the interfaces.
**Sample storage.** `MsBuf` (`MS_BUFS = 2`, keyed by target address) becomes
keyed by `(target_id, target_gen, RT index)` with the window keeping its
address key (id 0), `MS_BUFS` at least 6, and the per-job guarantee that the
RTs of the running job are never the victim (V3D note (3)). The samples are
a single-level UIF at twice the width and height in the format's own cpp
(`v3d_tex_layout_msaa(w, h, cpp, ..)`, not the literal 4). Depth/stencil:
`ZsBuf` already has an `msaa` flag; an FBO's depth buffer is identified by
`depth_id` while the window's follows the surface: the host test checks
`ds_persist` and eviction with an FBO that outlives a job.
**Resolve.** The tile store does both: `ALL_SAMPLES` into the sample buffer and
`4X` decimate into the raster target, per RT, in every job (item 7 is the
V3D's native shape). A load of RT n from a buffer with no valid samples starts
from the clear colour: `valid` false after `attachment_gone` and after a swap
of a window.
**Tile and memory.** One bit for the whole job: every RT, depth and stencil
are 4x. `v3d_frame_tiling_bpp` already gives the Mesa table (one RGBA8 4x:
32x32; a 64-bpp RT at 4x: 32x16; 4 RTs at 4x with a 128-bpp one: 8x8). Memory is
4x the pixels times cpp per RT: 16 MiB for a 1024x1024 RGBA8 RT, four 64-bpp
RTs at 1024x1024 are 128 MiB.
**Formats.** The 8-bit group is internal type `8`; SRGB8_ALPHA8, RGB10_A2 and
the 16F rows are `16F` at 64 bpp and TLB-resolvable (`v3d_format_supports_tlb_resolve_and_blend`);
R11F and 32F stay refused. The two refusals of `draw_call` ("4x multisampling
of several colour attachments", "of an ES 3.0 colour format") and the guards
in `v3d_job_begin` go, per V3D note (3).
**Implicit resolve.** The resolve store above; `glBlitFramebuffer` then
reads `rb.mem`. Depth/stencil resolves at 4x use the Z/S store's decimate or
sample 0 (the item pins it against `ZsBuf`'s `zs_decimate`).
**Owner and gate.** `src/v3d/**`, `driver/src/v3d/v3d_job.[ch]` (+ the
Rust mirror `src/v3d/ffi.rs`) and `tests/es3_msaa_v3d.rs` are plan #330's;
items `v3d-msaa-job` and `v3d-msaa-fbo` wait for it. Un-ignore: the
GL-core tests (`max_samples_is_four`, `internalformat_counts_four`,
`rgba8_4x_draw_and_resolve`, `other_es3_formats_4x_storage`) are the GL
core's and need the stand-in or the feature; the V3D tests
(`srgb8_alpha8_*`, `two_rgba8_*`, `rgba8_and_srgb_*`) need `v3d-msaa-job`.

### (c3) GC7000UL (i.MX8MP, `src/vivante`)

**Sample storage.** The 4x draw is a **scratch surface twice the target on
each axis** (`ms_scale` 2, `ms_pitch`: `align_up(2w, 64) * bpp`), SUPER_TILED, in
the one `g().msaa` allocation (`ensure_msaa`), that the RS averages into the
target at frame end (`emit_resolve`: DOWNSAMPLE_X/Y, tiled source, window in
source samples), `g.ms_dest_*` naming the target. There is **one** scratch for
every target (it grows, `msaa_bytes`) and nothing reloads it: a second frame
on the same target starts from garbage unless cleared, a different target
overwrites it. So today the GC7000UL keeps no samples across jobs; that is
the window's rule, valid only because the swap makes the content undefined.
**For an FBO:** a pool of scratch surfaces keyed by `(target_id, target_gen)`
(LRU, at least 2, size `align_up(2w,64) * 2h * bpp` each), so that a job that
does not clear continues in the target's scratch, and the RS resolve at
every job end (it already is per frame) leaves `rb.mem` current. A target with
no scratch yet (first draw, or evicted) and no whole clear starts from an
undefined 4x surface: the back end **clears it from the resolved image with a
draw** (the existing clear/copy quad drawing `rb.mem` as a texture into the
scratch at 4x; the RS cannot upsample), or, when that is not built, refuses
the draw (`-ENOTSUP`) rather than draw on garbage: this choice is the item's
(open point 4). Depth: `ds_cache` keyed per object with `ms` already
scales the buffer (`ds_w * ms`), the PE writes it row-linear under
SINGLE_BUFFER 1 (measured, `backend.rs`) or supertiled per Mesa; the item
decides with (E) of `gc-msaa-addresses.md`.
**State, measured.** 4x on this core works only with the whole of Mesa's
state: bit 1 (PS_INPUT_COUNT and temporaries one more, PE_LOGIC_OP UNK24 = 5)
and bit 4 (PE_LOGIC_OP SINGLE_BUFFER 2 for the supertiled target); neither
alone (round 3, arm 19, `gc-msaa-addresses.md`: case 16 passes on the board,
2026-10-15/16, `aed962e2`). The remaining differences, not yet tried: no tile
status (D), depth not supertiled (E), `emit_resolve`'s 16-bit format
(RGBA4/RGB5_A1 pick A4R4G4B4 whatever, RGB565 is right). No 4x
`multisample.*` dEQP run exists on the GC7000UL.
**Gate.** 4x is today behind the `gc_debug_msaa` knob (`GC_MSAA_ENABLE` false,
`msaa_on()`), and the knob is also what offers the 4x EGL config. With
`msaa-fbo`: `msaa_on()` is true and bits 1 and 4 are on (arm 19 is the only
measured arm), the knob stays for the other arms. This also turns the 4x
window config on for a `msaa-fbo` build (open point 3).
**Tile and memory.** No tiles (the PE writes by pixel): the cost is the
scratch, 4x the pixels (twice each side, padded to 64 wide) plus the
depth at `ds_w * 2`. Constraint: the RS resolves widths in multiples of 16 and
heights (in source samples) multiples of 8, i.e. `target_w & 15 == 0 &&
target_h & 3 == 0` (`ms_resolvable`); otherwise the back end **draws
single-sampled** (it logs once). For an FBO the GL core has promised 4 samples,
so such a draw is a coverage loss (edges are full-coverage), not a wrong
resolved colour; dEQP's `fbo.msaa` and `multisample.*` renderbuffers are
128, 256 or a power of two a side, all fit. Pad `rb.mem` or refuse 4x on odd
sizes (open point 4).
**Formats.** RGBA8 group is the one 4x case (stored RGBA8888 for the 8-bit
formats; RGB565 and 16-bit formats are the format-specific RS rows
`ms_rs_format`: R5G6B5 for RGB565, A4R4G4B4 for the others at 2 bytes);
R16F/RGBA16F follow the single-sample float rows; one colour attachment at
4x (as PowerVR).
**Resolve and implicit resolve.** RS downsample into the target at frame end,
plus the contract's item 9 (CPU copy of `rb.mem`). Mesa's etnaviv always pairs a
4x render target with a compressed tile status and resolves with the RS
(`etna_try_rs_blit`, window in source samples) or, for a blit it cannot do, a
shader; yakogl has no tile status and no shader resolve, and does not need one
for item 7.
**Owner (history: at the design's writing).** `src/vivante/**` is #328's (most of it) and `backend.rs` /
`backend_tests.rs` #333's: item `gc-msaa-fbo` waits. #335 holds
`src/vivante/texture.rs`, `wide_target.rs` (deleted since), `src/core/backend.rs` and
`tests/es3_*gc*.rs`.

### (c4) Mali (Valhall G610, NanoPC-T6, `src/mali`)

**Sample storage.** The Mali's native 4x is the **render-to-texture form**:
the tile buffer holds 4 samples and the writeback averages them into
single-sampled memory (`MALI_MSAA_AVERAGE` for an image of 1 sample viewed as
4: `mali_sampling_mode` in Mesa's `pan_desc.c`; the
`EXT_multisampled_render_to_texture` path of panfrost, `backend.h:221-224`).
Mesa keeps a real multisample image with `MALI_MSAA_LAYERED` (all samples,
one layer a sample, `nr_samples > 1` on the image). Our frame builder has both:
`SampleBuffer` (`sample_store`, `resolve_frame`) writes the samples
(`Writeback MSAA Layered`) into four planes of the largest 4x target and, **in the
same kick**, averages them into the target; the next frame of that target that
starts from its image draws the planes back with the per-sample preload
program (`preload::colour_samples`), as Mesa reloads a multisampled
surface (`tools/cts/log/2026-10-28-splitref`, gl_test case 214, measured).
Today **one** store serves the last 4x target, and `SampleKey` is (gpu, w, h,
row_stride, format). **If a frame cannot keep its samples** (no store memory,
a row stride that is not a multiple of 64, the per-sample preload not
built: `sample_store` returns `None`), the frame averages into the target
only and the next frame reloads the resolved colour into all four
samples: the conformance cost is the edge pixels of earlier jobs, as in (b);
it is what a pure render-to-texture 4x would always cost, which is why the
store exists.
**For an FBO:** the store becomes a pool keyed by `(target_id, target_gen)`
(at least 2, each 4 planes of its target), `holds` per slot, dropped on
`attachment_gone`. `GlesDraw::samples` is today 1 or 4 only
(`check_target`: `NOT_BUILT_SAMPLES` for other counts), and the comment of
the store says "an FBO is single-sampled": that line is the one to rewrite.
**Depth/stencil.** A 4x frame's depth/stencil is kept with 4 samples **on chip
only** (the ZS target's `MSAA` average, case 207 `msaazs`, host test
`a_4x_depth_frame_is_the_board_s`): **the depth samples do not survive a
frame**; the next frame preloads the single-sample linear D24S8 plane into
all four. For `fbo.msaa`'s depth/stencil rows (one draw, one blit) this is
enough; for a 4x FBO drawn over several jobs with depth it is the same edge
loss and no worse than a store-time resolve; a depth sample store is an open
point, not part of the first item.
**Tile and memory.** From Mesa's `pan_select_tile_size`: the colour
allocation at 4x RGBA8 is 16384 bytes (effective tile 1024 pixels), and with a
4x depth attachment the effective tile drops to 512 and the allocation to
8192 (`docs/notes/mali-frame-refusals.md` section 4; read from Mesa, the board's
Mesa 25.0.7 gives 1024/16384). RGBA16F: 1024 / 8192 at 4x. The memory is four
planes a store (`4 * row_stride * height`) for the colour samples.
**Colour formats and targets.** RGBA8, RGB8 and what the frame builder draws
single-sampled (`frame_formats_tests.rs`); the same one colour attachment limit
as the others (`frame_mrt_tests.rs` is the single-sample several-target form;
a 4x several-target frame is not built).
**Resolve and implicit resolve.** The same-kick averaging (`resolve_frame`) is
item 7 as it stands: `rb.mem` is resolved after every kick. A blit reads it
after the fence. There is no sample-by-sample resolve engine: Mesa's blit of a
multisample image goes through the blitter, not through this path, and this
note did not read it.
**Implicit resolve.** The Mali keeps the samples in tile memory and resolves at
the job end into the single-sample target, as the 4x window does
(`frame::resolve_frame` and the sample store, called from the kick's end in
`src/mali/backend.rs`; `Target { samples: 4 }` from `GlesDraw::samples`). A
later glReadPixels, glCopyTex* or sample sees resolved data after the GL core's
flush (`read_pixels_sync`). An FBO taking this path is the plan for `mali-msaa-fbo`.
**Owner.** `src/mali/**` is the Mali plans' (#336, #332, #327): item
`mali-msaa-fbo` waits for them.
**Host evidence.** `src/mali/frame_msaa_tests.rs` compares our 4x frame with
Mesa's, byte for byte, for the colour, depth, stencil, alpha-to-coverage and the
4x blend shader (cases 16, 207, 198, 211) on the board's dumps: the draw is
settled on the window's shape; an FBO changes the target (a texture-style
renderbuffer's stride) and the store's identity, which the item's host test
pins with the same builder (`Target { samples: 4 }` from a renderbuffer).

## (d) Which dEQP rows each part moves

Counts from `04ac35d3c:docs/es3/am62p-gles3-notpass.tsv` (PowerVR, the 1x images) and
`04ac35d3c:docs/es3/pi4-gles3-fails.tsv` (V3D); the two files give the same count for
each group below (`Fail` / `NotSupported`). `docs/es3/host-gles3-tip.tsv` has
only group totals per back end, **HOST-ONLY (render verdicts meaningless)**:
`functional.multisample` is 9 pass / 7 fail / 48 NotSupported on all three of
powervr, vivante and v3d, and `functional.fbo` 534/1239/255, 479/1294/255 and
456/1317/255 (pass/fail/NotSupported). The 48 NotSupported are `multisample.default_framebuffer`
16 + `fbo_4_samples` 16 + `fbo_8_samples` 16; the 16 `fbo_max_samples` run at
1 sample today. There is no dEQP-GLES3 inventory for the Mali.

| group | rows | now (boards) | GL core (gl-msaa-cap, gl-msaa-resolve) | back end |
|---|---:|---|---|---|
| `fbo.msaa.{2,4}_samples.*`, colour | 16 each | 9 Fail (r8 rg8 rgb8 rgb565 rgba4 rgb5_a1 rgba8 srgb8_alpha8 rgb10_a2) + r16f rg16f Fail, rgba16f r11f r32f rg32f rgba32f NotSupported | storage, blit-resolve | each back end's 4x draw: 9 plausible on all four; `rgb10_a2` is a risk on the PowerVR and GC7000UL (stored RGBA8); r16f/rg16f follow the float RT rows; the 5 NotSupported stay |
| `fbo.msaa.{2,4}_samples.*`, depth/stencil | 6 each (depth16/24/32f, depth24_stencil8, depth32f_stencil8, stencil8) | Fail | storage, depth/stencil blit via `depth_resolve` / `stencil_resolve` | 4x Z/S per object: exists for the window on all four; the Mali keeps no depth samples across frames (c4) |
| `fbo.msaa.8_samples.*` | 22 | NotSupported | none | none: `max_samples` 4 keeps them |
| `fbo.completeness.samples.*` | 7 | NotSupported | **GL core only** (counts above 1, mixed counts, tex+rbo) | none |
| `fbo.invalidate.{whole,sub}.unbind_blit_msaa_{color,depth,depth_stencil,stencil}` | 8 | Fail | `attachment_gone` on invalidate, blit | 4x draw and resolve |
| `multisample.fbo_4_samples.*` | 16 | NotSupported | `GL_MAX_SAMPLES` 4 | the coverage, a2c and mask of an FBO draw: PowerVR measured on the window (ms4 image), V3D/GC/Mali by their host references |
| `multisample.fbo_max_samples.*` | 4 Fail (12 pass at 1) | Fail | max 4 | same as above |
| `multisample.fbo_8_samples.*` | 16 | NotSupported | none | none |
| `multisample.default_framebuffer.*` | 16 | NotSupported | none | an EGL 4x config of the dEQP image (plan #320's switch); the AM62P has its ms4 image |
| `rasterization.fbo.rbo_multisample_4.*` | 12 | NotSupported | max 4 | 4x draw (lines, wide lines, points, fill rules) |
| `rasterization.fbo.rbo_multisample_max.*` | 2 (`lines_wide`) | Fail | max 4 | as above; wide-line risk (also Fail at 1 sample for a reason this note did not measure) |
| `state_query.integers.max_samples_{getfloat,getinteger64}` | 2 | Fail | **GL core only**, only with a table that says 4: **a board with the feature off stays Fail** | none |
| `negative_api.buffer.blit_framebuffer_multisample` | 1 | Fail | resolve errors | none |

Rows moved with both parts, as the V3D note counts them: 34 `fbo.msaa`
(17 each of 2 and 4 samples), 7 completeness, 8 invalidate, 20 `multisample.fbo_*`
(4 and max), 14 `rasterization.fbo.rbo_multisample_*`: about 83; 2 to 3 with the GL
core alone (`max_samples_*`, maybe `blit_framebuffer_multisample`). This is
**per back end where the back end's 4x draw conforms**: the rows are the
same on the PowerVR and the V3D files; the GC7000UL has no 4x dEQP at all,
so its 83 are unmeasured until a board session runs it. The 8-sample and
default-framebuffer rows (about 60) and the 10 float NotSupported rows do not move.
Why the 2- and 4-sample colour cases are `Fail` and the 8-sample ones
`NotSupported` is read from the status, not measured: a request above the
`GL_MAX_SAMPLES` 1 gets `GL_INVALID_OPERATION`; the 8-sample cases check the
limit first.
Every number is for a build with `msaa-fbo`: the host dEQP rerun (item
`deqp-rerun`, `tools/cts/host-deqp-run.sh`, README section 2b) is run with
it per back end and records HOST-ONLY counts of statuses (NotSupported to
Fail/Pass moves), not render verdicts; board counts wait for the board
sessions (#313, #316, #320).

### (d1) HOST-ONLY baseline of the three groups, `msaa-fbo` absent (2026-11-10)

**HOST-ONLY: the linux OSAL keeps the command stream and every read-back is
black, so no Pass or Fail from a case that compares pixels is a render
verdict; the statuses that do mean something are NotSupported and the API
errors (`Got GL_INVALID_OPERATION`).** Not a board result: nothing here belongs
in `f26c24805:tools/cts/RESULTS.md`.

- yakogl commit `6770479e` (the library as built, `GL_MAX_SAMPLES` 1; the
  script printed `library and harness from 6770479e`).
- VK-GL-CTS `93bca01861b0e3ef3c387027a9791e6d065f900c`, `fetch_sources.py`, the
  `targets/yakogl` files of `tools/cts/cts-yakogl-target.patch`.
- Commands (README section 2b, `MODULE=gles3`, one `OUT` per run), for
  `GPU` in `vivante powervr v3d` and `G` in the three filters below:

```sh
tools/cts/host-deqp-run.sh --module=gles3 --gpu=$GPU --cts=<VK-GL-CTS> \
  --out=build/host-deqp/msaa-$GPU-off-<name> dEQP-GLES3.functional.<G>
# G: fbo.msaa.   multisample.fbo_max_samples.   rasterization.fbo.rbo_multisample_max.
```

The three back ends gave the same counts and the same messages in every
group (a per-back-end table each, as the plan asks):

| vivante (`GPU=vivante`) | cases | Pass | Fail | NotSupported | QualityWarning |
|---|---:|---:|---:|---:|---:|
| `fbo.msaa.` | 70 | 0 | 38 | 32 | 0 |
| `multisample.fbo_max_samples.` | 16 | 9 | 7 | 0 | 0 |
| `rasterization.fbo.rbo_multisample_max.` | 12 | 5 | 7 | 0 | 0 |

| powervr (`GPU=powervr`) | cases | Pass | Fail | NotSupported | QualityWarning |
|---|---:|---:|---:|---:|---:|
| `fbo.msaa.` | 70 | 0 | 38 | 32 | 0 |
| `multisample.fbo_max_samples.` | 16 | 9 | 7 | 0 | 0 |
| `rasterization.fbo.rbo_multisample_max.` | 12 | 5 | 7 | 0 | 0 |

| v3d (`GPU=v3d`) | cases | Pass | Fail | NotSupported | QualityWarning |
|---|---:|---:|---:|---:|---:|
| `fbo.msaa.` | 70 | 0 | 38 | 32 | 0 |
| `multisample.fbo_max_samples.` | 16 | 9 | 7 | 0 | 0 |
| `rasterization.fbo.rbo_multisample_max.` | 12 | 5 | 7 | 0 | 0 |

Failures by message, the same on all three back ends:

| group | count | message |
|---|---:|---|
| `fbo.msaa.` | 34 | `Got GL_INVALID_OPERATION at es3fFboTestCase.cpp:154` (the 2- and 4-sample `glRenderbufferStorageMultisample`, samples > 1) |
| `fbo.msaa.` | 4 | `compareThreshold(color, green)` at `es3fFboMultisampleTests.cpp:346` (`renderbuffer_resize.*`; a black read-back, meaningless) |
| `multisample.fbo_max_samples.` | 7 | `Failed` (pixel comparison against black, meaningless) |
| `rasterization.fbo.rbo_multisample_max.` | 4 / 2 / 1 | `Incorrect rasterization` / `Found invalid pixel values` / `Found invalid pixels` (black read-back, meaningless) |

**Why the NotSupported ones end so.** The 32 `fbo.msaa.` NotSupported are 20
`Sample count not supported` and 12 `Format not supported` (the float colour
formats). `FboTestCase::checkSampleCount` (`es3fFboTestCase.cpp:363`) only
asks `glGetInternalformativ(GL_SAMPLES)` for a count above the spec minimum
of 4, so the 8-sample cases end NotSupported at once, while the 2- and
4-sample cases skip the check, call `glRenderbufferStorageMultisample` and
get `GL_INVALID_OPERATION` from the core (`GL_MAX_SAMPLES` 1): those are the
34 Fails. Both move with the capability: 4 keeps the 8-sample ones
NotSupported and turns the 34 into allocations. The `fbo_max_samples` and
`rbo_multisample_max` cases show no NotSupported and no API error; what they
request from `GL_MAX_SAMPLES` was not read for this baseline, and their
Pass/Fail split is black-readback noise that moves only on a board. The
groups of (d) that are NotSupported on the boards for `GL_MAX_SAMPLES` 1
(`multisample.fbo_4_samples`, `rbo_multisample_4`, `completeness.samples`)
are not among these three filters and are not re-measured here.

(d) counts rows of the board inventories; this counts the cases each filter
selects as the script ran them (`fbo.msaa.` 70, `fbo_max_samples.` 16,
`rbo_multisample_max.` 12), so the totals differ from (d)'s Fail counts for
the same group names.

### (d2) HOST-ONLY rerun with `msaa-fbo` on `8c02fb25c` (2026-11-30)

**HOST-ONLY: the linux OSAL keeps the command stream and every read-back is
black, so no Pass or Fail from a case that compares pixels is a render
verdict; what moved and means something is NotSupported, the API errors and
the sample count a case logs.** Not a board result: nothing here belongs in
`f354a5bff:tools/cts/RESULTS.md`.

- yakogl commit `8c02fb25c` (`8c02fb25c833016a8c00f10d4e61aa8fc589de78`; every
  `OUT/commit` reads `8c02fb25c <gpu> gles3 lib-cmake-args=-DYAKOGL_MSAA_FBO=ON`).
  At this commit all three back ends report `GL_MAX_SAMPLES` 4 with the
  feature; `gc-msaa-pad` and `gc-ds-read` are in, `gc-ds-write`,
  `gc-ds-scale-convert` and the Mali items are not.
- VK-GL-CTS `93bca01861b0e3ef3c387027a9791e6d065f900c` as (d1) (the
  `HOST_DEQP_CTS` tree of `tools/cts/deps.toml`).
- Commands (README section 2b), `GPU` in `vivante powervr v3d`, the three
  filters of (d1):

```sh
tools/cts/host-deqp-run.sh --module=gles3 --gpu=$GPU --cts=<VK-GL-CTS> \
  --lib-cmake-arg=-DYAKOGL_MSAA_FBO=ON \
  --out=build/host-deqp/msaa-$GPU-on-<name> dEQP-GLES3.functional.<G>
```

- An **off arm on the same commit** (the same lines without
  `--lib-cmake-arg`, `OUT` `msaa-$GPU-off-<name>`) gave (d1)'s counts and
  messages again on all three back ends (0/38/32, 9/7/0, 5/7/0), so the last
  column below (`--compare-only=<off>,<on>`) is also the move against (d1).
  Every case of every run began; no chunk needed a second process.

| vivante (`GPU=vivante`), `msaa-fbo` on | cases | Pass | Fail | NotSupported | CompatibilityWarning | against the off arm |
|---|---:|---:|---:|---:|---:|---|
| `fbo.msaa.` | 70 | 0 | 39 | 31 | 0 | 1 NotSupported -> Fail (`4_samples.rgba16f`) |
| `multisample.fbo_max_samples.` | 16 | 9 | 7 | 0 | 0 | none |
| `rasterization.fbo.rbo_multisample_max.` | 12 | 5 | 5 | 0 | 2 | 2 Fail -> CompatibilityWarning (`interpolation.lines_wide`, `primitives.lines_wide`) |

| powervr (`GPU=powervr`), `msaa-fbo` on | cases | Pass | Fail | NotSupported | CompatibilityWarning | against the off arm |
|---|---:|---:|---:|---:|---:|---|
| `fbo.msaa.` | 70 | 0 | 39 | 31 | 0 | 1 NotSupported -> Fail (`4_samples.rgba16f`) |
| `multisample.fbo_max_samples.` | 16 | 9 | 7 | 0 | 0 | none |
| `rasterization.fbo.rbo_multisample_max.` | 12 | 5 | 5 | 0 | 2 | 2 Fail -> CompatibilityWarning (`interpolation.lines_wide`, `primitives.lines_wide`) |

| v3d (`GPU=v3d`), `msaa-fbo` on | cases | Pass | Fail | NotSupported | CompatibilityWarning | against the off arm |
|---|---:|---:|---:|---:|---:|---|
| `fbo.msaa.` | 70 | 0 | 39 | 31 | 0 | 1 NotSupported -> Fail (`4_samples.rgba16f`) |
| `multisample.fbo_max_samples.` | 16 | 6 | 10 | 0 | 0 | 3 Pass -> Fail (`constancy_alpha_to_coverage`, `constancy_both`, `constancy_both_inverted`) |
| `rasterization.fbo.rbo_multisample_max.` | 12 | 5 | 5 | 0 | 2 | 2 Fail -> CompatibilityWarning (`interpolation.lines_wide`, `primitives.lines_wide`) |

**What moved, and what is a host fact.**

- The 34 `Got GL_INVALID_OPERATION at es3fFboTestCase.cpp:154` of (d1) are
  gone on all three: `glRenderbufferStorageMultisample` takes 2 and 4 samples,
  both FBOs of every case are `GL_FRAMEBUFFER_COMPLETE`, and the
  `fbo_max_samples` cases log `Using FBO of size (512, 512) with 4 samples`.
  The status stays Fail because the next thing each case does is compare a
  black read-back.
- `fbo.msaa.4_samples.rgba16f` runs (it was `Sample count not supported`) and
  fails the black comparison; `2_samples.rgba16f` stays `Sample count not
  supported`. The 31 NotSupported are 19 `Sample count not supported` (18 of
  `8_samples`, and that one) and 12 `Format not supported` (the float formats
  without `color-buffer-float`: 4 in each sample count).
- The two `lines_wide` cases of `rbo_multisample_max` end
  CompatibilityWarning instead of Fail: with `GL_RENDERBUFFER_SAMPLES` above 1
  a failing wide-line verification is lenient ((d3),
  `es3fRasterizationTests.cpp:631-636`). On the host this is still the black
  read-back; it confirms (d3)'s reading that these two rows cannot fail on the
  verifier alone at 4 samples.
- **vivante, 12 cases: an API error, real on the host.** Every depth/stencil
  case of `fbo.msaa.{2,4}_samples` ends `GL_INVALID_OPERATION at
  es3fFboTestCase.cpp:90`: `glBlitFramebuffer` refuses the depth or stencil
  plane (`a depth blit ... into a renderbuffer of a back end without the
  ds_write entry`, and the stencil message for `stencil_resolve`). This is
  (g)'s GC7000UL row; `gc-ds-write` (in review at this commit) and
  `gc-ds-scale-convert` own it, and `deqp-rerun2` re-measures it.
- **powervr and v3d: no API error in `fbo.msaa`.** All 35 failing 2- and
  4-sample cases, the 12 depth/stencil ones included, reach the image
  comparison, so the depth/stencil blit of (g) is accepted on both
  (`gl-ds-dst-clear`, `pvr-ds-undrawn`, V3D's `depth_resolve`).
- **v3d, 4 cases: an API error, real on the host, and a status regression
  against the off arm.** `constancy_alpha_to_coverage`, `constancy_both`,
  `constancy_both_inverted` (Pass at 1 sample) and
  `proportionality_alpha_to_coverage` (Fail before, another message) end
  `glDrawArrays(GL_TRIANGLES, 0, 3): glGetError() returned
  GL_INVALID_OPERATION at es3fMultisampleTests.cpp:345`; the library logs
  `yakogl/v3d: draw refused: alpha-to-coverage is not implemented`
  (`src/v3d/state.rs`, `unsupported`: the V3D 4.2 has no control-list bit for
  alpha-to-coverage, Mesa computes it in the fragment shader). At 1 sample the
  state was inert; on a 4x FBO the refusal is reached. This is not in (c2) or
  (h): **with `msaa-fbo` the V3D gains 4 failing `fbo_max_samples` rows (and
  the same 4 of `fbo_4_samples`, not run here) until the V3D draws
  alpha-to-coverage**, on a board as on the host.

**Each failing case, one cause.** `F` is the count on vivante / powervr / v3d.

| cases | F | cause |
|---|---|---|
| `fbo.msaa.{2,4}_samples.` colour: `r8 rg8 rgb8 rgb565 rgba4 rgb5_a1 rgba8 srgb8_alpha8 rgb10_a2 r16f rg16f`, and `4_samples.rgba16f` | 23 / 23 / 23 | `Image comparison failed`: black read-back against the reference render ((d3), `colorCompare`); no host cause, (h) row 1 |
| `fbo.msaa.{2,4}_samples.` depth/stencil: `depth_component16 depth_component24 depth_component32f depth24_stencil8 depth32f_stencil8 stencil_index8` | 12 / 12 / 12 | vivante: the blit's `GL_INVALID_OPERATION` above, (g) GC7000UL row (`gc-ds-write`, `gc-ds-scale-convert`). powervr, v3d: `Image comparison failed`, black read-back ((d3)(b)); the blit is accepted |
| `fbo.msaa.renderbuffer_resize.{nonms_to_nonms,nonms_to_ms,ms_to_nonms,ms_to_ms}` | 4 / 4 / 4 | `compareThreshold(color, green)` at `es3fFboMultisampleTests.cpp:346`: black read-back against green ((d3)); no GL error on the way, unchanged from (d1) |
| `multisample.fbo_max_samples.{num_samples_polygon,num_samples_line,depth}` | 3 / 3 / 3 | `Failed`: one colour (black) where `numSamples + 1` are wanted ((d3), `NumSamplesCase`) |
| `multisample.fbo_max_samples.stencil` | 1 / 1 / 1 | `Failed`: black read-back ((d3), `SampleStencilCase`) |
| `multisample.fbo_max_samples.proportionality_sample_coverage{,_inverted}` | 2 / 2 / 2 | `Failed`: the red sum never reaches `0xff * numPixels` on a black read-back ((d3)) |
| `multisample.fbo_max_samples.proportionality_alpha_to_coverage` | 1 / 1 / 1 | vivante, powervr: as the row above. v3d: the alpha-to-coverage draw refusal above ((c2), `src/v3d/state.rs`) |
| `multisample.fbo_max_samples.constancy_{alpha_to_coverage,both,both_inverted}` | 0 / 0 / 3 | v3d only: the alpha-to-coverage draw refusal above. vivante and powervr Pass, which a black read-back gives for free (no green pixel, (d3)) |
| `rasterization.fbo.rbo_multisample_max.primitives.{triangles,lines,points}` | 3 / 3 / 3 | `Incorrect rasterization`: black read-back against the analytic coverage ((d3), FULL must be white) |
| `rasterization.fbo.rbo_multisample_max.interpolation.triangles` | 1 / 1 / 1 | `Found invalid pixel values`: black read-back ((d3)) |
| `rasterization.fbo.rbo_multisample_max.fill_rules.clipped_full` | 1 / 1 / 1 | `Found invalid pixels`: black read-back ((d3)) |

Sums: 39 + 7 + 5 on vivante and powervr, 39 + 10 + 5 on v3d. The Pass
counts (9 or 6, and 5) are black-read-back passes of cases that count or
forbid pixels and say nothing about the 4x draw. (h)'s first table was read
on `ec4237fc`, before `v3d-msaa-fbo`; its vivante and powervr columns are
this rerun's counts, its v3d column is replaced by the v3d table above.

### (d4) HOST-ONLY rerun 2 with `msaa-fbo` on `e95dff970` (2026-12-01)

**HOST-ONLY: the linux OSAL keeps the command stream and every read-back is
black, so a Fail with `Image comparison failed` or a black-image message is a
pixel comparison on a black read-back, not a verdict. The moves that mean
something are an API error turning into a later status, NotSupported, and a
log line.** Not a board result.
(d1) and (d2) above stay as `deqp-rerun` recorded them.

- yakogl commit `e95dff970` (`e95dff970fb1c4b487e391356bb2a119f14898f2`; every
  `OUT/commit` reads `e95dff970 <gpu> gles3
  lib-cmake-args=-DYAKOGL_EXTRA_FEATURES=msaa-fbo`). In it: `gl-ds-dst-clear`,
  `pvr-ds-undrawn` (no change needed), `gc-ds-write`, `gc-ds-scale-convert`,
  `mali-ds-write` and `gc-msaa-pad`. Not in it: `gc-ds-write-scale2`.
- VK-GL-CTS `93bca01` (`HOST_DEQP_CTS`, built with `deps-env.sh --build`).
- Commands (README 2b), `GPU` in `vivante powervr v3d`, `MODULE=gles3`,
  `EXTRA_FEATURES=msaa-fbo`, one `OUT` per run, filters `fbo.msaa.`,
  `multisample.fbo_max_samples.`, `rasterization.fbo.rbo_multisample_max.`,
  `fbo.blit.depth_stencil.` and `fbo.invalidate.` (the eight
  `unbind_blit_msaa` cases read from it; a filter of the case's short name is
  refused, the script prefixes `dEQP-GLES3.functional.`). Every case began.

| group (cases) | vivante, powervr, v3d: Pass / Fail / NotSupported / CompatibilityWarning |
|---|---|
| `fbo.msaa.` (70) | 0 / 39 / 31 / 0 on all three (as (d2)) |
| `multisample.fbo_max_samples.` (16) | 9 / 7 / 0 / 0 on vivante and powervr; 6 / 10 / 0 / 0 on v3d (as (d2)) |
| `rasterization.fbo.rbo_multisample_max.` (12) | 5 / 5 / 0 / 2 on all three (as (d2)) |
| `fbo.blit.depth_stencil.` (28) | 0 / 16 / 12 / 0 on all three; no baseline in (d2) |
| `fbo.invalidate.*unbind_blit_msaa_*` (8) | 0 / 8 / 0 / 0 on all three; no baseline in (d2) |

**Moves against (d2), case by case.**

| case set | back end | (d2) | now | kind |
|---|---|---|---|---|
| `fbo.msaa.{2,4}_samples.{depth_component16,depth_component24,depth_component32f,depth24_stencil8,depth32f_stencil8,stencil_index8}` (12) | vivante | Fail, `GL_INVALID_OPERATION at es3fFboTestCase.cpp:90` (the blit refusal) | Fail, `Image comparison failed` | **meaningful**: the API error is gone, the depth/stencil resolve blit is accepted (`gc-ds-write`, `gc-ds-scale-convert`); the remaining Fail is a pixel comparison on a black read-back, **not a verdict** |
| the same 12 | powervr, v3d | Fail, `Image comparison failed` | the same | no move |
| every other `fbo.msaa.` case (58) | all | as (d2) | as (d2) | no move (23 colour, 4 `renderbuffer_resize` black comparisons; 19 `Sample count not supported`, 12 `Format not supported`) |
| `multisample.fbo_max_samples.`, `rbo_multisample_max.` | all | as (d2) | as (d2) | no move; v3d keeps the 4 alpha-to-coverage `GL_INVALID_OPERATION` at `es3fMultisampleTests.cpp:345` (meaningful, owned by plan #330) |

- **Vivante's depth/stencil error count in `fbo.msaa.` is 12 -> 0.** No case
  of `fbo.msaa.`, `fbo.blit.depth_stencil.` or the eight invalidate cases
  ends in an API error on any of the three back ends.
- **The 1x fallback line.** The size line `yakogl/vivante: a WxH target is
  not a resolve size (width a multiple of 16, height of 4); drawing
  single-sampled` is gone from every vivante run (`gc-msaa-pad`). One log-once
  line remains, `a 4x framebuffer object drawn single-sampled: a colour
  format the resolve engine does not average`, first at
  `fbo.msaa.2_samples.r16f` (the float formats, whose `Format not supported`
  rows end NotSupported anyway); that is the format rule, not the size one.
- `fbo.blit.depth_stencil.` (1x, no multisample): 16 Fail, all `Image
  comparison failed` (black read-back, not a verdict), and 12 NotSupported,
  all `Separate depth and stencil buffers not supported` (the dEQP's own skip
  for the separate-attachment cases). No `GL_INVALID_OPERATION`, so the
  `ds_write` of vivante (and the PowerVR and V3D paths) accepts the 1x blits
  too, `*_scale` included.
- `fbo.invalidate.{sub,whole}.unbind_blit_msaa_{color,depth,depth_stencil,stencil}`
  (8): all Fail with `Image comparison failed` on all three; no API error,
  so a multisample read FBO blitted after `glInvalidateFramebuffer` is
  accepted. Black read-back, not a verdict.
- The NotSupported count of (g) / (h) is pinned: **31 in `fbo.msaa.` = 19
  `Sample count not supported` (18 `8_samples` cases and
  `2_samples.rgba16f`) + 12 `Format not supported`**, on all three.
- Not run here: `gc-ds-write-scale2` (the scale-2 plane write and parked
  clear of the GC7000UL) was not in the tip; Mali has no host dEQP library.

### (d5) HOST-ONLY rerun 3 with `msaa-fbo` on `45cc999e7` (2026-12-03)

rerun 3, HOST-ONLY, 2026-12-03, commit `45cc999e7`. **Unchanged from (d4)**:
with `msaa-fbo` on, `GPU=vivante`, `GPU=powervr` and `GPU=v3d` each give the
same Pass / Fail / NotSupported counts as (d4) in all three groups,
`dEQP-GLES3.functional.fbo.msaa`, `multisample.fbo_max_samples` and
`rasterization.fbo.rbo_multisample_max`. The tables are not repeated; read
them in (d4). The cause table (h) stays as it is, since no cause changed.

- The PowerVR sample-store re-key (`tests/es3_msaa_pvr_store_keys.rs`) and
  the host test files added since `e95dff970` moved no host dEQP count.
- On v3d the only meaningful Fail is the 4 alpha-to-coverage cases.
- Host only: nothing here is measured on a board.

Practical: run host reruns of different back ends one after another, not in
parallel. They share the `build/host-deqp` library builds, and a parallel run
failed on a libEGL symlink race. `HOST_DEQP_CTS` can point at a built CTS
tree, so the CTS build is skipped.

### (d3) What each group compares, and the depth/stencil resolve destination

Read from VK-GL-CTS `93bca01861b0e3ef3c387027a9791e6d065f900c`; every
`file:line` below was checked against that tree (clone at the deps cache,
`vk-gl-cts-93bca01`). Paths are under `modules/gles3/functional/` unless they
start with `framework/`. Thresholds are 8-bit channel steps.
`getFormatThreshold` is `es3fFboTestUtil.cpp:1167-1180`: per channel
`ceil(255 * 2 / (2^bits - 1))` from the format's mantissa bits
(`calculateU8ConversionError`, `:1153-1165`; 1 for a channel with no bits), so
RGBA8 gives 2 and the `RGBA(12,12,12,12)` floor decides for it.
`tcu::compareThreshold` is `framework/common/tcuRGBA.hpp:206`,
`tcu::bilinearCompare` is `framework/common/tcuImageCompare.cpp:1555`,
`tcu::pixelThresholdCompare` is `:1530`.

| group | rule and threshold | against | file:line |
|---|---|---|---|
| `fbo.msaa.*`, colour only | `tcu::bilinearCompare`, per-channel threshold `max(getFormatThreshold(colorFormat), RGBA(12,12,12,12))` | a reference render of the same `render()` on `sglr::ReferenceContext` | `es3fFboMultisampleTests.cpp:241-247` (`colorCompare`), dispatch `:249-255` (colour-only picks `colorCompare`); reference render `es3fFboTestCase.cpp:106-117`, compare call `:119` |
| `fbo.msaa.*`, with depth/stencil | `FboTestCase::compare`: `tcu::fuzzyCompare` with threshold `0.05f`, passes when the fuzzy difference is `<= 0.05` | the same reference render | `es3fFboTestCase.cpp:125-129`; `framework/common/tcuImageCompare.cpp:478-481` (the `Surface` overload) into `:229-237` (`difference <= threshold` at `:237`); dispatch `es3fFboMultisampleTests.cpp:249-255` |
| `fbo.msaa.renderbuffer_resize.*` | every pixel of the 40x40 (`W2 = H2 = 40`, `:288`) resolve `compareThreshold(color, green, max(getFormatThreshold(GL_RGBA8), RGBA(12,12,12,12)))` | fixed colour (green, the last clear `:322`) | `es3fFboMultisampleTests.cpp:340-348`; the 10x10 storage is reallocated to 40x40 after a clear, `:314-322`; the blit is `:330`; every step must raise no GL error (`:303`, `:324`, `:332`, `:338`) and the multisample FBO must stay complete (`:317`, `:321`) |
| `multisample.fbo_max_samples.num_samples_*` | the image must hold `numSamples + 1` distinct colours, two colours equal when within `RGBA(3,3,3,3)`; fewer after the iteration cap is Fail (a quality warning only for a target of 2048 or more with at least half the samples) | no reference: counts colours | `es3fMultisampleTests.cpp:611-627`, `:635-658` (Fail `:656`, warning `:652-654`), Pass `:668-674`; sample count from `glGetInternalformativ(GL_SAMPLES)` at `:451` (only when the case's FBO sample count is 0, `:444-452`) |
| `multisample.fbo_max_samples.common_edge_*` | `isPixelRegionUnicolored`: every pixel of a region within `RGBA(3,3,3,3)` of one colour | fixed: the region's own first colour | `es3fMultisampleTests.cpp:120-155` (compare at `:139-144`, first colour `:146-150`); the error image uses a centre pixel as the colour, `:157-171` (`:164`); used at `:1004`, Fail `:1014-1023` |
| `multisample.fbo_max_samples.sample_coverage_invert` | `pixelThresholdCompare` with `RGBA(0)`: bit-identical | a render of the same pattern with `GL_SAMPLE_COVERAGE` off, not a reference render (`CoverageMaskInvertCase`: pattern drawn plain `:1622-1624`, then drawn twice with coverage and its inverted mask `:1631-1639`, additive blend `:1613-1615`) | `es3fMultisampleTests.cpp:1565-1577`, `:1644-1646` |
| `multisample.fbo_max_samples.stencil` | `SampleStencilCase` is a plain `MultisampleCase`, not a `NumSamplesCase`: it first needs the colour buffer to clear to exactly black (`clr != RGBA::black()` is a Fail, `:1189-1201`), then `pixelThresholdCompare` with `RGBA(0)`: bit-identical | the first image of the same case (pattern with stencil `GL_REPLACE` `:1154-1171`, redrawn as a full quad with `GL_EQUAL` `:1180-1209`) | `es3fMultisampleTests.cpp:1117-1127`, `:1215-1216` |
| `multisample.fbo_max_samples.depth` | `SampleDepthCase` is a `NumSamplesCase` (FBO with depth, `FboParams(n, true, false)`, `:1063`): the distinct-colour count above; 50 intersecting black or white triangles with `GL_LESS` | colour count | `es3fMultisampleTests.cpp:1047-1065`, `:1067-1082`, `:1084-1107`; `NumSamplesCase` `:558-675` |
| `multisample.fbo_max_samples.proportionality_*` | not a pixel compare: the red sum of the image must not fall from frame to frame (`:1371-1377`), be exactly 0 on the first frame (`:1381-1386`) and exactly `0xff * numPixels` on the last (`:1388-1394`) | counts, no reference | `es3fMultisampleTests.cpp:1361-1396`; Pass `:1400-1410` |
| `multisample.fbo_max_samples.constancy_*` | any pixel with `getGreen() > 0` after the red quad overdraws the green one is a Fail | counts, no reference | `es3fMultisampleTests.cpp:1500-1543`; Pass `:1545-1550` |
| `rasterization.fbo.rbo_multisample_max.*` | `verifyTriangleGroupRasterization` (triangles, fill rules; STRICT: no missing or unexpected pixel), `verifyLineGroupRasterization` (lines), `verifyPointGroupRasterization` (points); see below | an analytic coverage map, not a render | `es3fRasterizationTests.cpp:495`, `:629`, `:776`; the group is `:2540-2541` in the table `:2536-2542`, its member list `:2551-2618` |

How the rasterization verifier decides
(`framework/common/tcuRasterizationVerifier.cpp`): the multisampled case
(`numSamples != 0`) is chosen at `:2961` (triangles, `verifyTriangleGroupRasterization`
`:2947`), `:3164-3170` (lines, `verifyLineGroupRasterization` `:3161`:
`verifyMultisampleLineGroupRasterization`, defined `:1005`, a line is two
triangles) and `:3240-3245` (points, `verifyPointGroupRasterization` `:3240`: always the
multisample path, `verifyMultisamplePointGroupRasterization` `:1439`). The
triangle case passes no mode, so it takes the default `VERIFICATIONMODE_STRICT`
of the declaration (`tcuRasterizationVerifier.hpp:183-185`). A pixel with
reference coverage NONE must match black within `compareColors` (`:3071-3078`);
PARTIAL accepts anything (`:3080-3107`, "anything goes" at `:3099`); FULL must match white
(`:3109-3121`). `compareColors` (`:93`) allows `1 << (8 - bits)` per channel
(`:95-97`), compared with `<=` (`:99-101`): 1 for an 8-bit channel. STRICT fails on one missing or
unexpected pixel; WEAK allows 10 (`weakVerificationThreshold`, `:2959`,
`:3128-3132`). The parameters the test passes are `args.numSamples` from
`GL_RENDERBUFFER_SAMPLES` of the attachment (`es3fRasterizationTests.cpp:302-308`,
the window's `getNumSamples()` for the default target `:303`),
`subpixelBits` (`GL_SUBPIXEL_BITS`, `:315`) and the colour bits of the pixel format
(triangles `:487-491`, lines `:617-621`, points `:768-772`). The result is read after a `glBlitFramebuffer` into a
single-sample RGBA8 renderbuffer (the blit target is built `:276-298`,
`:281-294`; the resolve of this note); a
wrong resolve therefore shows up as a Fail in every case, not only edge
pixels. The `rbo_multisample_max` request is the `glGetInternalformativ`
maximum of the colour format (`:191-197`, `SAMPLE_COUNT_MAX = -2` at `:114`, with no NotSupported path); the
`_4` rows throw NotSupported when that maximum is below 4 (`:198-201`).
With `max` 4 both groups draw the same 4x render, so one implementation moves both.
For wide lines the case is lenient with samples above 1: a failing
`verifyLineGroupRasterization` at `lineWidth != 1` becomes pass and is
reported as a compatibility warning (`:631-636`, `:649-651`). This means
the 2 `lines_wide` rows of the RC8 file (Fail today) cannot fail on the
verifier alone once `GL_RENDERBUFFER_SAMPLES` reads above 1; their present
Fail at 1 sample is not explained by the verifier read here.

(b) For an `fbo.msaa` case with depth or stencil the resolve destination is
a **second, single-sample FBO with its own depth/stencil renderbuffer**
(`glRenderbufferStorageMultisample(..., samples = 0, ...)`,
`es3fFboMultisampleTests.cpp:102-131`: `samples = ndx ? 0 : m_numSamples`
at `:107`, the storage at `:111` and `:117`), not the colour texture. Depth is
attached for a depth format, stencil for a stencil one (`:124-127`); a
`checkFramebufferStatus` on both FBOs (`:129-130`) means a back end that
cannot make the 4x FBO complete fails there (an unsupported status is
NotSupported, `es3fFboTestCase.cpp:96-101`). The 4x FBO is filled before the
blit by a depth and stencil clear (`:137`), a gradient quad (`:142`) and 8
random quads with `GL_ALWAYS` and stencil `GL_INCR` (`:144-172`). The
blit is one `glBlitFramebuffer` of the whole size, scale 1, `GL_NEAREST`,
with `GL_COLOR_BUFFER_BIT` plus `GL_DEPTH_BUFFER_BIT` and
`GL_STENCIL_BUFFER_BIT` as the format has them (`:178-183`). The case
never reads depth or stencil back: it renders 8 flat quads with
`GL_LESS`, depth writes off and colour mask blue at depths `-1 + k * 0.25`
(`:187-210`) and 4 full-screen quads with `GL_EQUAL` on stencil values 0 to
3 and colour mask green (`:212-236`) into the resolve FBO, then reads the
colour (`:238`). So the resolved depth and stencil are checked only through those 8 depth
and 4 stencil steps, against the reference render with the 0.05 fuzzy
threshold (`es3fFboTestCase.cpp:125-129`), which accepts a one-step
difference at a few edge pixels but not a whole region moved a step. Any one
real sample of the 4 that the blit stores satisfies it where the
quads cover whole pixels, which is the sample-0 choice of (f); averaging
depth would not, since it invents values between steps. This rests on the
(f4) text for the Mali, which says the destination of a depth/stencil
resolve holds any one real sample; no new Mali source was read for (d3).

## (f) Resolve semantics per GPU

What a 4x-to-1x resolve does on each back end, as Mesa 26.2.1 does it (a
reading of code, MIT parts only; nothing here is measured on a board unless a
cell says so) and where yakogl stands. Columns: the resolve operation, the
space the colours are averaged in, Mesa `file:line` (under `src/` of the
Mesa tree), and yakogl `file:line` or **board only**. **board only** means
Mesa does not say and the hardware has to be read back on a board; it is
not a pass. The `glBlitFramebuffer` resolve averages the samples of a
colour (integer formats take one sample, as Mesa's blitter does) and
leaves depth and stencil to one sample; sample 0 is the plan's choice, as
Mesa's.

Mesa lines found moved against the earlier read, corrected here:
`v3dx_rcl.c` store decimate is 158 / 165 / 167 (ALL_SAMPLES / 4X /
SAMPLE_0), not 166-168; the depth blit job is `v3d_tlb_blit`
(`v3d_blit.c:512-620`, the Z/S store at 613), its `FIXME: support
depth/stencil` at 405 belongs to the *fast* path only.

### (f1) V3D (`gallium/drivers/v3d`, yakogl `driver/src/v3d/v3d_job.c`)

The tile buffer resolves in the TLB when its internal type is 8-bit or 16F
(`v3d_format_supports_tlb_resolve_and_blend`, `v3d_formats.c:148-166`; the
caller falls back to a shader blit otherwise, `v3d_blit.c:382-388`).
sRGB and RGB10_A2 are both 16F at 64 bpp, with the conversion at tile
buffer load and store (`v3dx_format_table.c:250-259`), so the average is
taken on the halves: linear for sRGB, the unorm value for RGB10_A2.

| row | resolve operation | averaging space | Mesa | yakogl |
|---|---|---|---|---|
| RGBA8 | TLB store, `DECIMATE_MODE_4X` from a 4x blit buffer | tile buffer, 8-bit normalised | `v3dx_rcl.c:159-166` (4X at 165), `v3d_blit.c:382-388`, `v3dx_format_table.c:65` | `v3d_job.c:1136` (4X store of RT0), kept samples `:1118-1121` and load `:1056-1059`, both `RGBA8` literals |
| SRGB8_ALPHA8 | same store; the tile buffer holds 16F linear | linear (decoded at load, encoded at store) | `v3dx_format_table.c:67`, `:250-259`; `v3d_formats.c:160-166` | typed target: `rt_internal` `v3d_job.c:155-161` (16F, 64 bpp, clamp NORM); the 4x path refuses typed targets (`v3d_job.c:311-316`) and its samples are the `RGBA8` literal at `:1118` |
| RGB10_A2 | same store, 16F | unorm value (no gamma) | `v3dx_format_table.c:71`, `:252`, `:255-259` | `rt_internal` `v3d_job.c:162-170`; same refusal and literal as the sRGB row |
| depth (D24S8) | `v3d_tlb_blit`: Z store with `decimate SAMPLE_0` into a 1x D24S8 buffer (`resolve_4x` is false for Z/S) | none: sample 0 | `v3d_blit.c:512-620` (store at 613), `v3dx_rcl.c:165-167`, `:286-309`, `:105-107` (load of the 4x source `ALL_SAMPLES`) | today `zs_decimate` = `ALL_SAMPLES` at 4x (`v3d_job.c:1080-1081`), stored at `:1174-1179`; `v3d_depth_resolve` (`src/v3d/backend.rs:4798`) reads a 1x layout, so no kept-sample copy for it exists |
| stencil | same store, stencil half of D24S8 (`S8` format when split) | none: sample 0 | `v3dx_rcl.c:288-304` | `v3d_job.c:1186-1192` (`zs_decimate`), `:1080-1081` |

For the V3D item: (1) keep the samples per RT in that RT's own output
format (`rt_fmt` + `rt_internal`, `v3d_job.c:259`, `:151`), not the `RGBA8`
literal at `v3d_job.c:1118` (and the load at `:1056`), or an sRGB/RGB10_A2
4x target would be stored as 8-bit bytes the tile buffer cannot hold; (2)
lift the typed-target refusal at 4x (`v3d_job.c:311-316`); (3) let
`v3d_depth_resolve` and `v3d_stencil_resolve` read one sample of a 4x
depth/stencil. Done on the CPU, not by a second store (plan #592, item
fix-invalidate-blit-msaa): `zs_msaa_sample0` (`src/v3d/backend.rs`) reads
the kept 4x D24S8 level (`v3d_tex_layout_msaa`, the UIF XOR dropped, as
`zs_buf` lays it out) and takes sample 0 of each pixel, the texel (2x, 2y)
of the doubled image: Mesa's compiler places sample s of pixel (x, y) at
(2x + (s & 1), 2y + (s >> 1)) when it lowers a multisample texel fetch
(`src/broadcom/compiler/v3d_nir_lower_txf_ms.c`), the same samples the TLB
stores `ALL_SAMPLES`. A sample-0 store beside the 4x one, as Mesa's
`v3d_tlb_blit` makes, would cost every 4x job a 1x D24S8 buffer and a store
for the few frames that are blitted or read. Host-tested only
(`tests/es3_invalidate_blit_msaa_v3d.rs`); which sample the TLB stores where
is BOARD-UNVERIFIED. A 4x S8 buffer still answers 1.

### (f2) PowerVR (`imagination/vulkan`, yakogl `src/pvr`)

Colour: the PBE's `downscale` bit on the end-of-tile store
(`pvr_arch_job_common.c:282`, `reg.downscale = surface_params->down_scale`),
averaging in the PBE. An sRGB format uses an F16 source and `gamma` on
(`pvr_arch_pbe_get_src_format_and_gamma`, `pvr_arch_job_common.c:56-60`,
`gamma` set at `:166-171`, format row `pvr_arch_formats.c:213`); RGB10_A2
is `A2R10B10G10` with an F16 source and no gamma (`pvr_arch_formats.c:223`),
so an sRGB average is in the F16 linear values, encoded on store.
Depth and stencil do not go through the PBE at 4x unless the format is
depth-only and the mode is average (`pvr_can_pbe_resolve_ds_attachment`,
`pvr_arch_cmd_buffer.c:4041-4057`: stencil, any other mode, or a part
without `gs_rta_support` is refused): they take `PVR_RESOLVE_TYPE_TRANSFER`
(`pvr_arch_cmd_buffer.c:4374`, `:4412`), a transfer-engine pass.
`PVR_RESOLVE_SAMPLE0` (a `VK_RESOLVE_MODE_SAMPLE_ZERO_BIT`,
`pvr_arch_cmd_buffer.c:3737-3738`) goes to the `default:` of the transfer
setup (`pvr_arch_job_transfer.c:2098-2105`): instance-rate shader, the TPU
told the sample count and the shader's `sno` naming the sample.
`PVR_RESOLVE_BLEND` on a D24S8 pixel format is an instance-rate USC filter
(`pvr_int_pbe_pixel_requires_usc_filter`, `:1974-1992`), not PBE downscale.

| row | resolve operation | averaging space | Mesa | yakogl |
|---|---|---|---|---|
| RGBA8 | PBE `downscale`, source 8 per channel, U8U8U8U8 | stored value (normalised, no gamma) | `pvr_arch_job_common.c:282`, `:39-79`, `pvr_arch_formats.c:105` | `pbe_reg_words` `src/pvr/backend.rs:896-915`, called with `downscale = b.samples > 1` at `:8958` (window only) |
| SRGB8_ALPHA8 | PBE `downscale`, F16 source, `gamma` on | linear (F16), encoded on store | `pvr_arch_job_common.c:56-60`, `:166-171`, `pvr_arch_formats.c:213` | `gamma: gles_surf_is_srgb` `backend.rs:914`; F16 source `:1017-1021`; order of average and encode: **board only** |
| RGB10_A2 | PBE `downscale`, F16 source, no gamma | unorm value | `pvr_arch_formats.c:223` | its own surface, `pbe_emit_words` packmode A2R10B10G10 over F16 (`docs/es3/pvr-formats.md` 10.1); the averaging on silicon: **board only** |
| depth | transfer pass, `PVR_RESOLVE_SAMPLE0` (average is the PBE only for a depth-only format with `gs_rta_support`) | none | `pvr_arch_cmd_buffer.c:4041-4057`, `:3737-3738`, `pvr_arch_job_transfer.c:2098-2105` | window/CPU path: `ds_resolve` `backend.rs:4259`, `pvr_backend_depth_resolve` `:4909`; the hardware sample-0 position: **board only** |
| stencil | same transfer pass (the PBE refuses stencil) | none | `pvr_arch_cmd_buffer.c:4053` | `pvr_backend_stencil_resolve` `backend.rs:4982`; sample position **board only** |

### (f3) GC7000UL (`gallium/drivers/etnaviv`, yakogl `src/vivante`)

Colour: the resolve engine (RS) copies the 2x2 (4x) tiled source into the
single-sampled target with `RS_CONFIG_DOWNSAMPLE_X`/`_Y` set when the source
has more samples (`etnaviv_rs.c:697-707`, config bits `:96-97`). Mesa does
not say how the RS averages or in which space; it takes no scaling
(`:712-719`), no mask (`:721-726`) and the same format on both sides
(`:728-738`), and only the formats of `translate_rs_format`
(`etnaviv_translate.h:279-310`). `etna_compatible_rs_format` (any
same-size format) is allowed only when *not* downsampling
(`etnaviv_rs.c:740-747`), so SRGB8_ALPHA8 (`R8G8B8A8_SRGB`: only the `B8G8R8A8`
variant is in the RS table, `etnaviv_translate.h:306-309`) and RGB10_A2 have
no RS resolve in Mesa and fall to the blitter's shader resolve
(`etnaviv_clear_blit.c`, `u_blitter.c`), which averages the sampled
values. Depth/stencil: a D24S8 resolve is a whole-pixel RS copy as
`RS_FORMAT_D32` (`etnaviv_translate.h:288-289`); Mesa promotes a depth
or stencil mask to the whole pixel for it (`etnaviv_clear_blit.c:171-180`),
so depth and stencil resolve together, and which sample the RS keeps is
not said.

| row | resolve operation | averaging space | Mesa | yakogl |
|---|---|---|---|---|
| RGBA8 | RS copy, `A8R8G8B8`, DOWNSAMPLE_X/Y | the RS's (raw 8-bit channels): **board only** | `etnaviv_rs.c:697-707`, `etnaviv_translate.h:306-309` | `emit_resolve` `src/vivante/backend.rs:1032-1049` (config at `:1041`), window only, `GC_MSAA_ENABLE` off; RS format `ms_rs_format` `:1022-1028` |
| SRGB8_ALPHA8 | not an RS format in Mesa (`R8G8B8A8_SRGB`); shader resolve in Mesa | blitter: sampled values, averaged (`util_make_fs_msaa_resolve` sums and multiplies by 1/n, `u_simple_shaders.c:790`) | `etnaviv_translate.h:306-309`, `u_blitter.c:1002-1030` | `ms_rs_format` gives `A8R8G8B8` for every 32-bit target: the RS averages the encoded bytes (**board only** whether that matches the dEQP tolerance) |
| RGB10_A2 | no RS format (`R10G10B10A2` absent from `translate_rs_format`); shader resolve | blitter: sampled unorm values | `etnaviv_translate.h:279-310`, `u_blitter.c:1002-1030` | stored RGBA8 (note (d)); an `A8R8G8B8` RS would average the four 8-bit fields of the word, wrong: the item must refuse the RS for it or draw single-sampled. **board only** for any other route |
| depth | whole-pixel RS copy, `D32`, mask promoted | none | `etnaviv_translate.h:288-289`, `etnaviv_clear_blit.c:171-180` | CPU resolve `resolve_depth` `src/vivante/ds_cache.rs:595`; the sample the RS keeps: **board only** |
| stencil | same copy (a stencil-only mask is promoted) | none | `etnaviv_clear_blit.c:171-180` | no stencil resolve of a 4x surface; **board only** |

### (f4) Mali (`gallium/drivers/panfrost`, `panfrost/lib`, yakogl `src/mali`)

Two routes in Mesa. (1) Gallium `panfrost_blit` runs `util_blitter` on the
*linear* view of both formats (`pan_blit.c:91`, `:95`: `util_format_linear`),
so an sRGB resolve averages the encoded values; the blitter's colour
resolve shader sums the samples and divides by their number
(`u_simple_shaders.c:790`), integer formats copy one sample
(`u_blitter.c:1005-1009`), and depth/stencil to a 1x destination draws
with sample index 0 (`u_blitter.c:1975-1986`; the MSAA-to-MSAA path loops the
samples, `:1955`). (2) The tile writeback `MALI_MSAA_AVERAGE` (a view with
more samples than its image, `pan_desc.c:26-41`, used for the render target
at `:1033` and the Z/S at `:518-521`), which yakogl uses. Mesa's newer
framebuffer-preload code folds a resolve into the store only for
`SAMPLE_0` on Z/S ("Z/S only supports SAMPLE_0", `pan_fb.c:177-179`), and
for colour only for formats that blend in hardware
(`pan_format_supports_msaa_average`, `pan_format.h:372-383`: not the
formats needing a blend shader, nor F16 before v11); sRGB is an R8G8B8A8
tile-buffer format with the sRGB flag (`BFMT_SRGB`, `pan_format.c:62-65`),
RGB10_A2 is blendable (`pan_format.c:108`). Which space the hardware
AVERAGE works in is not stated: **board only**.

| row | resolve operation | averaging space | Mesa | yakogl |
|---|---|---|---|---|
| RGBA8 | tile writeback `MALI_MSAA_AVERAGE` (or the blitter's summed fetches) | the tile buffer's 8-bit unorm: **board only** | `pan_desc.c:26-41`, `:1033`; `pan_format.c:62-65` | `Msaa::AVERAGE` `src/mali/frame.rs:2198-2208`, `resolve_frame` `:2337` |
| SRGB8_ALPHA8 | same writeback; blitter route on the linear view | blitter: encoded values (`pan_blit.c:91`, `:95`); writeback: **board only** | `pan_blit.c:91`, `:95`; `pan_format.c:62-65` | colour target format `TargetFormat` in `frame.rs`; sRGB 4x: **board only** |
| RGB10_A2 | same writeback (blendable); blitter route otherwise | unorm value | `pan_format.c:108`, `pan_format.h:372-383` | no 4x target of this format: **board only** |
| depth | blitter: `sample 0` draw; folded store: `SAMPLE_0` only | none | `u_blitter.c:1975-1986`, `pan_fb.c:177-179` | `frame.rs:2149-2154` writes the 4x D24S8 with **AVERAGE**, not SAMPLE_0 as Mesa's newer path would: which sample the hardware keeps is **board only** |
| stencil | same | none | same | same: **board only** |

### (f5) What each `*-msaa-fbo` item must implement

- **All four:** the resolve is colour average, depth/stencil one sample.
  Choose sample 0 where the back end can; where it cannot say (GC7000UL
  RS, Mali AVERAGE on Z/S) write the sample down in the host test as
  "unmeasured" and leave the cell of this note **board only** until a board
  run fills it. Integer formats copy one sample (Mesa: `u_blitter.c:1005`).
  `max_samples` stays 0 until the item's host test passes (note (a)).
- **`v3d-msaa-fbo`:** the three points under (f1): per-RT sample format,
  typed 4x targets, a sample-0 depth/stencil read for `v3d_depth_resolve`.
  sRGB and RGB10_A2 average on the 16F halves, as the TLB does.
- **`pvr-msaa-fbo`:** colour through `downscale` (`pbe_reg_words`,
  `gamma` for sRGB, F16 source); depth/stencil need their own sample-0
  path, not the PBE (Mesa: transfer pass, (f2)); RGB10_A2 stays refused or
  single-sampled while it is stored RGBA8.
- **`gc-msaa-fbo`:** RS `D32` for D24S8 (depth and stencil together);
  `ms_rs_format` must not hand RGB10_A2 or sRGB to the `A8R8G8B8` RS
  without a host test that pins the choice; sizes the RS cannot resolve are
  open point 4 of (e).
- **`mali-msaa-fbo`:** the writeback AVERAGE for colour; decide Z/S
  (`SAMPLE_0` as `pan_fb.c:177-179`, against `frame.rs:2149-2154`'s
  AVERAGE) in the item's host test and mark the hardware choice **board
  only**.

## (g) The 4x depth/stencil resolve: sample 0 on every back end

Design of item `msaa-ds-design`, carried here by `msaa-note-ds`; it fills the
"which sample" cells that (f) left open. Docs only: no code of it has landed.

**The rule.** A depth or stencil resolve keeps **sample 0** of the 4x surface
on every back end and never averages (averaging invents depth between the
steps that (d3)(b) shows the case needs). Mesa does the same: the blitter
draws a depth/stencil resolve with sample index 0 (`u_blitter.c:1975-1986`),
and Panfrost's folded store takes `SAMPLE_0` only for Z/S (`pan_fb.c:178`).

**The destination.** The `fbo.msaa` blit of (d3)(b) lands in a second FBO
whose depth/stencil renderbuffer was never drawn. The GL core must clear an
undrawn destination's depth/stencil before it asks `ds_write` whether the
plane can be written (**Option B**, `gl-ds-dst-clear`, `src/gl/blit.rs`). No
new `YakoglBackend` field results, so none of the `YakoglBackend {` literals
(264 at the triage) changes. The cost is one clear of a plane that the blit
overwrites next; the gain is that the probe sees a drawn destination on every
back end.

**Per back end.**

| back end | today | the item |
|---|---|---|
| GC7000UL | `ds_write` and `stencil_resolve` are `None`; no D24S8 reader for a 4x surface | `gc-ds-read`: read sample 0 from the scale-2 surface, the top-left word of the 2x2 block (**unverified on a board**), through its own D24S8 reader (depth in bits 31..8, stencil in 7..0). `gc-ds-write`: add `ds_write` so a depth/stencil blit has a destination. `gc-ds-scale-convert`: move a plane between the 1x and the 4x surface instead of refusing |
| Mali | `frame.rs:2149-2154` writes Z/S back with AVERAGE; `ds_write` and `stencil_resolve` are `None` | `mali-zs-sample0`: write Z/S back with `MSAA SINGLE` (sample 0), colour stays AVERAGE. `mali-ds-write`: add `stencil_resolve` and `ds_write` over the 1x `ZsBuf`. Depth samples do **not** survive across frames (the 4x Z/S is not stored); a resolve sees only the frame that drew |
| PowerVR | `depth_resolve` and `ds_write` exist; a never-drawn single-sample destination makes the `ds_write` probe answer 1 and the blit gives `GL_INVALID_OPERATION` | `pvr-ds-undrawn`: after `gl-ds-dst-clear`, check whether the case still needs a change; fix it only if it does |
| V3D | `v3d_depth_resolve` / `v3d_stencil_resolve` read sample 0 of a 4x D24S8 on the CPU ((f1) point 3) | none in this design |

**Order.** `gl-ds-dst-clear` (D0), then `pvr-ds-undrawn`; the GC chain
`gc-ds-read`, `gc-ds-write`, `gc-ds-scale-convert`; the Mali chain
`mali-zs-sample0`, then `mali-ds-write` (waits on `mali-msaa-mrt`, both edit
`src/mali/backend.rs`).

**Rows it moves, per back end.** Up to 12 `fbo.msaa` depth/stencil cases (6
formats, 2 and 4 samples); 6 of the 8 `fbo.invalidate.*unbind_blit_msaa_*`
rows (the depth, depth_stencil and stencil ones); the 1x
`fbo.blit.depth_stencil` shapes, which the missing `ds_write` also refuses.
`multisample.fbo_max_samples.{depth,stencil}` are **not** moved: they read
colour only (d3).

**Open board checks.** (1) The GC7000UL's sample-0 position in the scale-2
surface, on the Armadillo-X2 (it replaces the i.MX8MP, same SoC and GPU; the
record must say it was measured on the X2). (2) Mali `ZS SINGLE` on the
NanoPC-T6. Until then both cells of (f3) and (f4) stay **board only**.

## (h) HOST-ONLY cause table of the `msaa-fbo` reruns (triage on `ec4237fc`)

**HOST-ONLY: every read-back is black on the host, so no Pass/Fail change in
a case that compares pixels is a render verdict.** Not a board result. This table says *why* the cases fail
in the rerun with `msaa-fbo`; the counts of (d2) are the rerun's.

| group | vivante and powervr (Pass / Fail / NotSupported) | v3d, before `v3d-msaa-fbo` |
|---|---|---|
| `fbo.msaa.` (70) | 0 / 39 / 31 | 0 / 38 / 32 |
| `multisample.fbo_max_samples.` (16) | 9 / 7 / 0 | 9 / 7 / 0 |
| `rasterization.fbo.rbo_multisample_max.` (12) | 5 Pass, 5 Fail, 2 CompatibilityWarning | 5 / 7 (Fail) |

Causes of the `fbo.msaa` failures:

| cause | cases | owner |
|---|---:|---|
| colour case: only fails because the stand-in reads back black | 23 | none: a board shows the verdict |
| depth/stencil case: the depth/stencil resolve gap of (g) | 12 | `gl-ds-dst-clear`, the GC and Mali chains, `pvr-ds-undrawn` |
| `renderbuffer_resize.*`: the stand-in | 4 | none |
| allowed NotSupported: 8 samples, or `2_samples.rgba16f` | 19 or 20 | none |
| float formats: need `color-buffer-float` | 12 | the float RT rows |

The 19 or 20 depends on whether `4_samples.rgba16f` is counted with them;
the table sums are the triage's, not recounted here.

**The GC7000UL limit that hid 4x.** `msaa_fbo::unsupported` refused 4x unless
the width was a multiple of 16 and the height of 4 (the RS resolve size).
dEQP draws 119x131 and 40x40, so on vivante every dEQP size drew 1x and the
rows above measure that, not the 4x path. `gc-msaa-pad` removes the limit;
vivante counts move after it, and `deqp-rerun2` records them.

**What stays unmeasured.** `fbo_max_samples` Fail 7 and `rbo_multisample_max`
Fail 5 are counted by the same colour-count and coverage tests as (d3) and
read black here; they have no host cause beyond the stand-in. Only the
statuses NotSupported and the API errors (`Got GL_INVALID_OPERATION`) are
host facts.

## Host test coverage (HOST-ONLY)

State on the tip `8ebe4fc8e` (2026-12-03). The table is built from the
files `ls tests/ | grep msaa` lists, each file's header read. **Nothing in
this section was run on hardware**: every file is a host test (stand-in back
end for the GL core, the real back end over a mock OSAL and GPU model for the
four GPUs), and the host's "GPU" draws no real pixels. A cell names the
`tests/es3_*msaa*.rs` file that covers the behaviour on that back end, or `-`
if none does. A `-` is a gap in the host tests, not a result. Gate rows and
feature sets are in each file's header and `tools/check.sh`; whether a file
has a row is not stated here.

| behaviour | GL core | PowerVR | V3D | GC7000UL | Mali |
|---|---|---|---|---|---|
| sizes (dEQP 119x131, 40x40, tile edges) | `es3_msaa_gl_sizes.rs` | `es3_msaa_pvr_sizes.rs` | `es3_msaa_v3d_sizes.rs` | `es3_msaa_gc_pad.rs` | `es3_msaa_mali_sizes.rs` |
| formats | `es3_msaa_gl_formats.rs`, `es3_msaa_gl_iformat.rs`, `es3_msaa_gl_srgb.rs` | `es3_msaa_pvr_formats.rs` | `es3_msaa_v3d_formats.rs`, `es3_v3d_int_rg_msaa.rs`, `es3_rgb10a2_msaa_v3d.rs` | `es3_msaa_gc_formats.rs` | `es3_msaa_mali_formats.rs` |
| clear | `es3_msaa_gl_clear.rs` | `es3_msaa_pvr_clear.rs` | `es3_msaa_v3d_clear.rs` | `es3_msaa_gc_clear.rs` | `es3_msaa_mali_clear.rs` |
| depth/stencil | `es3_msaa_gl_ds.rs`, `es3_msaa_gl_ds_only.rs`, `es3_msaa_gl_ds_formats.rs` | `es3_msaa_ds_pvr_sizes.rs`, `es3_msaa_ds_resolve.rs` | `es3_msaa_ds_v3d_sizes.rs`, `es3_msaa_v3d_ds_resolve.rs` | `es3_msaa_ds_gc.rs`, `es3_msaa_ds_gc_sizes.rs`, `es3_msaa_gc_ds_resolve.rs` | `es3_msaa_mali_zs.rs`, `es3_msaa_mali_ds_resolve.rs` |
| invalidate | `es3_msaa_gl_invalidate.rs` | `es3_msaa_pvr_invalidate.rs` | `es3_msaa_v3d_invalidate.rs` | `es3_msaa_gc_invalidate.rs` | `es3_msaa_mali_invalidate.rs`, `es3_msaa_mali_invalidate_ds.rs` |
| life/deletion | `es3_msaa_gl_life.rs`, `es3_msaa_gl_restore.rs`, `es3_msaa_gl_shared.rs` | `es3_msaa_pvr_life.rs`, `es3_msaa_pvr_store_keys.rs` (sample store per target across kicks) | `es3_msaa_v3d_life.rs` | `es3_msaa_gc_life.rs` | `es3_msaa_mali_life.rs` |
| order (draw/resolve interleaving) | `es3_msaa_gl_order.rs`, `es3_msaa_gl_draws.rs` | `es3_msaa_pvr_order.rs` | `es3_msaa_v3d_order.rs` | `es3_msaa_gc_order.rs` | `es3_msaa_mali_order.rs` |
| window resolve | `es3_msaa_gl_window.rs` | `es3_msaa_pvr_window.rs` | `es3_msaa_v3d_window.rs` | `es3_msaa_gc_window.rs` | `es3_msaa_mali_window.rs` |
| target switching | `es3_msaa_gl_switch.rs` | `es3_msaa_pvr_switch.rs` | `es3_msaa_v3d_switch.rs` | `es3_msaa_gc_switch.rs` | `es3_msaa_mali_switch.rs` (was `-` and in review when the table was first written) |
| sample counts and capability | `es3_msaa_gl_deqp_rows.rs` (the dEQP `fbo_max_samples` / `rbo_multisample_max` setups), `es3_msaa_gl.rs`, `es3_msaa_gl_counts.rs`, `es3_msaa_gl_counts2.rs`, `es3_msaa_gl_counts8.rs`, `es3_msaa_gl_rbsamples.rs`, `es3_msaa_gl_query.rs`, `es3_msaa_gl_complete.rs`, `es3_msaa_gl_off.rs`, `es3_msaa_gl_es2ctx.rs`, `es3_msaa_gl_es31_absent.rs` | `es3_msaa_pvr.rs` | `es3_msaa_v3d.rs` | `es3_msaa_gc.rs` | `es3_msaa_mali.rs` |
| sub-rectangle resolve (equal source and destination rectangles over part of the surface) | - | `es3_msaa_pvr_region.rs` | `es3_msaa_v3d_region.rs` | `es3_msaa_gc_region.rs` | `es3_msaa_mali_region.rs` |
| mixed attachment size | `es3_msaa_gl_mixed_size.rs` | `es3_msaa_pvr_mixed_size.rs` | `es3_msaa_v3d_mixed_size.rs` | `es3_msaa_gc_mixed_size.rs` | `es3_msaa_mali_mixed_size.rs` |
| blit errors and rectangles | `es3_msaa_gl_blit_errors.rs`, `es3_msaa_gl_blitmask.rs`, `es3_msaa_gl_rect.rs`, `es3_msaa_read_errors.rs`, `es3_msaa_gl_copy.rs` | `es3_msaa_pvr_blit_errors.rs` | `es3_msaa_v3d_blit_errors.rs` | `es3_msaa_gc_blit_errors.rs` | `es3_msaa_mali_blit_errors.rs` |
| scissor and fragment state in a resolve | `es3_msaa_gl_scissor.rs`, `es3_msaa_gl_state.rs` | `es3_msaa_pvr_scissor.rs` | `es3_msaa_v3d_scissor.rs` | `es3_msaa_gc_scissor.rs` | `es3_msaa_mali_scissor.rs` |
| layers, levels, cube faces | `es3_msaa_gl_layer.rs`, `es3_msaa_gl_texdst.rs` | `es3_msaa_pvr_texdst.rs` | `es3_msaa_v3d_texdst.rs` | `es3_msaa_gc_texdst.rs` | `es3_msaa_mali_texdst.rs` |
| read buffer | `es3_msaa_gl_readbuf.rs` | `es3_msaa_pvr_readbuf.rs` | `es3_msaa_v3d_readbuf.rs` | `es3_msaa_gc_readbuf.rs` | `es3_msaa_mali_readbuf.rs` |
| several colour targets (extra row) | `es3_msaa_gl_mrt.rs` | `es3_msaa_pvr_mrt.rs`, `es3_mrt4_msaa_pvr.rs` | `es3_msaa_v3d_mrt.rs`, `es3_mrt4_msaa_v3d.rs` | `es3_msaa_gc_mrt.rs` | `es3_msaa_mali_mrt.rs` |
| sample mask, alpha to coverage (extra row) | `es3_msaa_gl_coverage.rs` | `es3_msaa_pvr_coverage.rs` | `es3_msaa_v3d_coverage.rs` | `es3_msaa_gc_coverage.rs` | `es3_msaa_mali_coverage.rs` |
| packing fallback (extra row) | - | `es3_rgb10a2_packmsaa_fallback.rs` (PowerVR and GC7000UL builds) | - | `es3_rgb10a2_packmsaa_fallback.rs` | - |

Notes:

- GL core means the stand-in back end of `tests/es3_msaa_gl.rs` (`max_samples`
  4, 2 or 8; 0 in `es3_msaa_gl_off.rs`); the per-GPU files drive the real
  back end through the GL API with the `msaa-fbo` feature (the V3D ones with
  the job builder stood in for).
- The per-GPU "sample counts and capability" files are the first pins of
  each back end: `max_samples` gated on `msaa-fbo`, refusals, basic storage.
- `es3_msaa_ds_gc.rs` (GC7000UL) tests `ds_cache::resolve_plane`;
  `es3_msaa_ds_resolve.rs` is the PowerVR 12-case `fbo.msaa` depth/stencil
  trace; `es3_msaa_gc_pad.rs` is the GC7000UL size file.
- The four `es3_msaa_*_region.rs` files resolve part of a 4x FBO into a 1x
  FBO with equal source and destination rectangles (inner, edge-touching,
  odd-sized, two regions in turn). Inside the rectangle they check the
  resolved colour, outside it the destination's earlier contents. The "GPU"
  is a stand-in or model that paints memory or colours by draw, so none of
  them checks a real 4x average or the GPU's own rectangle handling
  (HOST-ONLY, BOARD-UNVERIFIED).
- The per-GPU files for scissor, mixed attachment sizes, texture
  destinations (levels, layers, cube faces), sample mask and alpha to
  coverage, and blit errors are on the tip for all four GPUs, plus the Mali
  several-colour-target file. They are HOST-ONLY: the GPU model paints no
  real 4x average, so they check which pixels are written, the kicks and
  descriptors the back end emits, and that a refused resolve submits
  nothing. None exists for GL-core-only rules beyond the GL files. The coverage files cannot see the shader's coverage computation
  or sample-level masks (HOST-ONLY, BOARD-UNVERIFIED).
- The four `es3_msaa_*_readbuf.rs` files draw into a 4x FBO of two colour
  attachments and check that `glReadBuffer` picks which one a resolve blit
  copies (attachment 1, back to 0, `GL_NONE` copies nothing and raises no
  error). Only `es3_msaa_v3d_readbuf.rs` has an `#[ignore]` (1): the V3D
  refuses draw buffers {NONE, COLOR_ATTACHMENT1} at 4x ("4x multisampling
  with no colour target"), owner src/v3d (plan #330). The PowerVR file pins
  the same refusal by name (`clear_of_attachment_1_is_refused_by_name`) with
  no `#[ignore]`; the GC7000UL file pins that the back end keeps no samples
  when more than one colour target is enabled (`msaa_fbo::unsupported`,
  `both_draw_buffers_enabled_keeps_no_samples_today`) and has no `#[ignore]`;
  the Mali file has none (it draws two 4x targets).
- The three `es3_msaa_{gc,v3d,mali}_ds_resolve.rs` files blit depth, stencil
  or both from a 4x FBO to a 1x one and read the destination planes. GC7000UL
  and Mali have no `#[ignore]` (sample 0 per pixel). Neither has the V3D
  file since the CPU read of sample 0 ((f1) point 3) made its
  `expected_case` tests pass; the `today_case` tests that pinned the
  destination staying at its clear were removed with it.
- `es3_msaa_gl_deqp_rows.rs` mirrors the GL-core calls of
  `multisample.fbo_max_samples` and `rasterization.fbo.rbo_multisample_max`
  on the stand-in with `max_samples` 4 and 8 (query, renderbuffers at that
  count, completeness, the draw's stored count, an error-free resolve); no
  `#[ignore]`, and it checks no pixel.
- `es3_msaa_pvr_store_keys.rs` (6 tests, no `#[ignore]`) checks that draws
  alternating between several 4x FBOs keep each one's samples, that a target
  beyond the stores takes the least recently stored one's, and that a kick
  without a target's samples drops only that target's store. It reads the
  texture descriptors the kick programs, not pixels.

### `#[ignore]`d tests that pin known defects

Reason strings are the files' own. They are the expected result of a defect
or a not-built part; they run with `--ignored` and fail today. Some reasons
were written before later items merged (for example the `es3_mrt4_msaa_*`
ones say `max_samples` 0 on the stand-in); the file, not this table, is the
authority. No `#[ignore]` is in `es3_msaa_gc_invalidate.rs`,
`es3_msaa_mali_invalidate.rs`, `es3_msaa_mali_invalidate_ds.rs`,
`es3_msaa_pvr_clear.rs` or `es3_msaa_v3d_invalidate.rs`.

| file | test | reason |
|---|---|---|
| `es3_mrt4_msaa_pvr.rs` | `max_samples_is_four` | the stand-in's max_samples is 0 (GL_MAX_SAMPLES 1); the real PowerVR's 4 under msaa-fbo is pinned by tests/pvr_msaa_rb.rs and tests/es3_msaa_pvr.rs, but it refuses a 4x frame of several colour attachments (src/pvr/backend.rs, not built), so this file's 4x four-target class has no back end yet |
| `es3_mrt4_msaa_pvr.rs` | `a_four_output_4x_draw_has_four_targets_and_samples_four` | the stand-in's max_samples is 0, so glRenderbufferStorageMultisample(4) is GL_INVALID_OPERATION; the real PowerVR (max_samples 4 under msaa-fbo) refuses a draw into several 4x colour attachments by name (tests/pvr_msaa_rb.rs two_colour_attachments_at_four_samples_are_refused): four targets at 4x need a sample store per render target (docs/notes/es3-msaa-renderbuffers.md (c1)), not built |
| `es3_mrt4_msaa_pvr.rs` | `a_clear_of_four_4x_attachments_has_four_targets_and_samples_four` | the stand-in's max_samples is 0 (no 4x storage); the real PowerVR under msaa-fbo builds no 4x frame of several colour attachments (src/pvr/backend.rs, not built) |
| `es3_mrt4_msaa_pvr.rs` | `each_attachment_resolves_by_blit` | PowerVR: a PBE downscale store and a sample store per render target, not built (the real back end refuses several 4x colour attachments even under msaa-fbo); the stand-in has max_samples 0 and fills no pixels, so run it against the PowerVR's own host path once that is built |
| `es3_mrt4_msaa_v3d.rs` | `max_samples_is_four` | owner src/gl/msaa.rs:29 (backend_max_samples is 0 on every back end), docs/notes/v3d-msaa-es3.md (4): GL_MAX_SAMPLES stays 1, V3D answers 4 |
| `es3_mrt4_msaa_v3d.rs` | `four_rgba8_4x_storage_and_complete` | owner src/gl/framebuffer.rs:3505 (msaa::stored_samples refuses 4 samples while backend_max_samples is 0): a 4x renderbuffer is GL_INVALID_OPERATION, no FBO is 4x |
| `es3_mrt4_msaa_v3d.rs` | `four_rgba8_4x_draw_and_resolve_each_attachment` | owner src/gl/framebuffer.rs:3505 (4x storage refused) then src/v3d/backend.rs:6319 ('4x multisampling of several colour attachments'): four 4x targets neither store nor draw |
| `es3_mrt4_msaa_v3d.rs` | `four_target_4x_draw_is_not_refused_by_draw_call` | owner src/v3d/backend.rs:6319: draw_call refuses a 4x draw with more than one colour target; the job builder (driver/src/v3d/v3d_job.c) keeps one RT's samples |
| `es3_msaa_gc_formats.rs` | `srgb_red_reads_back_as_red` | GL core reads an sRGB renderbuffer as R,G,B,A while the GC PE and RS store A8R8G8B8 (gl/blit.rs renderbuffer arm: bgra only for GLES_SURF_RGBA8888); red reads blue |
| `es3_msaa_gc_mrt.rs` | `two_4x_targets_have_their_own_slots_and_resolve_their_own_colour` | src/vivante/msaa_fbo.rs `unsupported`: a draw with more than one colour target is drawn single-sampled (the 8-RT bank is drawn in place, never through a scratch): no slot per target, no 4x draw, no resolve of a kept scratch |
| `es3_msaa_gc_mrt.rs` | `the_most_4x_targets_have_their_own_slots_and_resolve_their_own_colour` | src/vivante/msaa_fbo.rs `unsupported`: a draw with more than one colour target is drawn single-sampled (the 8-RT bank is drawn in place, never through a scratch): no slot per target, no 4x draw, no resolve of a kept scratch |
| `es3_msaa_gc_region.rs` | `the_resolve_window_is_the_rectangle` | defect: the RS resolve covers the whole 4x surface for every rectangle blit; only the GL core copy is clipped |
| `es3_msaa_gl_counts.rs` | `list_is_led_by_the_maximum_and_storage_keeps_the_request` | owner: GL core (src/gl/msaa.rs), the sample list and the stored count are 1 below max_samples 4 |
| `es3_msaa_gl_counts2.rs` | `internalformat_samples_lists_two` | owner: GL core (src/gl), GL_SAMPLES lists 1 when max_samples is below 4 |
| `es3_msaa_gl_counts2.rs` | `storage_keeps_at_least_the_request` | owner: GL core (src/gl), glRenderbufferStorageMultisample stores 1 for a request of 2 when max_samples is below 4 |
| `es3_msaa_gl_counts2.rs` | `two_colour_with_two_depth_keeps_two` | owner: GL core (src/gl), a request of 2 stores 1 when max_samples is below 4 |
| `es3_msaa_gl_counts2.rs` | `draw_into_two_is_two_samples` | owner: GL core (src/gl), the FBO keeps 1 sample where 2 were asked, so GlesDraw.samples is 1 |
| `es3_msaa_gl_counts2.rs` | `resolve_blit_from_two_copies_the_resolved_colour` | owner: GL core (src/gl), the source keeps 1 sample, so the back end never sees a multisample draw to resolve |
| `es3_msaa_gl_mixed_size.rs` | `draw_extent_is_the_smallest_attachment` | GL core, src/gl/framebuffer.rs: the draw extent is colour 0's size, not the smallest attachment |
| `es3_msaa_gl_mixed_size.rs` | `draw_extent_with_a_smaller_depth_is_the_depth_size` | GL core, src/gl/framebuffer.rs: the draw extent ignores a smaller depth attachment |
| `es3_msaa_gl_mixed_size.rs` | `full_resolve_stays_inside_the_smallest_extent` | GL core, src/gl/blit.rs: the resolve clips to colour 0's size, not the smallest attachment |
| `es3_msaa_gl_query.rs` | `renderbuffer_and_attachment_sizes_agree_for_rgb565` | RGB565 renderbuffer sizes are 8/8/8/8, the attachment query's 5/6/5/0: src/gl/framebuffer.rs glGetRenderbufferParameteriv, is_color_format => 8 |
| `es3_msaa_gl_shared.rs` | `detach_from_a_with_clear_pending` | src/gl/draw.rs: a pending clear of a framebuffer made incomplete by a detach raises GL_INVALID_FRAMEBUFFER_OPERATION at the next blit |
| `es3_msaa_gl_srgb.rs` | `rgb10_a2_texture_destination` | build-dependent: an RGB10_A2 texture stores as RGBA8 on the non-v3d back ends (docs/notes/es3-msaa-renderbuffers.md (d)), so the resolve compares the stored format; allowed only in a gpu-v3d build |
| `es3_msaa_mali_formats.rs` | `srgb8_alpha8_4x_resolves` | the Mali draws no SRGB8_ALPHA8 target: GL_INVALID_OPERATION at the clear and the draw |
| `es3_msaa_mali_mixed_size.rs` | `colour_64x64_with_smaller_depth_40x40` | the Mali refuses a depth/stencil attachment smaller than the colour target by name (-ENOTSUP, GL_INVALID_OPERATION at the draw); ES 3.0 4.4.4 calls the framebuffer complete and the draw must render the intersection |
| `es3_msaa_mali_mixed_size.rs` | `colour_64x64_with_smaller_depth_stencil_40x24` | the Mali refuses a depth/stencil attachment smaller than the colour target by name (-ENOTSUP, GL_INVALID_OPERATION at the draw); ES 3.0 4.4.4 calls the framebuffer complete and the draw must render the intersection |
| `es3_msaa_mali_mixed_size.rs` | `colour_and_depth_each_smaller_in_one_dimension` | the Mali refuses a depth/stencil attachment smaller than the colour target by name (-ENOTSUP, GL_INVALID_OPERATION at the draw); ES 3.0 4.4.4 calls the framebuffer complete and the draw must render the intersection |
| `es3_msaa_mali_mixed_size.rs` | `resolve_rectangle_is_clipped_to_the_intersection` | the Mali refuses a depth/stencil attachment smaller than the colour target by name (-ENOTSUP, GL_INVALID_OPERATION at the draw); ES 3.0 4.4.4 calls the framebuffer complete and the draw must render the intersection |
| `es3_msaa_mali_mixed_size.rs` | `two_colours_of_different_sizes` | the Mali refuses several colour targets of different sizes by name (-ENOTSUP, GL_INVALID_OPERATION at the draw); the draw must render the intersection |
| `es3_msaa_mali_mixed_size.rs` | `two_colours_of_different_sizes_small_first` | the Mali refuses several colour targets of different sizes by name (-ENOTSUP, GL_INVALID_OPERATION at the draw); the draw must render the intersection |
| `es3_msaa_pvr.rs` | `no_stale_samples_after_a_same_size_respecification` | note (b)5-6 + (c1): needs the GL core's draw identity GlesDraw::target_id/target_gen (item v3d-msaa-fbo, not on the tip), then the PowerVR's MsStore re-keyed by (target_id, target_gen) through src/core/msaa_store.rs; today it is keyed by target_gpu/w/h/format |
| `es3_msaa_pvr_mixed_size.rs` | `the_kick_is_the_intersection_when_the_depth_is_smaller` | PowerVR kicks the colour size (64x64), not the intersection (32x48) of a 4x FBO with a smaller depth |
| `es3_msaa_pvr_mrt.rs` | `two_4x_targets_resolve_each_to_its_own_image` | src/pvr (plan #325): several colour attachments of a 4x framebuffer are refused (ENOTSUP) |
| `es3_msaa_pvr_mrt.rs` | `four_4x_targets_resolve_each_to_their_own_image` | src/pvr (plan #325): several colour attachments of a 4x framebuffer are refused (ENOTSUP) |
| `es3_msaa_v3d_coverage.rs` | `alpha_to_coverage_on_a_4x_fbo_is_drawn` | V3D defect: alpha-to-coverage on a 4x target is refused (-ENOTSUP, src/v3d/state.rs unsupported); issue draft in the item report |
| `es3_msaa_v3d_ds_resolve.rs` | `d24s8_depth_only::expected_case` | owner src/v3d (plan #330): no sample-0 store of the 4x depth/stencil for v3d_depth_resolve/v3d_stencil_resolve (note (f1) point 3) |
| `es3_msaa_v3d_ds_resolve.rs` | `d24s8_stencil_only::expected_case` | owner src/v3d (plan #330): no sample-0 store of the 4x depth/stencil for v3d_depth_resolve/v3d_stencil_resolve (note (f1) point 3) |
| `es3_msaa_v3d_ds_resolve.rs` | `d24s8_both::expected_case` | owner src/v3d (plan #330): no sample-0 store of the 4x depth/stencil for v3d_depth_resolve/v3d_stencil_resolve (note (f1) point 3) |
| `es3_msaa_v3d_ds_resolve.rs` | `d16_depth::expected_case` | owner src/v3d (plan #330): no sample-0 store of the 4x depth/stencil for v3d_depth_resolve/v3d_stencil_resolve (note (f1) point 3) |
| `es3_msaa_v3d_ds_resolve.rs` | `d32f_depth::expected_case` | owner src/v3d (plan #330): no sample-0 store of the 4x depth/stencil for v3d_depth_resolve/v3d_stencil_resolve (note (f1) point 3) |
| `es3_msaa_v3d_formats.rs` | `resolved_clear_colour_per_format` | V3D (src/v3d, driver/src/v3d/v3d_job.c): the host job builder draws no pixels; board-only (BOARD-UNVERIFIED, no Pi 4 run) |
| `es3_msaa_v3d_mixed_size.rs` | `frame_is_limited_by_a_smaller_depth_stencil` | V3D defect: the 4x job frame ignores a smaller depth/stencil attachment (ds_w/h), so the frame is the colour size instead of the intersection; docs/notes/v3d-mrt-sizes.md (e) 4, src/v3d owner |
| `es3_msaa_v3d_mixed_size.rs` | `resolve_is_limited_by_a_smaller_depth_stencil` | V3D defect: the 4x job frame ignores a smaller depth/stencil attachment (ds_w/h), so the frame is the colour size instead of the intersection; docs/notes/v3d-mrt-sizes.md (e) 4, src/v3d owner |

## (e) Open points and the RC8 row draft

1. **Size cap.** (b)3 sets `width * height > 2048 * 2048` as
   `GL_OUT_OF_MEMORY` at `glRenderbufferStorageMultisample`. The back ends
   allocate samples lazily at the first draw: when that fails the back end
   falls back to "samples not kept" (V3D `ms_buf` returns `None`, Mali
   `sample_store` returns `None`, PowerVR `ms_store_ready` false): correct as long
   as no job loads from the missing samples; the first job after a loss is
   the lossy start of the contract. A per-format or per-attachment-count cap
   (four 64-bpp RTs at 2048x2048 are 512 MiB) is the GL core's later decision.
2. **Slots.** How many 4x attachments a back end keeps live: the V3D 6 or more,
   the PowerVR, GC7000UL and Mali at least 2. dEQP draws one 4x FBO at a time;
   glmark2 and Qt use none. Revisit when a client uses several.
3. **GC7000UL `msaa-fbo` turns on the 4x window config** (the knob's other
   job): acceptable for an opt-in board build; or split a second feature.
4. **GC7000UL start of a job without a whole clear** (upscaling `rb.mem` into
   the scratch: draw or refuse) and **sizes the RS cannot resolve** (draw
   single-sampled vs. refuse vs. pad): decided by the item with a host test
   of the command stream; neither is a board fact. The mocks do not execute a
   kick: the GC7000UL host test pins register words, not pixels.
5. **Several colour attachments at 4x** are the V3D's only. The other three
   refuse by name. ES 3.0 allows them; dEQP's `fbo.msaa` does not need them.
6. **Depth/stencil resolve sample**: sample 0 for the CPU copy; the V3D, PowerVR
   and GC7000UL item pins which sample the hardware plane holds, the
   Mali's depth samples are not kept across frames.
7. **sRGB and RGB10_A2 resolve averaging**: the order of averaging and gamma is the PowerVR's PBE and the V3D's TLB
   (linear halves in the tile buffer); dEQP tolerance decides, unmeasured.
8. **Unmeasured on a board:** the PowerVR's unresolved-store `smpcnt` layout
   across kicks (#1289), the Mali's `AVERAGE`/`LAYERED` for an FBO target, the
   GC7000UL's every 4x dEQP row, the V3D's several-RT 4x. All stay behind the feature.
9. **Ordering across plans.** `src/gl/framebuffer.rs` and `src/gl/draw.rs` have
   other plans' items (#325, #335); `src/core/backend.rs` is #335's and #328's; the
   four `msaa-fbo` items wait for the back-end owners named in (c).

### RC8 row draft for `docs/es3-cts-failures.md`

(That file is held by plan #330 until its `inventory-rc8` item; this is the text
that replaces the last sentence of the RC8 section, "Multisample
renderbuffers: `fbo.msaa` 34, ... no item yet.")

> Multisample renderbuffers (`docs/notes/es3-msaa-renderbuffers.md`): `fbo.msaa`
> 34 (2 and 4 samples), `fbo.completeness.samples` 7, `fbo.invalidate.*_msaa_*`
> 8, `multisample.fbo_max_samples` 4 (and `fbo_4_samples` 16, NotSupported),
> `rasterization.fbo.rbo_multisample_max` 2 (and `_4` 12, NotSupported),
> `state_query.integers.max_samples_*` 2, `negative_api.buffer.blit_framebuffer_multisample`
> 1: about 83 rows move, the 8-sample, default-framebuffer and float
> (R11F/32F) rows stay. The cause is the GL core: `GL_MAX_SAMPLES` is 1 and a
> multisample renderbuffer is single-sampled storage. Fix, behind
> `YakoglBackend::max_samples` (0 by default) and the cargo feature
> `msaa-fbo` (off, board images unchanged): the GL core keeps 4 samples per
> renderbuffer and resolves in `glBlitFramebuffer` (`tests/es3_msaa_gl.rs`),
> each back end draws and resolves a 4x FBO and leaves the resolved image in
> the renderbuffer's storage (PowerVR, V3D, GC7000UL, Mali: host-tested,
> status per back end in Status below); board runs follow the three board sessions. Item
> plan #339.

### Status

State on the tip `8ebe4fc8e` (2026-12-03), shas from `git log`. Done: the GL
core, all four back ends behind `msaa-fbo`, the host tests (the coverage
section above) and three HOST-ONLY dEQP reruns ((d2), (d4), (d5)). **No board
run yet, and nothing here has been verified on a board.** Every back-end result
is a host test or a HOST-ONLY dEQP rerun: the host OSAL keeps the command
stream and reads back black, so no pixel verdict exists yet. The four board
checks are issue drafts and `gl_test` case 223 `msaarbo` (`080b6f9ee`, built,
not run).

**GL core (all back ends).** Landed: the `max_samples` field, 0 on every back
end (`8eb22b622`); `GL_MAX_SAMPLES` and the internalformat sample queries
through `src/gl/msaa.rs` (`2830b218`, `f3ed1fea`); real renderbuffer counts,
`GL_FRAMEBUFFER_INCOMPLETE_MULTISAMPLE` and the draw sample count behind
`max_samples` (`5e2a9ad5f`); counts follow `max_samples` above 4
(`8bda159c4`); the CPU reference resolve (`45b449241`), the rectangle resolve
(`c1288b0c0`), the multisample resolve blit (`2b367d468`), its ES 3.0 errors
(`2a28f9928`), RGB8/RGBA4 destinations and the sRGB rule (`fbab5ac5e`); an
undrawn depth/stencil destination cleared first (`c04d3fdef`); the shared
sample store (`d560e7495`); the stand-in test files `tests/es3_msaa_gl*.rs`.
Also landed: the 4x FBO size and resolve clip of a framebuffer whose
attachments differ in size (`5de1f2168`); the SRGB8_ALPHA8 red/blue swap on
BGRA render targets (`1a3d6a910`); the tests of target identity for a
renderbuffer deleted, respecified and re-attached (`0b9d63dda`, `e688d561c`,
`e12269125`). Sample counts for a back end whose `max_samples` is below 4
are not planned: that work was closed by a person, and counts below 4 keep
today's behaviour (the `es3_msaa_gl_counts*.rs` ignored tests pin it). What
is left in the GL core is the known defects pinned by `#[ignore]`d tests
(table above).

| part | PowerVR | V3D | GC7000UL | Mali |
|---|---|---|---|---|
| `max_samples` 4 under `msaa-fbo` | landed `5cb8731df` (feature split; 4x renderbuffers `d5231f8aa`) | landed `7f72cb46b` (also ES 2 refuses `glRenderbufferStorageMultisample`) | landed `f4959d173` | landed `6a5a1c132` |
| 4x draw | landed `5cb8731df`; 4x SPM load shaders `b35f8f5cd` | landed `7f72cb46b` on the job builder `4bcb55c3f`; several colour targets (`es3_msaa_v3d_mrt.rs`) | landed `f4959d173`; reload on redraw | landed `6a5a1c132`, one colour target; several colour targets at 4x `585fae5f0` |
| colour resolve | landed `5cb8731df` | landed `7f72cb46b` | landed `f4959d173` (RS resolve at job end) | landed `6a5a1c132` (AVERAGE) |
| depth/stencil resolve | landed: `006e44a35`, `976310792`; the never-drawn destination needed no code change | `582b201c4` ds_write/stencil_resolve landed; **open**: no sample-0 store of a 4x depth/stencil target (found by `v3d-msaa-ds-size-tests`, src/v3d belongs to plan #330) | read of sample 0 `20d1abf78`, `ds_write` `64117b9d3`, a plane between 1x and 4x surfaces `5ebda6168`, depth writes and parked clears at scale 2 `e9c82bcb5` | Z/S write-back keeps sample 0 `00b3776d8`; `stencil_resolve` and `ds_write`, blit refusal pins flipped `e95dff970` |
| size padding | 119x131 and 40x40 pinned by `es3_msaa_pvr_sizes.rs` (`9e129629a`) | pinned by `es3_msaa_v3d_sizes.rs` | landed `4b1326495` (any size, resolved over the padded rectangle); `es3_msaa_gc_pad.rs` `cb4150afb` | pinned by `es3_msaa_mali_sizes.rs` (`309a5270c`) |
| target keying on `GlesDraw` `target_id`/`target_gen` | via the GL core's draw identity | landed `7f72cb46b` | landed `d5b23257c` | landed `6e0753f43` (slot freed in `mali_attachment_gone`) |

**Open on every back end.**

- Host dEQP: reruns (d2), (d4) and (d5) are HOST-ONLY. (d5), at `45cc999e7`,
  is unchanged from (d4); on v3d the only meaningful Fail is the 4
  alpha-to-coverage cases. (h)'s v3d column is superseded by (d2). A new
  rerun follows only a change that moves a count.
- V3D alpha-to-coverage draw refusal (`es3_msaa_v3d_coverage.rs`, ignored):
  work for plan #330; with `msaa-fbo` the V3D fails 4 `fbo_max_samples` rows
  and probably the same 4 of `fbo_4_samples`. It belongs in the RC8 row.
- Gate rows: landed. Each `tests/es3_msaa_*.rs` file declares its own row in
  its `//! gate: test ...` header, so `tools/check.sh` and the `check.rows`
  files hold no per-file msaa rows. `grep -L '^//! gate:' tests/es3_msaa_*.rs`
  lists a file without a row. The `gl_test` image rows build with
  `MSAA_FBO=1` (`tools/cts/common-images.sh`), which adds
  `-DEXTRA_CONF_FILE=msaa-fbo.conf` (`YAKOGL_MSAA_FBO` in `zephyr/Kconfig`)
  to every `gl_test` row; unset, the commands are as without the switch.
- Board runs of the three multisample groups: AM62P (#313), Pi 4 (#320) and
  i.MX8MP (#316; this run happens on the Armadillo-X2, same SoC and GPU, and
  its record must say it was measured on the X2). The capability is 0 in a
  default build on every back end; turning it on in a board image waits for
  those runs and the board issue drafts. The RC8 row of
  `docs/es3-cts-failures.md` and the `max_samples` text of
  `docs/es3/backend-caps.md` stay drafts until plan #330 releases those
  files.
- The known defects pinned by `#[ignore]`d tests (table above).
