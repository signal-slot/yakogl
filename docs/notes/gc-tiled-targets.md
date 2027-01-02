<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GC7000: tiled render targets, tile status, fast clear and early depth (study)

> A study, brought up to date (issue #24). Each uncompressed texture and
> single-sampled colour renderbuffer is now one owned TILED resource, depth
> ones SUPER_TILED, with no linear copy; the design and the code are in
> [`gc-tiled-storage.md`](gc-tiled-storage.md), and it holds where the two
> differ. The modules the study built on are deleted: the tiled twin
> (`src/vivante/tiled_copy.rs`), the colour shadows
> (`src/vivante/wide_target.rs`, `src/vivante/tiled_rt.rs`) and the
> depth/stencil surface table (`src/vivante/ds_cache.rs`), with their knobs
> and tests. "What Mesa does" and "The part" are the study's findings;
> "Where the tree stands" is the code today.

Plan #328, item tiled-target-study (issue #1204). Host study only. No code
was changed and no board was run. It answers F4 of
`docs/notes/imx8mp-frame-floor.md` ("a tiled colour target with tile status
and fast clear, and early depth") and the "Not done" of
`docs/notes/gc-terrain-tiled-copy.md` (rendering to a tiled texture
directly). It asks three things: what Mesa's etnaviv does on this part, what
the GC back end would need, and what each change would save in glmark2
terrain, shadow and refract.

Sources:

- **Mesa 26.2.1**, the release `third_party/mesa-26.2.1/UPSTREAM` names
  (the upstream tag `mesa-26.2.1`, whose commit `UPSTREAM` names; this is a Mesa commit, not one on main; the tree's `VERSION` reads 26.2.1). It was read from the
  full tarball tree in `$CONNECTED_DEPS_DIR/mesa-pan/mesa-26.2.1`.
  `third_party/` carries no etnaviv directory.
- Mesa citations name a file and its lines:
  - `etnaviv_*.c` and `.h` are under `src/gallium/drivers/etnaviv/`;
  - `hw/*.xml.h` is under `src/etnaviv/hw/`;
  - `hwdb` is `src/etnaviv/hwdb/nxp/gc_feature_database.h`;
  - `etna_hwdb.c` is `src/etnaviv/hwdb/etna_hwdb.c`.
- **The back end** as of main `a53b96b0`.
- **glmark2**: the source in `$CONNECTED_DEPS_DIR/glmark2-src` (the harness
  pins an upstream glmark2 commit, not one on main, named in `tools/hostharness/glmark2/README.md:42`).
- **Pass list and GPU model for terrain**: `docs/notes/gc-slow-terrain.md`
  (bd-terrain).

## Where the tree stands

Names, not line numbers; `gc-tiled-storage.md` section 6 has each path and
its tests.

- **Tiled storage, rendered and sampled in place.** `src/vivante/owned.rs`
  (the layouts), `tiled_texels.rs` (tile and untile), `owned_desc.rs` (the
  descriptor words), `storage.rs` (`gc_read_texels`, the CPU's reads),
  `hooks.rs` and `backend.rs` (`owned_takes`, `owned_mrt`, `owned_depth`,
  `single_buffer`).
- **Early depth**: on for draws into owned targets (`backend::tiled_ez`,
  `early_z.rs`).
- **Clears**: a resolve-engine (RS) fill where `backend::rs_clear_of` takes
  the clear (`rs_clear.rs`), else the quad (`backend::emit_clear`).
- **Not implemented**: tile status (TS) and fast clear, and a tiled window.
  `ts.rs` has the TS sizes and words as pure functions, wired to no draw;
  `ts_probe.rs` is the board probe's `test-knobs` hook (`gc_debug_ts_probe`,
  [`gc-ts-probe.md`](gc-ts-probe.md)).
- The work list that followed the study (W1-W13) is `gc-tiled-wire.md`. The
  study's gains are predictions; X2 results are slices under
  `tools/cts/log/`.

## Answer in short

- **What Mesa does on this part.**
  - Every render target is tiled. A colour texture is super-tiled
    (`etnaviv_resource.c:577-581`) and the texture unit samples it as it is
    (`etnaviv_texture.c:218-220`).
  - Every render target gets a tile-status (TS) buffer
    (`etnaviv_resource.c:531-535`). A full glClear writes only that buffer
    (`etnaviv_rs.c:337-360`, `:373-398`, `:467-481`).
  - Unrendered tiles are filled in only when something other than the pixel
    engine (PE) reads the surface: an in-place resolve
    (`etnaviv_rs.c:164-181`). The texture unit reads a single-level texture
    through its TS directly (`etnaviv_texture.c:121-159`).
  - Early depth is on whenever the first colour target is not linear and the
    shader neither writes depth nor discards (`etnaviv_state.c:1005-1056`).
  - A linear render target exists only under the `linear_pe` debug flag
    (`etnaviv_screen.c:1094-1095`). There Mesa turns early depth off
    (`etnaviv_state.c:1018-1019`).
- **What the back end did** at the study's commit (`a53b96b0`): every colour
  target linear under SINGLE_BUFFER(1), depth row-linear, no TS, every
  glClear a quad, early depth never on, and a rendered texture that the
  vertex stage sampled tiled again on the CPU every frame, after a
  `finish()`. What it does now is in "Where the tree stands".
- **What the changes save is a small part of these frames.**

  | change (host-model estimates) | terrain | shadow | refract |
  |---|---:|---:|---:|
  | 1. tiled vertex-stage textures | 4-6 ms | 0 | 0 |
  | 3. fast clear of depth | ≈0 | 7.5 ms | ≈0 |
  | 3. TS-aware CPU depth resolve | 0 | 30-150 ms | 30-150 ms |
  | 4. fast clear of colour | -1.3 to +3.4 ms | 0 | -1.9 to +7.7 ms |
  | 5. early depth | 0.75-1.6 ms | 0-1 ms | 0-2 ms |
  | 6. tiled window | ≈2 ms | 0-1 ms | 0-1 ms |

  - Rows 1 and 5 are built (owned storage, early depth). The CPU depth
    resolve of row 3 no longer exists: the texture unit samples the owned
    D24S8 resource.
  - Rows 4 and 5 carry later estimates than the study's. A clear of this tree can
    already be an RS fill (`rs_clear.rs`, 11fb5f88), so a TS fast clear removes
    bytes, not a job: row 4 is `gc-slow-host-counts.md`'s "Predicted effect
    of W7 to W9" (2 to 8 GB/s, unmeasured), row 5 is `gc-terrain-overdraw.md`'s
    model. Row 3's 7.5 ms is superseded the same way in that source: 0 ms as
    its tile-status code then stood, 0.96 to 3.84 ms only with its item W12.
  - The study's largest single item was the TS-aware CPU depth resolve, which
    would read only tiles the depth pass wrote. With the texture unit on the
    D24S8 surface there is no resolve, and no such gain
    ([`gc-depth-sample.md`](gc-depth-sample.md)).
  - Terrain's GPU time is estimated in `gc-slow-terrain.md`. The noise
    shader and the terrain pass are the largest parts. Shadow's and
    refract's time was mostly the CPU depth resolve
    (`docs/notes/imx8mp-glmark2-gap.md`, rank 1).
  - So these changes are worth doing, but they are a small part of these
    frames and do not fix the slow scenes on their own.
- **The order the study proposed.**
  - 0. A board probe of the layouts and of the RS rates.
  - 1. Tile terrain's two vertex-stage maps on the GPU.
  - 2. Tiled depth under SINGLE_BUFFER(2).
  - 3. Depth TS and fast depth clear, with a TS-aware CPU depth resolve.
  - 4. Tiled colour textures rendered and sampled directly, with colour TS
    and fast clear.
  - 5. Early depth.
  - 6. Optionally, the window tiled and resolved to linear at the swap.

  What became of each is in "The change list".

## The part

The i.MX8MP's GC7000UL is model `0x7000`, revision `0x6204`, product
`0x70003`. Its two hwdb entries are `gc7000ULN_v123`, EcoID 0 at hwdb `:18839`
and EcoID 1 at `:19733`. They are byte-identical apart from the EcoID
(compared for this note). The features that decide this study, with the bit
in the EcoID 0 entry, the `ETNA_FEATURE` it becomes (`etna_hwdb.c`), and what
Mesa derives from it:

| hwdb bit | value | `etna_hwdb.c` | Mesa uses it as |
|---|---|---|---|
| `REG_FastClear` (`:18951`) | 1 | `:43` FAST_CLEAR | TS is allowed (`etnaviv_resource.c:153-155`). It needs MC20 or an MMU (`etnaviv_screen.c:986-992`); this part has `REG_MC20` 1 (`:19005`) |
| `REG_TileStatus2Bits` (`:18993`), `CACHE128B256BPERLINE` (`:19190`) | 1, 1 | `:56`, `:95` | `bits_per_tile` = 4 (`etnaviv_screen.c:880-882`). A TS tile is 128 or 256 bytes (`etnaviv_screen.h:113-126`). The TS clear word is `0x11111111` (`etnaviv_screen.c:884-886`) |
| `V4Compression` (`:19191`), `DEC400` (hwdb `:19278`) | 0, 0 | `:99`, `:107` | no colour compression except for MSAA (`etnaviv_resource.c:196-199`); the sampler can read TS (`etnaviv_texture.c:147-149`) |
| `REG_SuperTiled32x32` (`:18995`) | 1 | `:57` SUPER_TILED | `can_supertile` (`etnaviv_screen.c:878-879`) |
| `REG_SuperTiledTexture` (`:19050`) | 1 | `:69` | the texture unit samples a super-tiled resource (`etnaviv_texture.c:218-220`) |
| `REG_TextureHorizontalAlignmentSelect` (`:19035`) | 1 | `:60` TEXTURE_HALIGN | a TILED texture padded to 16 for the RS is still sampled (`etnaviv_texture.c:230-232`) |
| `REG_LinearPE` (`:19051`), `REG_LinearTextureSupport` (`:19037`) | 1, 1 | `:68`, `:66` | the PE can write linear, but Mesa turns that off unless debugging (`etnaviv_screen.c:1094-1095`); the texture unit samples linear |
| `REG_PEEnhancements3` (`:19117`) | 1 | `:84` SINGLE_BUFFER | `single_buffer` (`etnaviv_screen.c:975`); no multi-tiled layout (`:978-979`) |
| `NumPixelPipes` (`:18866`) | 1 | | one pixel pipe |
| `REG_BltEngine` (`:19174`) | 0 | `:87` | `use_blt` false (`etnaviv_screen.c:984`): clears and resolves go through the RS (`etnaviv_rs.c:1004-1009`). Scissored clears are not offered (`etnaviv_screen.c:242`), so the state tracker draws those as quads |
| `REG_NoEZ` (`:18967`), `REG_RAWriteDepth` (`:19158`), `REG_HierarchicalZ` (`:19010`) | 0, 1, 0 | `:49`, `:91` | early depth is allowed and the rasteriser can also write depth (`etnaviv_state.c:1001`, `:1026-1031`); no hierarchical Z |
| `REG_CorrectAutoDisable1` (`:19022`) | 1 | `:59` AUTO_DISABLE | the TS auto-disable count after a fast clear (`etnaviv_rs.c:382-387`, `:470-475`) |

## What Mesa does

### Layouts, and when each is chosen

- **`etna_resource_create`** (`etnaviv_resource.c:551-605`) starts from TILED.
  - A depth or stencil resource adds SUPER (`:572-576`).
  - So does any other resource the RS can tile, on a core with
    SUPERTILED_TEXTURE (`:577-581`). On this part, then, every colour
    texture, render target or not, is **super-tiled**.
  - It is LINEAR only for scanout, an explicit PIPE_BIND_LINEAR, or a
    compressed format (`:596-601`).
  - 128-bit formats stay plain TILED (`:592-594`).
- **Padding** (`etna_layout_multiple`, `:352-407`):
  - A super-tile is 64x64 (`:389-393`), HALIGN `SUPER_TILED`.
  - TILED is 16x4 with HALIGN SIXTEEN when the RS may touch it, else 4x4
    with HALIGN FOUR (`:384-388`, `rs_align` at `:361-362`). Without the
    BLT that is every render target, and on a TEXTURE_HALIGN core every
    texture.
- **Render-compatible** (`:88-111`): a LINEAR resource is render-compatible
  only with LINEAR_PE, which is off. A resource that is not
  render-compatible gets a tiled `render` shadow (`:113-145`). The colour
  path is `etna_set_framebuffer_state` (`etnaviv_state.c:244`), the depth
  path the same function (`:411`).
- **Sampler-compatible** (`etnaviv_texture.c:208-239`): super-tiled, linear,
  or TILED (with TEXTURE_HALIGN any padding). Anything else gets a TILED
  `texture` copy (`:241-269`), refreshed from `render` when that is newer
  (`:177-188`).
  - So on this part a rendered colour texture is **one super-tiled
    resource** that the PE writes and the texture unit reads. There is no
    copy (`res->render` and `res->texture` both stay NULL).
- **The descriptor** (`etnaviv_texture_desc.c:179-205`):
  - ADDRESSING_MODE is LINEAR only for a linear resource (`:181-182`);
    TILED is 0 (`hw/common_3d.xml.h:130`).
  - CONFIG1 carries the resource's HALIGN (`:186`).
  - Each level has its own LOD address (`:204-205`).
- **CPU access to a tiled or TS resource** (`etnaviv_transfer.c:350-403`) goes
  through a LINEAR staging resource that the RS fills (`:400-403`) and
  writes back (`:225-232`). Exceptions: a HALIGN_FOUR resource is detiled
  in software, because the RS cannot handle it (`:357-361`); so is a TILED
  resource whose `texture` copy is current (`:350-354`).
  `etna_manual_blit` is the software fallback for TILED-to-TILED copies
  (`etnaviv_rs.c:945-954`).

### SINGLE_BUFFER: one switch for every surface

- `etnaviv_state.c:532-540`: the mode is LINEAR (1) when any colour target
  is linear. Otherwise, on a SINGLE_BUFFER core, it is 2, or 3 for a 16-bit
  target or depth.
- The comment says there is one switch for colour and depth together. So
  the depth surface's layout follows the colour target's mode.
- With no colour target (shadow's depth pass), `target_linear` stays false
  and the mode is 2 (`:397-407` gives the dummy target).
- The depth surface is always tiled, and super-tiled when its resource is
  (`etnaviv_state.c:416`, `:421`, `:428-432`;
  `VIVS_PE_DEPTH_CONFIG_SUPER_TILED` `hw/state_3d.xml.h:943`).

### Tile status

- **Allocation**:
  - Every render-target or depth resource that is render-compatible gets a
    TS buffer (`etnaviv_resource.c:531-535`) if `etna_resource_can_use_ts`
    holds (`:147-170`): FAST_CLEAR, no array or 3D, RS-tileable, not 128-bit.
  - Size (`:223-227`): one 4-bit entry per 128-byte tile. TS_MODE_128B
    without compression (`:184`, `:204-220`; `hw/common_3d.xml.h:128`).
    A 1600x1200 D24S8 surface is 7.68 MB / 128 B = 60 000 tiles = 30 KB.
- **Per framebuffer** (`etnaviv_state.c:232-235`, `:304-324`, `:451-466`):
  - PE_MEM_CONFIG gets COLOR_TS_MODE and DEPTH_TS_MODE (`hw/state_3d.xml.h:1179-1185`).
  - TS_COLOR_STATUS_BASE, TS_COLOR_CLEAR_VALUE and the depth pair are set.
  - TS_MEM_CONFIG gets `COLOR_FAST_CLEAR` / `DEPTH_FAST_CLEAR` exactly while
    the level's TS is valid (`etna_update_ts_config`, `:877-945`;
    `hw/state_3d.xml.h:1455-1460`).
- **Emit** (`etnaviv_emit.c:586-597`): PE_MEM_CONFIG, TS_MEM_CONFIG, then the
  status and surface bases and the clear values. Before any change of TS
  state, TS_FLUSH_CACHE (`:294-297`).
- **Validity** (`etnaviv_resource.h:118-145`): a level's TS is valid after a
  fast clear and invalid after anything that writes the surface outside the
  PE.

### Fast clear

- `etna_clear_rs` (`etnaviv_rs.c:504-581`):
  - Flushes COLOR and DEPTH and stalls RA on PE (`:518-519`), then
    TS_FLUSH_CACHE if any target has TS (`:521-546`).
  - Clears colour, then depth (`:551-578`), then stalls again (`:580`).
- **Colour** (`etna_blit_clear_color_rs`, `:362-433`):
  - With TS: the new clear value goes into TS_COLOR_CLEAR_VALUE (`:373-380`),
    and the AUTO_DISABLE count is the tile count (`:382-387`).
  - The RS then fills **the TS buffer**, 16 wide and `ts_layer_stride / 64`
    high, with `0x11111111` (`etna_rs_gen_ts_clear_cmd`, `:337-360`). That
    is 30 KB written for a 1600x1200 target instead of 7.68 MB.
  - It marks the TS valid and the level unflushed (`:396-397`).
  - Without TS it is a plain RS fill of the surface (`:399-422`,
    `etna_rs_gen_clear_cmd` `:284-335`: tiled if the padded size is 16x4
    aligned, else linear, `:316-327`).
- **Depth** (`etna_blit_clear_zs_rs`, `:435-502`):
  - The TS path is taken only when the whole word is cleared
    (`new_clear_bits == 0xffff`, `:467`). That is depth on Z16 or X8Z24, or
    depth and stencil together on S8Z24 (`:447-465`).
  - A depth-only clear of an S8Z24 surface is an RS fill with bits `0xeeee`,
    the stream this repository's golden mode 8 records
    (`tools/vivante/README.md`, "How the two drivers clear depth":
    `RS_CLEAR_CONTROL 0x0001eeee`).
  - glmark2's depth textures (`GL_DEPTH_COMPONENT`) and terrain's
    `GL_DEPTH_COMPONENT16` have no stencil, so Mesa fast-clears them.

### Resolve: filling in the tiles that were only cleared

- **Self-to-self through the RS** (`etna_try_rs_blit`, `etnaviv_rs.c:677-943`):
  - Flushes COLOR and DEPTH first (`:845-850`).
  - Points the TS unit at the source with `COLOR_FAST_CLEAR`
    (`:852-891`), so cleared tiles read as the clear value.
  - On a single-buffer core with a super-tiled source, same address, format
    and stride, this is an **in-place resolve**: RS_KICKER_INPLACE with the
    tile count, which writes only the unrendered tiles (`:164-181`,
    `hw/state_3d.xml.h:1427`).
  - It does nothing when the TS is not valid (`:208-210`).
  - A TILED (not super) source has no in-place mode. Its self-copy rewrites
    the whole surface.
  - After a resolve without compression, the TS stays valid
    (`:933-939`).
- **Who resolves**:
  - the display flush (`etna_flush_resource`, `etnaviv_clear_blit.c:274-301`:
    `render` -> scanout resource, or the resource in place);
  - a sampler view that cannot use sampler TS (`etnaviv_texture.c:189-199`);
  - a CPU map (`etnaviv_transfer.c:355-403`);
  - a framebuffer target that cannot keep TS (`etnaviv_state.c:251-255`).
- **Sampler TS** (`etnaviv_can_use_sampler_ts`, `etnaviv_texture.c:121-159`):
  - The texture unit reads the TS itself when all of these hold: level 0's
    TS is valid, TEXTURE_TILED_READ (hwdb `REG_TextureTileStatus` 1,
    `:19076`), no compression without V4, and a view of **level 0 only**
    (`:151-156`).
  - Then TS_SAMPLER_CONFIG and the status base and clear value are set
    (`:80-115`), plus TX_CTRL's TS_ENABLE / TS_MODE / TS_INDEX
    (`etnaviv_texture_desc.c:302-307`, `:437-455`).
  - A mipmapped texture sampled over its chain is resolved instead.

### Early depth

`etna_update_zsa` (`etnaviv_state.c:992-1080`):

- `early_z_allowed` starts as `!NO_EARLY_Z` (`:1001`; true here). It is
  cleared when the first colour target is LINEAR (`:1005-1023`): "RA and PE
  disagree about the buffer layout in this mode".
- **Early test** (`:1036-1043`): depth test on, early allowed, no shader depth
  write, and stencil unmodified or written early.
- **Early write** (`:1025-1034`): RA_WRITE_DEPTH, early allowed, no alpha test,
  no depth write, no discard.
- **Encoding**:
  - `PE_DEPTH_CONFIG_EARLY_Z` follows the early test
    (`:1049`, `hw/state_3d.xml.h:935`).
  - `DISABLE_ZS` is set when nothing happens late (`:1050-1051`).
  - `RA_EARLY_DEPTH` is `0x30 | TEST_ENABLE` (`:1055-1056`,
    `hw/state_3d.xml.h:590`), plus FORWARD_Z/W, and WRITE_DISABLE unless
    the write is early (`:1058-1063`).
- `ETNA_DBG_NO_EARLY_Z` turns it off for debugging (`etnaviv_screen.c:1084-1085`).

## What the back end does today

| | the back end | code | board findings |
|---|---|---|---|
| colour layout | owned textures and renderbuffers TILED, SINGLE_BUFFER 2, or 3 for 16 bits or fewer; the window's colour and other linear storage under SINGLE_BUFFER(1), except a 4x draw's | `backend.rs` `single_buffer`, `owned_mrt`; `pe_target.rs` | |
| 64-bit targets | owned, drawn TILED in place; 128-bit ones as two 64-bit planes | `backend.rs` `hw_target_list`, `owned.rs` | gl_test 44 passed on the i.MX8MP with the 64-bit TILED shadow of that day (see the `tools/cts/log/` slices) |
| 4x colour | a renderbuffer the back end has a sample layout for (`msaa-fbo`, 32 bits a pixel or fewer, no half float): its samples are its own storage, SUPER_TILED, drawn in place and averaged only by a colour glBlitFramebuffer, straight into its destination where the resolve engine can. A 4x surface stored y-up (a pbuffer, for one): a super-tiled scratch of the sample store, resolved into linear storage. A top-down one without samples of its own: the one scratch of `ensure_msaa`, resolved the same way. The rest: `gc-tiled-storage.md` section 6 | `framebuffer::rb_ms_colour_samples`, `backend.rs` `ms_in_place`, `fbo_draw`, `emit_resolve`, `storage.rs` `read_averaged`, `gl::hooks::resolve_direct`, `ms_colour.rs`, `msaa_fbo.rs` | at the study's time the board found the scratch empty after clear and after draw (#8, `docs/notes/gc-msaa-addresses.md`) |
| depth and stencil | D24S8; SUPER_TILED, except a single-sampled window's or pbuffer's, which is row-linear | `backend.rs` `owned_depth`, `emit_pe_state`; `owned.rs` `window_depth_offset` | under SINGLE_BUFFER(1) the PE **writes depth row-linear** (gl_test 169's dump, 2026-09-30) |
| CPU readers of depth | the `read_texels` hook, by the layout | `storage.rs` `gc_read_texels`; `owned.rs` `read_depth_rect`, `read_window_depth_rect` | |
| tile status | none: PE_MEM_CONFIG 0, TS_MEM_CONFIG 0; TS_FLUSH_CACHE sent with every draw's flushes | `backend.rs` `emit_pe_state`, `emit_flushes` | |
| glClear | an RS fill where `rs_clear_of` takes it, else a quad with the clear's colour, depth and stencil | `backend.rs` `emit_rs_clear`, `emit_clear`; `rs_clear.rs` | |
| early depth | Mesa's rule for a draw into an owned target; never for a linear target, no colour target, a clear quad or a stencil test | `backend.rs` `tiled_ez`, `draw_ez`, `emit_ra_state`; `early_z.rs` | |
| sampling | owned storage with ADDRESSING TILED; linear storage with LINEAR. No copy of either | `texture.rs` `fill_descriptor`, `owned_desc.rs` | |
| GPU mipmap chain | one quad a level, drawn in place | `mipmap.rs` `gc_generate_mipmap`, `chain_owned` | |
| the RS | clear fills, the 4x resolves and averaged reads, the copies of a linear EGLImage beside depth, the flip study | `backend.rs` `emit_rs` | |

## Per-scene passes and the pixel model

Model (`imx8mp-frame-floor.md` candidate 2, `gc-slow-terrain.md` "The GPU
calibration"):

- 3.9 ns a rasterised pixel for raster, clear and PE;
- 0.6 ns an instruction a pixel for shading, 0.8 ns as the upper case;
- no term for texture-cache misses, which nothing on this part isolates.

A clear quad costs 3.9 ns a pixel of its target (an RS fill replaces it
where `rs_clear_of` takes the clear):

- 800x600: 1.87 ms;
- 1600x1200: 7.5 ms;
- 256x256: 0.26 ms.

**terrain** (pass list `gc-slow-terrain.md`, "The 52 kicks"):

- 8 clear quads, 8.5 ms:
  - the window twice (`canvas_.clear()`, glmark2 `main-loop.cpp:132`, and
    tilt_v's own, `scene-terrain/texture-renderer.cpp:57`);
  - the terrain target with its depth16 (`terrain-renderer.cpp:46-47`);
  - tilt_h;
  - the four 256x256 maps (height, normal, bloom_h, bloom_v).
- 9 passes, 5 GPU chains.
- The terrain pass shades 148 instructions a pixel with the depth test on,
  42.6 ms at full cover. Its cover times overdraw is 0.8 to 1.2.
- The height and normal maps (256x256, one level, not mipmapped:
  `scene-terrain.cpp:68-71`) are sampled by the vertex stage. That is what
  made the deleted `tiled_copy.rs` copy them every frame
  (`gc-terrain-tiled-copy.md`).

**shadow** (`scene-shadow.cpp`):

- The window clear: 1.87 ms.
- The depth pass into a 1600x1200 `GL_DEPTH_COMPONENT` texture
  (`:85-86`, `:106-113`): colour mask off, `glClear(GL_DEPTH_BUFFER_BIT)`
  (`:145-151`), then the horse (`:420-431`). The clear quad is 7.5 ms.
- At the study's time, the CPU depth resolve of all 1.92 M texels for the
  ground's sampling (`imx8mp-glmark2-gap.md` rank 1, from the non-cacheable
  reads).
- The ground, then the horse, at 800x600 (`:434-459`).

**refract** (`scene-refract.cpp`):

- The window clear: 1.87 ms.
- A 1600x1200 colour target, mipmapped (`:177-178`, `:199-210`), with a
  1600x1200 depth texture. One fused clear of both (`:254`), 7.5 ms; then
  the horse with front faces culled (`:255`, `:414-425`).
- The colour chain on the GPU: 10 levels, about 0.64 M pixels, 2.5 ms
  (`:429-430`).
- At the study's time, the CPU depth resolve of 1.92 M texels.
- The refraction pass at 800x600, sampling the depth, the colour chain and
  the image (`:432-471`).

## The gap, per feature

### (a) Tiled colour targets the texture unit samples directly

Built, as owned storage (`gc-tiled-storage.md`):

- A rendered texture is one TILED resource, 16x4 padded with HALIGN SIXTEEN
  (`etnaviv_resource.c:384-388`). Mesa makes it super-tiled (`:577-581`).
  The study recommended TILED first: the board had then drawn a TILED 64-bit
  shadow right (case 44), but never a super-tiled surface right (#8).
- A draw into it takes SINGLE_BUFFER(2) or 3 (`etnaviv_state.c:538-539`),
  which also sets the depth surface's layout for the draw.
- The CPU reads and writes it by the layout (`read_texels`, `write_texels`),
  after the kicks that write it. Mesa uses the RS for both
  (`etnaviv_transfer.c:225-232`, `:400-403`), which needs widths in 16s and
  heights in 4s (`etnaviv_rs.c:87-92` aborts otherwise) and a HALIGN that is
  not FOUR (`etnaviv_transfer.c:357-361`), and detiles smaller levels in
  software.

### (b) Tile status and fast clear

Not built. What is needed, and what Mesa would do:

- **A TS buffer per tiled colour surface and per depth surface**: 4 bits a
  128-byte tile, aligned to `0x100` (`etnaviv_resource.c:223-227`), in the
  carve-out. It is about 30 KB for 1600x1200, under 8 KB for 800x600.
- **State**:
  - PE_MEM_CONFIG's TS modes;
  - TS_MEM_CONFIG's FAST_CLEAR bits, set while the TS is valid;
  - the status, surface and clear-value registers (`etnaviv_emit.c:586-597`);
  - the AUTO_DISABLE counts (`etnaviv_rs.c:382-387`).
  - TS_FLUSH_CACHE stays where it is: every draw already sends it
    (`backend::emit_flushes`).
- **A fast-clear path.** For a full, unscissored, unmasked clear of a surface
  that has TS, record the RS TS-buffer fill (`etnaviv_rs.c:337-360`) instead
  of today's RS fill of the surface (`backend::emit_rs_clear`) or the quad.
  Scissored or masked clears stay quads, as with Mesa's state tracker
  (`etnaviv_screen.c:242`).
  - A depth clear may write the whole word when the draw has no stencil
    object. This is Mesa's X8Z24 case (`etnaviv_rs.c:449-451`); glmark2's
    depth buffers have no stencil.
  - A fused colour and depth clear becomes two TS fills.
- **Validity tracking per surface.** Valid after a fast clear. Invalid after
  a CPU write or an RS copy into it.
- **A resolve before every reader outside the PE**:
  - in place for a super-tiled surface (`etnaviv_rs.c:164-181`);
  - an RS self-copy for a TILED one (`:852-891`);
  - nothing for a single-level texture sampled through sampler TS
    (`etnaviv_texture.c:121-159`, TX_CTRL `etnaviv_texture_desc.c:302-307`).
- **The CPU readers** (`storage::gc_read_texels`) must resolve first (an RS
  pass and a `finish()`), or read the TS: a tile whose entry is the clear code
  holds the clear value (`0x1` in each nibble after a TS clear,
  `etnaviv_screen.c:884-886`). That and the tile-to-pixel map of the layout
  are board facts the probe reads. The study counted on this for a large gain
  in shadow and refract, whose depth resolve was paced by non-cacheable reads
  (`imx8mp-glmark2-gap.md` rank 1); sampling no longer reads depth on the CPU.

### (c) Early depth

Built for draws into owned targets (`backend::tiled_ez`, `early_z.rs`). The
rule is Mesa's (`etnaviv_state.c:1005-1063`):

- Early test: the depth test is on, the shader does not write depth, and
  stencil is unmodified or written early. Early write: as well as that, no
  discard. The back end is narrower: any stencil test keeps the draw late.
- Mesa also allows it with no colour target (`:1010-1023`, shadow's depth
  pass); the back end says "never" there.
- `GC_PE_DEPTH_EARLY_Z` (`emit_pe_state`) and RA_EARLY_DEPTH
  (`emit_ra_state`) come from one decision. Halves that disagreed hung gl_test
  case 3: a kick never completed (the comment on `emit_ra_state`).
- It does nothing for a linear target: Mesa itself refuses
  (`etnaviv_state.c:1018-1019`).

## The change list, in order

The study's list, with what became of each. Sizes are the study's estimates of
non-test code; gains are per frame, from the model above. Board results are
slice directories under `tools/cts/log/`; no run figure is quoted here.

A board check runs on the Armadillo-X2 (target:x2):

- `tools/board.sh x2 run`, an image built from a commit on origin/main that
  carries `gc_wdog_arm: armed`;
- results from the SNVS record and the runner's verdict line;
- ms a frame from the glmark2 F page or PERF page 0 v0
  (`imx8mp-glmark2-gap.md`, "What the record can and cannot show"), per
  scene;
- the fallback and wait counts from PERF page 4;
- the picture values in the record compared with the run before the change.

### 0. Board probe: layouts and RS rates

- **What the study asked.** A gl_test case that:
  - (i) draws one known triangle into 64x64 RGBA8 TILED and SUPER_TILED
    colour surfaces under SINGLE_BUFFER(2), and dumps the words;
  - (ii) dumps the D24S8 surface of the same draw under SINGLE_BUFFER(2),
    with and without PE_DEPTH_CONFIG_SUPER_TILED;
  - (iii) fast-clears a TILED and a super-tiled target and its depth through
    the TS, draws a corner, resolves (in place and by self-copy), compares
    with the CPU's expected image, and dumps the TS words;
  - (iv) times a 1600x1200 clear as a quad, as an RS fill and as a TS fill,
    and an 800x600 RS tiled-to-linear copy (GPU busy, PERF page 1 v3).
- **Today.** Case 246 `tsprobe` runs part (iii) with RS-only kicks
  (`ts_probe.rs`, [`gc-ts-probe.md`](gc-ts-probe.md)).
- **What it decides for the TS work**: whether TS on this part with the MMU
  off works at all. Mesa never runs it that way: the back end turns the MMU
  off (`driver/rust/src/gpu/vivante/hw.rs`), and Mesa's FAST_CLEAR gate counts
  MC20 (`etnaviv_screen.c:986-992`). Also the RS rates the gains of 4 and 6
  depend on.

### 1. Terrain's vertex-stage maps tiled (done another way)

The study proposed an RS linear-to-TILED copy into the deleted twin's memory
(about 120 lines), for a gain of 4 to 6 ms in terrain: the mid-frame
`finish()` (4.5 ms) and 1.5 MB of non-cacheable CPU traffic
(`gc-slow-terrain.md` (2), (3), rank 3). Owned maps need no copy
(`tests/gc_tiled_storage_terrain.rs`).

The RS supports a linear source and a tiled destination (stride times 4,
`etnaviv_rs.c:76-78`, `:95-102`, `:130-132`), with the flush and stall first
(`:845-850`). It fits only a width that is a multiple of 16 and a height that
is a multiple of 4 (`:87-92`), and cannot write HALIGN FOUR
(`etnaviv_transfer.c:357-361`).

### 2. Depth tiled as Mesa lays it out, under SINGLE_BUFFER(2) (done)

Owned depth is super-tiled (`owned::depth_layout`), tested and written in
place, and the CPU reads it by that layout. It gains nothing by itself; it is
the precondition for 3 and 5 on depth.

### 3. Depth TS and fast depth clear (not done)

- **What.** (b) for depth surfaces: a TS buffer per owned depth image, the TS
  state, the RS TS fill for a full depth clear (the whole word when there is
  no stencil object, `etnaviv_rs.c:449-451`, `:467`) and validity tracking.
  CPU reads and writes (`read_texels`, `write_texels`) resolve first or
  invalidate the TS.
- **Gain.**
  - terrain about 0: its depth16 clear is fused with the colour clear.
  - shadow: the study put 7.5 ms on the 1600x1200 depth clear, priced as a
    quad; "Answer in short" has the later figure.
  - The texture unit can read the TS through sampler TS, since the depth
    textures have one level (`etnaviv_texture.c:151-156`), so the fast clear
    needs no resolve for them.
- **Tests and checks.** TS words and the RS TS fill in the mock stream against
  a golden mode for a depth-only TS clear; on the X2, shadow's and refract's
  ms a frame before and after, unchanged picture values and gl_test's depth
  cases.

### 4. Colour targets tiled and sampled directly (done), with colour TS and fast clear (not done)

- **Done.** Owned colour storage is rendered, mipmapped and sampled in place.
- **Left.** (b) for those surfaces: fast colour clear; sampler TS for
  single-level views; a resolve before a chain is sampled and before the CPU
  reads.
- **Gain** of the whole step as the study's later source estimated it, against
  linear targets (`gc-slow-host-counts.md`, "Predicted effect of W7 to W9"). A
  clear of this tree can be an RS fill already (`rs_clear.rs`), so a fast
  clear removes bytes, not a job.
  - **terrain -1.3 to +3.4 ms.** Height and normal are single-level, so
    sampler TS applies and they need no resolve. The mipmapped targets need a
    resolve before their chain is sampled: about 0 (in place, super-tiled,
    fully drawn) to a full-surface TILED copy, 0 to 0.55-2.2 ms. Cache
    locality of tiled sampling is unmodelled.
  - **shadow 0.** It has no colour FBO.
  - **refract -1.9 to +7.7 ms.** The fused 1600x1200 colour and depth clear's
    15.36 MB of fills go, minus 0 to 0.96-3.8 ms for the level-0 resolve the
    chain and the refraction pass need before sampling it.

### 5. Early depth (done)

`backend::tiled_ez`; "(c) Early depth" above. The study's model
(`gc-terrain-overdraw.md`, host model):

- **terrain 0.75 to 1.6 ms a frame**: 1.9 to 3.0 % of the terrain pass's
  fragments are rejected in `make_grid`'s order (`terrain-renderer.cpp:243`),
  at 148 instructions each, cover 0.88 to 0.90, overdraw 1.02 to 1.03. That
  order already reaches the per-pixel floor. tilt_v's depth-tested
  full-screen quad gains nothing.
- **shadow 0 to 1 ms.** The depth pass shader is trivial, and the horse is
  drawn after the ground it covers.
- **refract 0 to 2 ms.** The horse's own overdraw with culling is small.

The words are compared with Mesa's in `tests/gc_tiled_ez_golden.rs`.

### 6. The window tiled, resolved to linear at the swap (not done, optional)

- **What.** The EGL window's draws go to a tiled shadow with TS. At the swap,
  an RS resolve into the linear buffer the present copies or scans
  (`etna_flush_resource`, `etnaviv_clear_blit.c:274-301`), ordered before the
  present.
- **Size.** About 150 lines: `backend.rs`, plus the EGL swap and the board
  present.
- **Gain.**
  - terrain about 2 ms: the two window clears, 3.7 ms, minus a 1.92 MB RS
    copy (step 0 measures it). Early depth also becomes possible on window
    draws.
  - shadow 0 to 1 ms, refract 0 to 1 ms: one window clear minus the copy.
- **Risk.** The highest of all:
  - the LCDIF must never scan a buffer being written (`imx8mp-frame-floor.md`,
    #923);
  - the resolve must complete before the copy or the scan.
- **Host tests.**
  - the swap stream ends with the RS resolve after the last draw;
  - `glReadPixels` on the window reads resolved pixels.
- **Board check.**
  - every glmark2 scene's picture value and ms a frame on the X2;
  - the Slint and cluster rows' pictures if they are in the X2 set.

## Risks

- **The PE's output for the display.** The window stays linear until
  change 6. Changes 1 to 5 leave the present path (`board_show`, the LCDIF)
  unchanged.
- **One SINGLE_BUFFER switch for all surfaces** (`etnaviv_state.c:532-535`).
  - A depth surface has one layout, so a linear colour target beside it
    cannot be drawn in its rows (`gc-tiled-storage.md` section 6, the linear
    EGLImage).
  - A draw with several colour targets mixing linear and tiled cannot be
    programmed: `RT_CONFIG` has SUPER_TILED bits (`src/vivante/regs.rs`),
    which a 4x draw of several targets in place sets (`emit_pe_state`; no
    board has run them yet), but no bit that tells TILED from LINEAR. The
    back end refuses such a draw (`owned_target_refusal`).
- **Super-tiled PE writes had not worked on this board** when the study was
  written (#8's empty 4x scratch), while a TILED surface had (gl_test 44 with
  the 64-bit TILED shadow of that day). That is why owned colour is TILED.
  TILED has no in-place resolve (`etnaviv_rs.c:171`). Its resolves are full
  self-copies, which reduces the gains of change 4.
- **CPU readers of rendered textures** must not see stale or tiled bytes.
  They go through `read_texels`, which waits for the kicks that write the
  texture and untiles (`gc-tiled-storage.md` section 6, "Path by path", with
  the tests). With TS they also need a resolve.
- **RS limits.** Widths in 16s and heights in 4s, or the RS hangs or
  scribbles (`etnaviv_rs.c:87-92`), and no HALIGN_FOUR
  (`etnaviv_transfer.c:357-361`). Small mipmap levels and odd sizes need
  another path.
- **TS cache coherence.**
  - Flush COLOR and DEPTH and stall RA on PE before an RS clear or resolve
    (`etnaviv_rs.c:515-519`, `:845-850`).
  - Flush the TS cache before any TS reconfiguration
    (`etnaviv_emit.c:294-297`, `etnaviv_rs.c:545-546`, `:860-861`).
  - A wrong order shows up as stale tiles in a later frame, not as an error.
- **TS with the MMU off.** This is not a configuration Mesa runs on this
  part. The probe (step 0, (iii)) must show a TS clear and resolve landing
  at the addresses the back end gives.
- **Carve-out.** The TS buffers are small (30 KB at 1600x1200).

## What this note does not settle

- Every gain is a model figure until an X2 measurement replaces it.
- Shadow's and refract's per-pass instruction counts, and the horse's cover
  in the 1600x1200 depth targets, are item bd-shadow-refract's.
- Whether the noise shader's 840 instructions are ours or would also be
  Mesa's (`gc-slow-terrain.md` rank 1 (b)) is outside this study, and is
  worth more than any change here.
