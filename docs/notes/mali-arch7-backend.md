<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali back end: carrying arch 7 (Bifrost, job manager) beside arch 10

How `src/mali`, written for the Mali-G610 (Valhall, arch 10, CSF), is split so that the Mali-G31 (Bifrost, arch 7, job manager; the Orange Pi Zero 2W, issue #31625) gets its own frame builder and submission without a second copy of the back end: which parts of `src/mali` are arch-independent, which have the same role with another descriptor, and which are CSF-only; where the boundary sits (`src/mali/draw.rs`, the draw as GL state, and a frame-builder interface of the operations the back end calls); how the kernel interface and the shader selection follow; and the stages, each of which lands green on its own with the G610's tests unchanged.

Item 8 of `docs/notes/pre-study-orange-pi-zero-2w.md` (section 7). Mesa citations are Mesa 26.2.1 (the release tarball, sha256 `c47e81bd...4442`; MIT): `G/` is `src/gallium/drivers/panfrost/`, `L/` is `src/panfrost/lib/`, `X/` is `src/panfrost/genxml/`. `repo:` paths are this tree; line numbers of `src/mali/frame.rs` are those after stage 1 (section 7).

## 1. The map of `src/mali`

Three classes, as in the pre-study's section 4.4: **(a)** arch-independent, **(b)** the same role with an arch's own descriptor, **(c)** CSF-only, needing a job-manager counterpart.

| Part | Class | Evidence |
| --- | --- | --- |
| `arena.rs` (bump arenas over CPU mapping and GPU VA pairs) | a | names no descriptor; every block is at the address the OSAL gave, so kernel-chosen addresses (panfrost) need nothing new |
| `draw.rs` (stage 1): target, target format, viewport, attributes, depth/stencil state, topology, cull, sampled textures, indices, push words, sysvals, uniform rows, TLS sizing, the draw | a | GL state as gallium keeps it; it imports from `genxml::shared` only (`Func`, `StencilOp`, `WrapMode`, `MipmapMode`, `SamplePattern`, which v7.xml and v10.xml state identically, section 2), so the compiler keeps an arch's type off the boundary (stage 2) |
| `blend.rs` (GL blend state, the fixed-function test, the constant) | a | names only shared enums (`BlendFunction`, `BlendOperand*`, `Func`, `Channel`); `can_fixed_function` is Mesa's `pan_blend_can_fixed_function` (L/pan_blend.c), the same rule on both arches except float formats (below) |
| `model.rs` | b | the arch-10 rows of `pan_model.c:88-100`; the G31 is `pan_model.c:79`; the tile budget is half the tile buffer on both (`L/pan_props.h:47-72`, `arch > 4 && arch != 6`) |
| `backend.rs`, GL-state translation (`surface_format` :1842, `blending` :1857, `cull` :1899, `topology` :1909, `depth_stencil_state` :1949, `sampled` :2833) | a | produce `draw.rs` types from the GL core's draw; no descriptor |
| `backend.rs`, the state machine (slots and fences, open frame and target key, Z/S planes and their retention, the sample store, refusals, queries, texture readiness and copies) | a | calls the builder at 13 sites: `frame::build_context` :1425, `tiler_max_levels` :1430, `user_regs` :1368, `queue_init` :1439, `begin_frame_slots` :3545, `begin_frame_depth_only` :3543, `add_draw` :2226, `add_draw_to_targets` :2224, `upload_program_cached` :2150/2154, `end_frame` :3710, `resolve_frame` :3714/3721, `alloc_thread_storage` :4011, `tls_total_bytes` :3997 |
| `backend.rs`, `texel_format` :2287 (the texture format word) | b | the word is `MALI_PACK_FMT` on both, the same shape for arch 7 and 10 (`L/pan_format.h:312-314`, the `#else` of `PAN_ARCH <= 6`); the `Format` enum differs in two ASTC values and AFBC/AFRC; the plane's clump format is v10 only |
| `backend.rs`, bring-up and submit (`bring_up` :1356, `submit` :1271, `REGIONS` :429 with its `cs` region) | c | `user_regs`, the `HEAP_SET` init stream and one stream a kick are panthor's; JM: no init stream, two job chains a frame (`G/pan_jm.c:190-230`) |
| `program.rs` (Valhall record to `ShaderMeta`) | b | `ShaderMeta` mixes the arch-free (sysvals, push words, UBO rows, varyings, outputs, `writes_*`) with Valhall registers (`r48_r63` preload, `ShaderStage`, the IDVS secondary's allocation); Mesa's `pan_shader_info` keeps them apart (`bifrost`/`valhall` unions) |
| `frame.rs`: tile size, colour buffer allocation, hierarchy mask, bin budget, clear colours (`tile_size_of` :1637, `clear_colour` :1554, `bins_pointer_size` :3713) | a/b | the arithmetic is `L/pan_desc.c` shared code (`pan_select_tile_size` :607, `pan_select_tiler_hierarchy_mask` :1746); the G31's largest effective tile is 16x16, not 32x32 (`L/pan_props.h:84-93`) |
| `frame.rs`: FBD, render targets, ZS/CRC extension, local storage, samplers, textures (`end_frame` :1929, `texture_descriptors` :3031, the `impl` blocks on draw types) | b | one emitter in Mesa with per-arch field positions (`L/pan_desc.c:1369-1514`, v7's `pan_emit_fbd`); the v7 structs of the same name have other fields (section 2) |
| `frame.rs`: the draw (`emit_draw` :3074), resource tables, shader program descriptors, the preload DCDs (`preload_dcds` :2434, `colour_preload_dcd` :2717, `zs_preload_dcd` :2819), the tiler context (`tiler_context` :3761) | c | v10 DCD, SRT/FAU registers of `RUN_IDVS`; JM: a Renderer State and a Blend per target (`G/pan_cmdstream.c:620-706`), attribute and varying records (`:2289-2936`), an IDVS or vertex+tiler job (`G/pan_jm.c:769-1027`), the pre-frame draw as a tiler job with `SHADER_MODE_ALWAYS` on the G31 (`G/pan_fb_preload.c:1194-1199`), the 192-byte Bifrost tiler context (`G/pan_jm.c:411-460`) |
| `cs.rs`, `genxml/v10.rs`, `v10_cases.rs` | c | CSF instructions and v10 packers; the v7 packers are `genxml/v7.rs` (branch `work/zero2w-genxml-v7`, PR #32580 and its v7 follow-up) |
| `hooks.rs`, `trace.rs` | a | the GL core's questions; the trace decoder reads v10 buffers but is test-only |
| `src/core/osal/mali.rs` (`OsalMaliGpu`, `OsalMaliHeap`, `OsalMaliKick`) | b/c | the GPU and thread queries carry over; the heap and the kick are panthor's (section 4) |
| the frame and back-end tests (`src/mali/frame_*_tests.rs`, `backend_tests.rs`) | c | they assert v10 bytes against board dumps and shim traces; they are the G610's guarantee (section 6) |

Mesa's own split is the same: `G/pan_cmdstream.c` is compiled once per arch and calls the submission back end through `JOBX()` (`:51-57`), which is `GENX(jm_*)` below arch 10 and `GENX(csf_*)` from 10; the operations are `init_context`, `init_batch`, `submit_batch`, `preload_fb`, `emit_fbds`, `emit_fragment_job`, `launch_draw`, `launch_xfb`, `launch_grid`, `prepare_tiler` (`G/pan_jm.h:39-80`, the screen's table at `G/pan_cmdstream.c:4800-4803`, the calls at `:2989`, `:3044`, `:3496`, `:4684-4685`, `:4740`).

## 2. v7 and v10: the differences that reach the draw path

From Mesa's v7.xml and v10.xml, compared by name, fields and values; the generated `genxml/shared.rs` of `work/zero2w-genxml-v7` holds what the two state identically, once, and both arch modules re-export it.

- **Identical** (shared.rs): `Func`, `StencilOp`, `WrapMode`, `MipmapMode`, `IndexType`, `BlendFunction`, `BlendEquation`, `BlendOperandA/B/C`, `BlendMode`, `RegisterFileFormat`, `ColorFormat`, `RtClear`, `SamplePattern`, `ZsPreloadFormat`, `ShaderRegisterAllocation`, `Msaa`, `OcclusionMode`, `DepthSource`, `Channel`, `RgbComponentOrder`, `RtBuffer`, `TieBreakRule`, `ZInternalFormat` and others. Everything `draw.rs` and `blend.rs` name is here except `ClumpFormat`.
- **Same name, other layout**: `Format` (v7 has more YUV and small formats; `ASTC 2D/3D NARROW` have other values; v10 adds AFBC, AFRC); `Sampler` (v10 adds the reduction mode, `Type` moves); `Texture` (v7 `Texel ordering`, v10 `Texel interleave`; `Dimension` and `Type` move); `BlendFixedFunction` (v7 adds alpha-zero-nop and alpha-one-store); `InternalConversion` (v7 carries the register format); `Preload` (v7: vertex/fragment/compute preload words and the uniform count; v10: r48-r63); `LocalStorage` (v7 initial stack offset, v10 address mode; the base pointer moves); `TilerContext` (192 bytes on v7 with its own state and weights; 128 on v10 with the geometry buffer); `TilerHeap`; `FramebufferParameters`; `Attribute` and `AttributeType` (v7 has the attribute-buffer form with NPOT, modulus and 3D types; v10 the vertex-packet form); `Draw` and `Primitive` (v7 carries attribute and varying pointers, cull and front-face bits, indices; v10 the DCD flags); `DrawMode` (v10 adds the adjacency modes); `PixelKill`, `PrePostFrameShaderMode`.
- **v7 only**: `JobHeader`, `IndexedVertexJob`, `TilerJob`, `ComputeJob`, `FragmentJob`, `WriteValueJob`, `CacheFlushJob`, `RendererState`, `Shader`, `Stencil`, `StencilMaskMisc`, `MultisampleMisc`, `AttributeBuffer` and its continuations, `UniformBuffer`, `Viewport`, `SurfaceWithStride`, `TilerPointer`, `PrimitiveRestart`, the message and varying preloads.
- **v10 only**: every `Cs*` instruction, `ShaderProgram`, `ShaderEnvironment`, `Resource`, `Buffer`, `DepthStencil`, `Scissor`, `GenericPlane` and the other planes, `ClumpFormat`, `DcdFlags0/1/2`, `FloatColorFormat`, `PrimitiveFlags`, `VertexArray`, `IdvsSr`/`FragmentSr`.

Two differences change what a draw may do, not only its bytes:

1. **No blendable float formats below arch 9.** `BFMT_FLOAT` exists only for `PAN_ARCH >= 9` (`L/pan_format.c:66-77`, `:117-122`): an `RGBA16F` target that blends needs a blend shader on the G31, where the G610 blends it in fixed function (`blend.rs`'s `can_fixed_function_float`).
2. **Depth/stencil and blend live in the Renderer State.** v10's DCD points at a separate Depth/stencil descriptor and a blend array; v7's Renderer State carries the stencil faces, the depth function, the multisample bits and the alpha test, and the blend descriptors follow it (`G/pan_cmdstream.c:486-706`). One `DepthStencilState` feeds both; only the packer differs.

## 3. The split

**Decision: one back end, one GL-state translation, one frame builder per arch behind a small interface.**

- `src/mali/draw.rs` is the language at the boundary: the draw as GL state. Every arch's builder takes these types; an arch's descriptor values of one of them are an `impl` block in that arch's builder (the v10 ones: `TargetFormat::formats`, `Topology::draw_mode`, `SampledTexture::{sampler, texture, plane}` in `frame.rs`). `DrawCall<'a, P>` is generic over the arch's uploaded program `P`; `frame::DrawCall<'a>` is the v10 instance.
- `src/mali/frame.rs` (with `cs.rs`) is the v10 builder; a later rename to `src/mali/v10/` is a pure move and is not needed for the split.
- `src/mali/jm/` is the v7 builder: `jm/frame.rs` (context, begin/add/end, the FBD and render targets with v7 field positions, the tiler context and heap), `jm/job.rs` (the job chain: headers, indices, dependencies; the pieces of `tools/mali/panfrost/src/frame.rs` on `work/zero2w-first-triangle`, which passed on the board), `jm/draw.rs` (Renderer State, blend, attribute and varying records, uniform buffers, textures with Surface With Stride, the IDVS job), `jm/program.rs` (the Bifrost record as the v7 meta).
- `src/mali/arch.rs` (stage 5) is the interface: a trait over the 13 call sites of section 1, with associated types for the arch's context, open frame, uploaded program and kick. The back end's state machine is written once over it; the GPU's arch picks the implementation at `bring_up` (an `enum` of the two, matched where the back end calls the builder), as Mesa picks the per-arch table from `pan_arch(gpu_id)` at screen creation (`G/pan_cmdstream.c:4793-4803`).

So work on the G31 touches `src/mali/jm/` and its tests; work on the G610 touches `frame.rs`, `cs.rs` and theirs. Only a fact both arches share (a new GL state, a new back-end rule) changes `draw.rs` or `backend.rs`, which is where one fact belongs.

Rejected:

- **One builder generic over a genxml module** (`fn emit_draw<G: Genxml>`): the arches differ in structure, not in field positions. The list above has job headers, Renderer State, attribute buffers and the Bifrost tiler context on one side, command-stream registers, resource tables and shader program descriptors on the other. Mesa keeps one source only by compiling it per arch under the `#if PAN_ARCH` branches of `G/pan_cmdstream.c` (96 of them) and `L/pan_desc.c` and by moving submission into `pan_jm.c` and `pan_csf.c`; in Rust each branch would be a trait method of every descriptor, and the v10 code, which is byte-pinned, would change on every v7 step.
- **A second back end** (a `yakogl-mali-bifrost` crate with its own `backend.rs`): the state machine (slots and fences, the frame key, Z/S planes and retention, the sample store, refusals, queries, texture copies) is arch-free and is most of `backend.rs`; two copies would drift, and every rule fixed on one GPU would have to be found again on the other.
- **A build feature per arch** (`mali-arch7`) instead of the runtime choice: each `gpu-mali` feature set has its own test and clippy rows (`src/mali/check.rows`); a second axis doubles them. Both builders compile in one `gpu-mali` build and one test binary tests both. An image for one SoC may later leave the other builder out if its size asks for it; nothing in the design depends on that.

## 4. The kernel interface

The OSAL contract (`repo:src/core/osal/mali.rs`) already has the right shape for kernel-chosen addresses: the back end builds every block at the GPU address `gpu_alloc` returned (`arena.rs`), never at a fixed one. What is panthor's is the heap and the kick.

- `OsalMaliGpu` stays: `gpu_id` names the arch (`pan_arch`, `src/panfrost/model/pan_model.h:25`), which decides everything else; a JM OSAL answers 0 for the two command-stream register counts.
- `OsalMaliThreads` gains the THREAD_TLS_ALLOC count in its `reserved` word (Mesa's `pan_query_thread_tls_alloc`, `L/pan_props.c:58-61`, reads it below arch 10); 0 keeps Mesa's fallback, the threads a core.
- A new query and struct for the JM heap: one growable buffer, its GPU address and size (Linux: a `PANFROST_BO_HEAP` BO the kernel grows on fault, `panfrost_drm.h`; Zephyr: our own kernel side, pre-study item 13). `OsalMaliHeap` keeps panthor's meaning.
- A new kick struct, `OsalMaliJobKick`: the first job of the vertex/tiler chain and the fragment job (either may be 0). The OSAL submits them as Mesa does: the first chain, then the fragment chain with the fragment requirement, both under one lock so no other tiler job runs between them, every live buffer in the submit's BO list (`G/pan_jm.c:66-230`). Which kick an OSAL takes is not a second fact: it follows from the arch of the `gpu_id` it answered.
- The development OSAL over panfrost's uAPI is `tools/mali/panfrost/src/osal.rs`, beside the runner (`dev.rs`, `uapi.rs`), as `yakogl_mali_panthor::osal` is for panthor.

Each new C struct gets its mirror in `osal_internal.h` and its pins in `src/abi_layout.rs` and `src/abi_layout_check.c`, as the existing four have.

## 5. Shaders

- The Valhall record and `program.rs` stay v10's. The Bifrost compile (`compile_bifrost`, branch `work/zero2w-bifrost-compile`, byte-equal to Mesa under host-test) gets its record and `jm/program.rs` turns it into the v7 meta: the Renderer State's preload words and uniform count, work registers, message preloads, the IDVS secondary.
- Stage 2 split `ShaderMeta` into the arch-free part, `draw::StageInfo` (sysvals, push words, UBO rows, varyings and their bytes, the no-point-size offset, outputs, `writes_*`, helper threads, discard, flat shading), and each arch's register part: v10's `frame::ShaderMeta` is the stage, the register allocation, the r48-r63 preload and the IDVS secondary, with the `StageInfo` in its `info` field; v7's is `jm::program`'s record. A texture's `SampledTexture::layout` (`draw::TexelLayout`: texels of 2, 4, 8 or 16 bytes, or an ETC2 block format) replaced v10's clump format, which `frame.rs` derives from it (`SampledTexture::clump_format`); v7 derives its block formats' texture format from the same fact. `GpuThreads::from_props` is Mesa's arch-free rule (`THREAD_TLS_ALLOC`, else the threads a core); each arch says which registers it has (`frame::GpuThreads::of`: arch 10 has no `THREAD_TLS_ALLOC`; `jm::gpu_threads`).
- The compile target is the arch of the GPU the back end brought up, read once from `OsalMaliGpu::gpu_id` into the model (`model.rs` gains the G31 row and the arch). The internal programs (clear, colour and Z/S preloads, blend shaders) are compiled at `bring_up` for that arch. Stage 6 has to confirm that no GL program is linked before the back end's `bring_up`, or else give the link the arch some other way; this note does not rest on either.

## 6. What keeps the G610 byte-identical

- Every stage before stage 5 moves or adds code and changes no v10 descriptor or stream word. The guarantee is the yakogl-mali test binary in the `host-test,gpu-mali,shaderc-online,no-shader-table` set (and its `report-es2` twin): the `frame_*_tests` rebuild the board's and the shim's frames and compare every byte and word, `backend_tests` the back end's frames through the mock OSAL. A stage that needs to edit one of those tests for more than a path or a renamed field is not a refactor and is split.
- Stage 1 changes no test file: `frame.rs` re-exports `draw.rs`, so `frame::Target`, `frame::DrawCall` and the others keep their paths.
- The v7 builder is checked the same way, against its own references: the frame of `pf_tri` (which passed on the board) rebuilt through `jm/` must give its bytes, and the frames of GL calls drawn by Mesa on the `--gpu g31` shim (`tools/mali/drm_shim_ref.sh`, decoded by pandecode's job-manager decoder, `X/decode_jm.c`) are compared field by field with the allow-list form of `tools/mali/panfrost/tri_ref.allow`.

## 7. Stages

Each lands green on its own and is reviewable alone.

1. **`draw.rs`** (done on `work/zero2w-mali-arch-split`): the arch-free types moved out of `frame.rs` unchanged and re-exported there; `DrawCall` generic over the program; the v10 descriptor values of those types left in `frame.rs` `impl` blocks. Test: the G610's binary passes unchanged.
2. **The boundary carries no v10 type** (done on `work/zero2w-mali-jm`, section 5): `draw.rs` imports from `genxml::shared` only, which the compiler then enforces; `SampledTexture::clump` becomes the texel facts it is derived from; `ShaderMeta` is split (section 5); `GpuThreads::of` per arch. Test: the same binary; literals of `ShaderMeta` in `src/` and `tests/` are found by grep and changed in the same commit.
3. **The JM kernel interface**: the structs and query of section 4, their C mirrors and pins, and the panfrost development OSAL. Test: the layout pins; the OSAL's own host test against the uAPI pins (`tools/mali/panfrost/uapi_pins.sh`); on the board, `pf_probe`'s write-value job through the OSAL.
4. **`src/mali/jm/`**, the v7 builder for the first scope (section 8), not yet called by the back end. Test: `pf_tri`'s frame rebuilt to its bytes; then one host test per scope item against a `--gpu g31` shim trace of the same GL calls.
5. **`src/mali/arch.rs` and the runtime choice**: the back end over the trait, the G610 and G31 implementations, the G31 model row, `bring_up` per arch. Test: the G610's binary unchanged; the back end's host tests on a G31 mock OSAL draw `gl_test`'s first cases to the shim's bytes.
6. **Shaders and the board**: the Bifrost compile in the product path, `jm/program.rs`, the internal programs for arch 7; `gl_test` on the board's Linux through the panfrost OSAL, recorded as a slice.

## 8. The first target's scope (owner decision 3)

What section 1 shows about cost: everything the back end decides (the frame key, clears, preloads as a rule, Z/S retention, the sample store, refusals) is already shared, so the scope of the first v7 builder is the per-arch descriptor work of `jm/` and the internal programs the Bifrost compile must build. By item:

- **Needed for ES 2.0 `gl_test` and cheap on v7**: one colour target (RGBA8, XRGB8888, RGB565), the colour clear, the colour preload (a frame that does not start from a clear: a pre-frame tiler job with `SHADER_MODE_ALWAYS`), D24S8 with its preload, fixed-function blend, cull, scissor, points and lines, indexed draws, 2D and cube textures in the formats `texel_format` already lists, uniforms, the UBO block, TLS.
- **Separate per-arch work, not needed for ES 2.0**: several targets (MRT), integer and RGBA16F targets (and with them the float blend shaders of section 2), instancing (v7's attribute-buffer divisor forms), occlusion queries, 3D and array textures.
- **MSAA 4x**: a window surface of the 4x config uses it in the G610's path; it is a v7 render-target and resolve variant plus the per-sample preload program, so its own item after the first frame.
- **AFBC and CRC**: out. The board's `AFBC_FEATURES` has no AFBC (issue #31625's identity read), and the G610's builder writes neither.
- **Blend shaders**: only for an equation the fixed function refuses (`blend::can_fixed_function`); they need the Bifrost blend program, so they follow the compiler's blend work.

Recommended: ES 2.0's scope first, the first bullet, which is what dEQP-GLES2 and `gl_test`'s ES 2.0 cases exercise; the second bullet after `gl_test` runs on the board.
