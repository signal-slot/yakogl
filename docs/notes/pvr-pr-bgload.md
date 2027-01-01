<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# PowerVR partial render: the PR background-object load (`pds_pr_bgnd`)

The load of the resumed render (driver issue #2, part 3 of
`docs/notes/pvr-render-pool.md`, "The PR frame side, read (Mesa 26.2.1)"):
what the load shader reads, what the PDS program DMAs and kicks, which of
our generators builds it with what, and the three `pds_pr_bgnd` words. The
back end builds it in `src/pvr/backend.rs`: under
`PVR_BACKEND_OPT_PARTIAL_RENDER`, `pr_fill` fills the kick's `frag_pr`
block, with the load's words from `pr_bgnd_words`. The EOT side (the store
the load reads back) is `docs/notes/pvr-pr-eot.md`.

Three load shaders ship (`spm_load_blob` returns each one's words, entry,
temps and DOUTU sample rate; `super::spm::spm_load_for` selects one by
output dwords and samples):

| `SpmLoad` | frame | words (generator output) | USC dwords / temps | DOUTU sample rate |
|---|---|---|---|---|
| `OneDword` | 1 output dword, 1 sample (RGBA8) | `src/pvr/spm_load_blob.rs` | 50 / 6 | INSTANCE |
| `TwoDwords` | 2 output dwords, 1 sample (RGBA16F) | `src/pvr/spm_load_2dw_blob.rs` | 52 / 6 | INSTANCE |
| `OneDwordMsaa4` | 1 output dword, 4 samples (4x RGBA8) | `src/pvr/spm_load_msaa4_blob.rs` | 58 / 7 | FULL (sample shading) |

`tools/pco_shc/gen_spm_load.py` makes all three from Mesa's
`pvr_uscgen_spm_load` (its `VARIANTS`). The tests `spm_load_blob_matches_its_generator`
and `spm_load_variant_blobs_match_their_generator`
(`src/pvr/backend_tests.rs`) pin the Rust words and counts to the committed
`.hex` and meta files, and `gen_spm_load.py check` decodes the words.

## How this was read

- **Mesa 26.2.1** was read in `$CONNECTED_DEPS_DIR/mesa-26.2.1` (a shallow
  git checkout of tag `mesa-26.2.1`; paths below are under
  `src/imagination/`). Checked there: pvr_arch_spm.c:151-241 (programs),
  :638-691 (image words), :694-758 (DMA program), :760-917 (bgobj state),
  :796 and :908-916 (sizes), common/pvr_iface.h:75-102 (layout),
  vulkan/pvr_usc.h:247-253 (data size 8 dwords), pvr_device.c:905-950
  (`pvr_gpu_upload_pds`), csbgen/rogue/cr.xml:332-351 (units). The
  pvr_usc.c:1373-1490 shader body, pvr_arch_job_render.c and the DDK header
  `pvr_rogue_fwif_client.h` (which the vendored tree lacks) are cited from
  the design note. A `pool:LINE` cite is a line of
  `docs/notes/pvr-render-pool.md` as of commit ea3424fc.
- **Our side** is named by function and test, not by line.

## 1. What the load shader reads

Mesa's shader (`pvr_uscgen_spm_load`, pvr_usc.c:1373-1490) reads the SPM
scratch once per pixel, or once per sample for the multisampled one. Its
inputs are all in the shared registers sh0-7, filled by the PDS DMA
(section 2). `pr_load_consts` packs them into one 8-dword constants buffer
per scratch:

| shared regs | content | fields |
|---|---|---|
| sh0-3, `PVR_SPM_LOAD_DATA_SMP` | sampler, 4 dwords | `ROGUE_TEXSTATE_SAMPLER_WORD0`: non-normalised coordinates, clamp-to-edge u and v, point min and mag, minlod and maxlod `CLAMP_MIN`, dadjust `ZERO_UINT`; WORD1 zero (pvr_arch_spm.c:818-831) |
| sh4-7, `PVR_SPM_LOAD_DATA_REG_TEX` | image state, 4 dwords | linear (`TEXTYPE_STRIDE`), framebuffer width and height, `smpcnt` = log2(samples), **stride** align(width, 2), 1 mip level, the scratch **base address** (`tex_stride_image_word1`; pvr_arch_spm.c:638-691) |

The image format and swizzle follow the output dwords: `ROGUE_TEXSTATE_FORMAT_U32`
and {X, 0, 0, 1} for one, `ROGUE_TEXSTATE_FORMAT_U32U32` and {X, Y, 0, 1}
for two.

Values for an 800x600 scratch at address S:

| dword | value |
|---|---|
| sh0, sh1 | `0x00000fff`, `0x00022400` |
| sh2, sh3 | 0 |
| sh4, sh5 (`OneDword`) | `0xc0002d84`, `0x02570c7c` |
| sh4, sh5 (`TwoDwords`) | `0x18000d84`, `0x02570c7d` |
| sh4, sh5 (`OneDwordMsaa4`) | `0xc0002d84`, `0x82570c7c` |
| sh6 | `0x0000031f \| ((S >> 2) & 0xffff) << 16` |
| sh7 | `0x10000000 \| ((S >> 2) >> 16)` |

`pr_frag_pr_for_800x600_rgba8` pins all eight for `OneDword`, and
`pr_frag_pr_for_the_2dw_and_msaa4_loads` for the other two. Both use an
even width, so no test pins the image words of an odd one.

- The constants buffer is 8 dwords for 0 tile buffers
  (`pvr_uscgen_spm_load_data_size`, pvr_usc.h:249-253); the layout is
  common/pvr_iface.h:75-102. All three blobs read the same 8
  (`SPM_LOAD_CONSTS_DWORDS`, asserted equal at compile time).
- The shader's inputs: `VARYING_SLOT_POS` as texel x/y, one `smp` (uint32,
  2D, `lod_replace` 0), output `FRAG_RESULT_DATA0` as raw uint dwords in the
  output registers from 0 (one, or two for `TwoDwords`). The configurations
  have `tile_buffer_count` 0 (pvr_usc.h:210-214, :264-267).
- The scratch the image words name is the one the PR's PBE words write:
  `super::spm::pbe_state` (packmode U32 or U32U32 by `pbe_packmode`, stride
  align(width, 2), clip width-1 x height-1; pvr_arch_spm.c:258-326). Its
  size is `super::spm::scratch_size`: for 800x600, 1 920 000 B (`OneDword`),
  3 840 000 B (`TwoDwords`) and 7 680 000 B (`OneDwordMsaa4`). The tests
  `scratch_size_of_each_load`, `pbe_words_800x600_rgba8` and
  `pbe_words_of_the_2dw_and_msaa4_stores` (`src/pvr/spm.rs`) pin them, and
  `rgba16f_pr_words_follow_mesa` and `msaa4_pr_words_follow_mesa`
  (`tests/pvr_pr_variant_pbe.rs`) check a kicked frame against Mesa's words.
- `pr_scratch_for` keeps a scratch, its constants buffer and its DMA data per
  (width, height, samples, load), in four slots. A further combination takes
  over the least recently used slot whose kicks have finished; the slot's
  memory is kept if the new scratch fits in it, else replaced. A kick that
  finds every slot in flight, or no memory, keeps `frag_pr` zero. Such a kick,
  if it stores colour, queues no 3D_PR, and running out of parameter memory in
  it ends in a stop that names the reason.
- The draw's combined texture descriptor (`TEX_DESC_DWORDS`) is our draw's
  layout, not this 8-dword block.

## 2. What the PDS program DMAs and kicks

Three parts, as Mesa builds them once per load shader and per render
(pvr_arch_spm.c:151-241, :694-758, pool:3291-3309):

1. **Texture program** (`texunicode`): the common-store DMA,
   `pvr_pds_generate_pixel_shader_sa_code_segment` with **one** texture DMA
   kick. Data per render: DOUTD src0 = the constants buffer's device
   address, src1 = destination in the common store (0), `bsize` = the
   constants size.
2. **Pixel program** (`shader_addr`): DOUTU of the load shader with its
   temp count and sample rate INSTANCE (FULL only with sample shading;
   pvr_arch_spm.c:217-228).
3. **Per-render data** (`texturedata`): the DMA data above. Only this and
   the constants buffer change with the framebuffer; the two programs are
   static.

**Mesa unit oddity, decided in the design (pool:3310-3324):** Mesa passes the
constants size in bytes (pvr_arch_spm.c:796) where `bsize` and
`usc_sharedsize` count dwords, giving 32 instead of 8 for 0 tile buffers.
The transcription uses 8 dwords (`bsize` 8, `usc_sharedsize` 1) on purpose;
the board checks it.

## 3. Which of our generators builds it, with what

`driver/src/pvr_pds_render_gen.c`, Mesa's own generators behind a small C
face (`driver/src/pvr_pds_render_gen.h`), called from `src/pvr/backend.rs`:

| piece | generator | inputs | built by | the same generator elsewhere |
|---|---|---|---|---|
| pixel program | `pvr_pds_render_kick_usc_program` (wraps `pvr_pds_setup_doutu` + `pvr_pds_kick_usc`): data 8 dwords, code 1 | the load shader's USC heap offset plus its entry, its temps, its sample rate (the table above section 1) | `pr_load_init` (`OneDword`), `pr_variant_kick` (the other two) | the clear kicks (`frame_set_static_init`), the draw kicks (`record_draw`) |
| texture program | `pvr_pds_render_color_upload_program`, the one-kick form of `pvr_pds_render_dma_program`: data 3 dwords, code 2, `temps_used` | source = the constants buffer, 8 dwords, dest offset 0 | code: `pr_load_init`; data: `pr_scratch_for`, one per scratch | the background colour DMA of `CLEAR_ATTACH_DWORDS` (`frame_set_static_init`) |

- `pr_load_init` runs at the first kick that needs the load: it uploads the
  one-dword shader to the USC heap and allocates the PR's own PDS page
  (`PR_PDS_BYTES`), apart from the frame sets' static page. The page holds the
  one-dword kick at 0, the DMA code at `PDS_ALIGN`, one DMA data segment per
  scratch slot, then the two variant kicks (`pr_variant_kick_local`).
- `pr_variant_kick` uploads a 2-dword or 4x shader and builds its kick at the
  first frame that needs it.
- The DMA data holds the constants buffer's address. `pr_scratch_for` writes
  and `cache_flush`es the buffer and the data each time it builds a slot,
  also when it takes a slot over: then they are rewritten for the new
  combination, once no kick in flight reads them. A combination found in a
  slot writes neither.
- `pr_fill` is called from `flush_frame` with the option on, for a frame with
  a colour target, one attachment (a 4x one may have its sample store beside
  it), no tile buffer, not a mipmap-chain level, and a shape `spm_load_for`
  covers (the pixel's dwords from the surface format; none for a clear list
  over several draw buffers or past draw buffer 0). Every other frame keeps
  the block zero.
- The option is the driver's knob: `pvr_backend_init` asks
  `OSAL_QUERY_PVR_PARTIAL_RENDER`, unless the application has set
  `PVR_BACKEND_OPT_PARTIAL_RENDER`.

## 4. The three `pds_pr_bgnd` words

`pr_bgnd_words` packs them exactly like our `pds_bgnd` (`flush_frame`, the
background-object block):

| word | register | fields | value for the PR load |
|---|---|---|---|
| `[0]` | `CR_PDS_BGRND0_BASE` | `shader_addr` = pixel program, `texunicode_addr` = texture program code | the load kick (`kick_usc` output) and the DMA code, both PDS heap offsets (`dev_addr`) |
| `[1]` | `CR_PDS_BGRND1_BASE` | `varying_addr` 0, `texturedata_addr` = per-render DMA data | the DMA data of section 2 |
| `[2]` | `CR_PDS_BGRND3_SIZEINFO` | `usc_sharedsize` = ceil(constants dwords / 16), `pds_texturestatesize` = ceil(data bytes / 4), `pds_tempsize` = ceil(temps / 4) | 8 dwords -> 1; **Mesa: ceil(aligned data dwords / 4) = 1** (`data_size` is in dwords, aligned to 16 bytes by `pvr_gpu_upload_pds`, pvr_device.c:938-949; pvr_arch_spm.c:911-913), so one kick (3 dwords, 4 aligned) gives 1, **not 3**; `temps_used` / 4 (unit register layout cr.xml:332-351, pool:3301-3309). The clear's `pds_bgnd` writes `CLEAR_ATTACH_DWORDS.div_ceil(16)` (= 1), `bg_dma_data_dw * 4 / 4` = the dwords (3) and `bg_dma_temps.div_ceil(4)`; the clear's 3 differs from Mesa's formula and is silicon-proven for the clear only - the PR word follows Mesa and is board-checked |

- Mesa fills `pds_pr_bgnd` from `pr_pds_bgnd_reg_values` and uses the same
  words for `pds_bgnd` of a barrier load
  (pvr_arch_job_render.c:1077-1083, pvr_arch_cmd_buffer.c:1696-1717;
  pool:2846-2850, :3308-3309).
- The struct is `pvr_rogue_fwif_client.h:232`, next to `pds_bgnd` `:227`
  (pool:2847). **Its place in our 80-dword 3D command was found by board
  probe, not from a header:** `RGXFWIF_CMD3D` is a DDK user-mode struct, so
  `driver/tools/offsetof` cannot pin it (pool:3325-3337). With gl_test case
  217 on the AM62P, placement D (`pds_bgnd` at dk[64..69], `pds_pr_bgnd` at
  dk[70..75], in the 3D and the 3D_PR, the flags staying at dk[76]) gave the
  right picture
  (`tools/cts/log/2026-12-30-am62p-gltest-08ae0984-pr-217/`), where no
  `pds_pr_bgnd`, or dk[64..69] or dk[62..67] for it, did not
  (`tools/cts/log/2026-12-29-am62p-gltest-951d4314-pr-217/`). D is the
  default under the partial-render knob
  (`CONFIG_YAKOGL_DRV_GPU_PVR_PR_BGND_PLACEMENT`;
  `gpu::pvr::render::pr_bgnd_dw`). An ordinary frame (no partial render) at D
  is right too: in gl_test case 268 every pixel read back was right
  (`tools/cts/log/2026-12-30-am62p-gltest-7b443bde-pr-final217/`). That was
  one size (1024x1024), RGBA8, one sample, with a 16-bit depth buffer; the
  2-dword and 4x load shaders were not run there, and the session does not
  tell whether an ordinary frame's clear comes from the clear program at
  dk[64..69] or from `usc_clear_register[0]` (both hold the same colour).
- For the ordinary case (every colour attachment STORE) Mesa's PR
  background is the render's own load-op program, not the scratch load
  (pool:3244-3252): only a scratch PR needs this recipe.

## 5. Host tests

In `src/pvr/backend_tests.rs`:

| test | pins |
|---|---|
| `pr_frag_pr_for_800x600_rgba8` | `pds_pr_bgnd` equals `pr_bgnd_words`; word 0 = the load kick (PR page + 0) and DMA code (+ `PDS_ALIGN`); word 2 = `usc_sharedsize` 1, `pds_texturestatesize` 1, `pds_tempsize` 1; `pds_pr_bgnd[0]` and `[1]` differ from `pds_bgnd`'s; the kick got 6 temps and INSTANCE; the DMA data names the constants buffer and 8 dwords; the eight constants; the 1 920 000 B scratch, the PBE pair and the PR EOT data slot; a second frame of the size allocates nothing |
| `pr_frag_pr_for_the_2dw_and_msaa4_loads` | per variant: scratch size, PBE pair, the kick's place in the PR page, its temps and sample rate, `pds_pr_bgnd[0]`, the eight constants |
| `pr_knob_off_frag_pr_zero_and_words_unchanged` | with the option off the block is zero and nothing is built; with it on, `geom` and `frag` are the same bytes as off (arena addresses aside), `pds_bgnd` included |
| `pr_pds_pr_bgnd_only_with_the_option` | non-zero only with the option; a 2x frame gets no block |
| `pr_scratch_peek_counts_what_the_scratch_holds` | the scratch query's counts, and when it refuses |
| `pr_scratch_every_combination_gets_state_in_bounded_memory` | more combinations than slots: each gets state, in no more than the slots' memory |
| `pr_scratch_memory_does_not_grow_with_the_combinations` | a combination that fits the slot it takes over allocates and frees nothing |
| `pr_scratch_reuses_the_least_recently_used_slot` | which slot is taken over |
| `pr_scratch_with_an_unfinished_kick_is_not_reused` | a slot in flight is left as it was; with all in flight the block is zero and nothing is waited for |
| `pr_scratch_peek_after_a_slot_was_reused` | the query after a takeover, also one that got no memory |
| `pr_resources_are_owned_and_given_back` | the PR's allocations are reported and freed at shutdown |
| `spm_load_blob_matches_its_generator`, `spm_load_variant_blobs_match_their_generator` | the three blobs against their `.hex` and meta files |

Through the GL core:

- Which frames get a block: `tests/pvr_pr_eligibility.rs`
  (`single_rgba8_gets_a_filled_block_only_with_the_option_on`,
  `rgba16f_gets_a_block_with_the_2dw_load`,
  `msaa4_gets_a_block_with_the_msaa4_load`, `mrt_gets_no_block_today`,
  `msaa4_rgba16f_gets_no_block`, `tile_buffer_frame_gets_no_block`,
  `two_dword_integer_targets_get_the_2dw_load`,
  `four_dword_integer_targets_get_no_block`, `rgba32f_gets_no_block`,
  `the_other_lone_targets_keep_their_block`,
  `a_list_past_draw_buffer_0_gets_no_block`) and
  `tests/pvr_pr_fill_guard.rs`
  (`ineligible_frames_carry_a_zero_block_knob_on_and_off`,
  `a_mipmap_chain_levels_frame_gets_no_block`,
  `a_4x_frame_without_a_sample_store_gets_the_block`).
- A 1024x1024 RGBA8 target with a D16 depth texture:
  `case_217_frag_pr_with_the_option_on` (`tests/pvr_pr_forcedpr.rs`).
- The option's default is the driver's knob: `tests/pvr_pr_option_default.rs`.
- The PBE words of the other targets against Mesa's: `tests/pvr_pr_variant_pbe.rs`.
- The depth/stencil words: `tests/pvr_pr_zs_formats.rs` (each attachment
  format) and `tests/pvr_pr_swapzs.rs` (a swapped frame).

`spm_load_by_dwords_and_samples` (`src/pvr/spm.rs`) pins the selection.
`src/abi_layout.rs` pins the layout of `PvrRenderFragPr` (`pds_pr_bgnd` at
offset 88).

The PDS generators are stand-ins on the host, so these tests pin what the
back end passes to them, not the program words: the DMA's control word
(8 dwords, common store, `LAST`) is the C generator's and no test above pins
it.

## Open, for the planner

- The two decisions the board had to verify, the `pds_pr_bgnd` placement
  (D, section 4) and the unit oddity (section 2: 8 dwords), hold in
  `tools/cts/log/2026-12-30-am62p-gltest-7b443bde-pr-final217/`: case 217's
  partial render gives the right picture, and ordinary frames are right at D
  (case 268). Both cases are 1024x1024 RGBA8, one sample, with a 16-bit depth
  buffer.
- The later records read a partial render's picture back right at 800x600
  RGBA8, with the 2-dword load (RGBA16F) and the 4x load at 704x704
  (`tools/cts/log/2026-12-31-am62p-gltest-57c4e13e-pr-variants/`), with the
  2-dword load into RGBA16UI
  (`tools/cts/log/2027-01-01-am62p-gltest-bbe9c628-pr-paths/`), and from a
  reused scratch slot, RGBA8
  (`tools/cts/log/2027-01-01-am62p-gltest-936bf8a2-pr-reuse/`).
- Still open: the 4x run used rectangles on whole pixels, so it cannot show
  samples swapped within a pixel, and 4x ran at 704x704 only; a reused slot
  was not run for the 2-dword or 4x loads, into memory the slot kept, or with
  kicks in flight.
