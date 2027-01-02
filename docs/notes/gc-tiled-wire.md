<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GC7000: wiring tiled targets, tile status, fast clear and early depth into the back end (design)

> Removed code: `src/vivante/tiled_copy.rs`, the derived tiled twin, is deleted
> (issue #24). What this note says of it, `tiled_copy::` names included, is
> history: a `tiled_copy` item, caller or test below is not work to do
> ("Owned storage" near the end, and `gc-tiled-storage.md` section 6). Its
> tests are deleted too: `tests/gc_tiled_copy_reuse.rs`, whose checks for owned
> storage are `tests/gc_tiled_storage_reuse.rs`, and `tests/gc_tiled_sample.rs`
> (W10), which has no successor. Where the text below names either file, it is
> history.
>
> Removed code: `src/vivante/tiled_rt.rs`, the 32-bit tiled shadow of W4 with
> the tile-status tables of W7 to W9, is deleted with its knob `gc_tiled_rt`
> (`gc_debug_set_tiled_rt`), `backend_tests_tiled_rt.rs` and the functions of
> `backend.rs` that served it (`tiled_rt_spec`, `tiled_rt_enter`,
> `trt_ts_clear`, the `ds_ts_*` family, `depth_only_tiled`, `depth_only_arm`;
> issue #24). What this note says of them, the "Status" sections included, is
> history. What stays: an owned target drawn in place with early depth
> (`backend::owned_takes`, `tiled_ez`), SINGLE_BUFFER 2 for a draw with only a
> super-tiled depth surface (`backend::depth_only_super`), and the pure word
> builders of `rs_clear.rs` and `ts.rs`. The external-image draw calls
> `rs_clear::copy_in` and `rs_clear::swap_resolve`; only the tile-status
> builders have no caller in a draw (the probe `ts_probe.rs` uses `ts.rs`).
>
> Today: a colour texture or single-sample colour renderbuffer the library
> allocates is owned TILED storage, its depth is owned SUPER_TILED storage,
> and a draw into it takes early depth by Mesa's rule, with no knob
> (`backend::tiled_ez`). The window stays linear. Owned targets have no tile
> status ("Owned storage" near the end).
>
> Deleted too (issue #24): `src/vivante/ds_cache.rs` (W3's surfaces and their
> layouts; every depth/stencil image is its GL object's own owned resource),
> `src/vivante/wide_target.rs` (the 64-bit shadow W1 to W5 generalise; such a
> target is owned and drawn in place), `src/vivante/depth_sample.rs` (the
> depth view of W12 and W12a) and the knob-only code of W10 (`gc_tiled_sample`)
> and W11 (`gc_tiled_chain`). So are the tests of all of these, among them
> `tests/gc_tiled_rt.rs`, `gc_tiled_chain.rs`, `gc_tiled_chain_wire.rs`,
> `gc_scene_kicks_tiled.rs`, `gc_scene_kicks_tiled_rt.rs`,
> `gc_depth_view_tiled_rt.rs` and `gc_resolve_wait_kick.rs`. What this note
> says of them is history.

Plan #328, item tiled-wire-design (issue #1204). Design only: no code was
changed and no board was run. It turns steps 2 to 5 of
`docs/notes/gc-tiled-targets.md` ("The change list") and rank 1(a) of
`docs/notes/gc-slow-terrain.md` into fix items. Each item is meant to take
about 2 hours or less. They are listed in order.

Sources:

- **The back end** as of `723a75c8`, with every `file:line` re-pointed on
  2026-12-03 to the integration tip `084c39fd2` (a name beside a line is the
  thing to grep if the line has moved again; the rows of "What exists today"
  still describe `723a75c8`, at the tip's lines). Items that are running now will move the lines: tiled-copy-rs
  (`backend.rs`, `tiled_copy.rs`, `texture.rs`), resolve-wide (`ds_cache.rs`),
  mip-one-kick (`mipmap.rs`). The function names stay valid. Two rule texts
  were corrected against the built code and cite the tree as it stands, and
  say so at their head: W5's early-depth rule and W10's sampler words.
- **The three pure modules**: `src/vivante/layout.rs`, `ts.rs` and
  `early_z.rs` (items gc-layout, gc-ts-words, gc-early-z). They are **not on
  the integration tip** this note was written from. No `src/vivante/layout.rs`
  exists, `src/vivante/mod.rs` did not name them, and the remote could
  not be reached from this host. So this note uses the contracts in
  "The interfaces this design assumes", and the items adapt to the names that
  get merged. Joining them to the module tree is item gc-groundwork-mod.
- **Mesa 26.2.1** etnaviv, read from
  `$CONNECTED_DEPS_DIR/mesa-pan/mesa-26.2.1`. File names are as in
  `gc-tiled-targets.md` ("Sources"). Register names are from
  `driver/src/vivante/hw/state_3d.xml.h` (the in-tree copy).
- **Golden streams**: `tools/vivante/cs_golden.c`, `tools/vivante/README.md`
  ("The golden command stream"). Item ts-golden adds a mode for a tiled,
  TS-cleared target. It is in review and not on this tip, so this note calls
  it "the ts-golden mode".

## Status (plan #355, 2026-11-12): W1 to W5 built on the host, behind `gc_tiled_rt`

**History: the knob and what it switched are deleted (issue #24; head of the
note).** At that date W1 to W5 were in the tree, behind the knob `gc_tiled_rt` (`gc_debug_set_tiled_rt`,
`test-knobs`, default off; gl_test and glmark2 set it with
`CONFIG_GL_TEST_GC_TILED_RT` and `CONFIG_GLMARK2_GC_TILED_RT`). With the knob
off every stream is today's. The X2 has run them since: the slices are named
in "What the X2 slices say" below, and `x2-glmark2-slow-scenes.md` holds the
method.

| item | where | host test |
|---|---|---|
| W1 registers | `regs.rs` (the `GC_TS_*`, RS, `PE_MEM_CONFIG` and `TX_CTRL` bits) | `regs::mesa_header::ts_rs_consts_match_state_3d` |
| W2 one RS emitter | `backend.rs` `emit_rs` and `RsBlit` already served the resolve, the flip study and `tiled_copy`; the shadow's tile-in and copy back are its fourth and fifth callers (`tiled_rt::tile_in`, `untile`) | `tiled_rt::tests`, the RS interpreter of `backend_tests_tiled_rt.rs` |
| W3 depth layouts | `ds_cache.rs` `Surface::layout`, `select_in`, `layout_free`, `pe_private` | `a_depth_surface_keeps_its_layout_while_it_holds_contents` and the three after it |
| W4 shadows | `tiled_rt.rs`, `backend.rs` `tiled_rt_spec`, `tiled_rt_enter`, `frame_submit` | `a_depth_tested_draw_renders_into_a_tiled_shadow_the_rs_copies_back` and the five after it |
| W5 early depth | `backend.rs` `tiled_ez`, `draw_ez`, `emit_pe_state`, `emit_ra_state`, `pe_key` | `a_draw_into_a_tiled_shadow_takes_early_depth_and_nothing_else_does` |
| the three scenes | glmark2's terrain, shadow and refract on the `gc_scene_kicks` harness, off and on | `tests/gc_scene_kicks_tiled_rt.rs` |

What the scene harness counts with the knob on (2026-11-14, `dfce5988`; a
host count, not a board measurement):

- **terrain**: two draws a frame take the shadow and early depth, the terrain
  pass (it opens with a whole colour clear: no tile-in) and the overlay
  blended into the same target (one tile-in). Each pass ends with its copy
  back: 3 RS jobs a frame more, and the same kicks, waits, `finish()` calls,
  CPU copies and depth resolves as off.
- **shadow and refract**: their offscreen depth is a depth texture the next
  pass samples, so it is not private to the pixel engine
  (`ds_cache::pe_private`) and no shadow draw qualifies; the window's draws
  do not either. Since W12a's no-colour arm (`backend::depth_only_tiled`,
  `ds_cache::depth_only_tiled_ok`), shadow's depth pass, which has no colour
  target, draws into a super-tiled depth surface with early depth, and the
  window's draws sample it in place in dtpu modes 1 and 4
  (`depth_sample::tiled_view_binding`): one early-depth draw a frame more,
  no RS job, kick or wait. Refract's distance pass has a colour target and
  a depth texture: since W12a's shadow arm (`ds_cache::shadow_depth_tiled_ok`
  in `tiled_rt_spec`) it renders into a tiled colour shadow over a
  super-tiled depth texture with early depth, its span ending with a copy
  back, with no depth TS on the depth texture. The texture unit reading a PE-written super-tiled
  D24S8 surface is W12's open board question (the TS half is answered,
  "W12" below; the texture unit's read is not).

Where the code differs from the design below:

- **The RS strides.** A TILED side's stride is its row stride times 4 with
  SOURCE_TILED or DEST_TILED in RS_CONFIG, and **no** `TILING` bit: Mesa sets
  that bit for a super-tiled side only (`etna_compile_rs_state`,
  `etnaviv_rs.c:84-132`, read in Mesa 26.2.1), as `tiled_copy.rs` already does.
  The W4 text above says `| TILING`.
- **One round trip a stream, no cross-kick state.** The note keeps a shadow
  in step with the storage across kicks (`InStep | ShadowNewer | StorageNewer`)
  and tiles in only after a CPU write, through a `storage_current` hook in the
  GL core. The code tracks one shadow in the open stream (`tiled_rt::Track`:
  `Active`, `InStep`), tiles in with the RS at the first shadow draw of a
  stream unless that draw opens with a whole colour clear, copies back at the
  stream's end or before the first draw that takes no shadow, and forgets it
  at the kick. That costs one more RS copy a stream when the draw does not
  clear, and needs no GL-core change: the board has to say whether the cost
  matters (session A).
- **The room for the copy back** is reserved (`tiled_rt::RESERVE_WORDS`, taken
  from the stream's capacity while a shadow is `Active`, as the occlusion
  query's suspend does), so a full stream cannot lose it.
- **An RS clear into the shadow** fills the shadow's whole (exact) size; the
  colour clear stays the RS fill and only the address and stride change.
- **A depth surface keeps its layout while a plane holds contents.** A draw
  that wants the other layout is refused with `-ENOTSUP` and a line
  (`ds_cache::select_in`); a whole clear's value is layout-free. A shadow
  draw whose depth is live and linear is drawn as before. This is the cost
  of W3's "a non-private surface keeps Linear" without a conversion: an
  application that alternates one depth renderbuffer between a shadow draw
  and a draw that cannot take a shadow, without clearing it, is refused.
- **Discard keeps the test early.** Mesa's rule (`etna_update_zsa`) for a
  program that discards is an early test and a late write; the host test pins
  that, not "no early depth at all" (`early_z.rs:146`, `:155`; W5).
- **A stencil test never reaches the rule.** `tiled_ez` keeps today's "never"
  for any draw whose stencil test is on, KEEP ops or not (`tiled_ez`, `backend.rs:1055`);
  the rule itself is not that strict -- Mesa takes a non-KEEP stencil early,
  and only a discard makes it both-late (W5, the rule's fourth bullet).
- **The TEXKILL scan** is not cached by code address (the `DiscardCache` of
  `shader.rs` stays unused): a scan is one pass over the program words per
  shadow draw, and a stale answer after a program's memory is reused would
  render wrongly.

## Status at `084c39fd2` (2026-12-03): what of W10 to W12a and C5 is landed

**History.** W10, W11, W12a and the knob `gc_tiled_rt` are deleted since
(issue #24), and so are the tests this section cites for them; the present
tense below is of 2026-12-03. Everything below was behind a knob that
defaulted to **off**; with every knob off the streams were those of that day. The counts are host counts from the stand-in
OSAL of `tests/gc_scene_kicks_tiled.rs` and `tests/gc_tiled_chain_wire.rs`
(warm frame, the most over frames 3..=6), not board measurements. The X2 slices of `gc_tiled_rt` are named in "What the
X2 slices say" below.

| item | landed | knob (default) | host counts and tests |
|---|---|---|---|
| W10, a single-level shadow sampled directly | `524344221` (groundwork: `ae54c4812`, the Vivante arm of `backend::storage_current`, `vivante::storage::gc_storage_current`) | `gc_tiled_sample`, `gc_debug_set_tiled_sample` (off; acts only with `gc_tiled_rt` on) | Terrain with rt + sample: RS 3 tile-in, 2 copy back, 9 other = 14, the same as rt alone (`gc_scene_kicks_tiled.rs:247`): sampling directly does not remove terrain's copy backs, which end the shadow's span at each of its two chains (plan #355's `terrain-copyback-cause`; the test header does not trace the `Sampled` path). Shadow: no colour shadow, nothing to sample (`:275`); refract's shadow (W12a's shadow arm) keeps its copy back, its colour texture being mipmapped (`:299`). The knob, its code and its stream tests (`tests/gc_tiled_sample.rs`) are deleted (issue #24). |
| C5, the mipmap chain in the open kick (`gc-kick-continue.md`) | `b83a1add8`; made a `test-knobs` C knob a board image can set by `a9653e46b` | `gc_chain_open_kick`, `gc_debug_set_chain_open_kick` (off) | Terrain 11 kicks to 1 and its 11 waits to 0 (`tests/gc_chain_open_kick.rs:110`); shadow 2 to 2 (`:116`); refract 3 to 2 kicks (`:124`). With rt + sample + C5 on, terrain's RS is 2 tile-in, 2 copy back, 9 other = **13** (`gc_scene_kicks_tiled.rs:248`; one tile-in less than without C5, the copy backs stay), refract 4 RS fills and 12 draws as before (`:300`). |
| W11, a tiled mip chain for a sampled texture | `8ba73f258` (the pure layout `tex_layout::tiled_chain` and the CPU untile: `71f861def`, tests `tests/gc_tiled_chain.rs:31`, `:68`, `:93`, `:127`) | Deleted since, with the knob, `tests/gc_tiled_chain.rs` and `gc_tiled_chain_wire.rs` (issue #24). Then: `gc_tiled_chain`, `gc_debug_set_tiled_chain` (off; needs `gc_tiled_rt` and `gc_tiled_sample`; alone it changes nothing) | Terrain with rt + sample + chain (C5 on or off): RS 2 tile-in, **0 copy back**, 9 other = 11, no CPU copy, wait or finish added (`tests/gc_tiled_chain_wire.rs:104`); knob off and chain alone are today's 2 / 0 / 9 (`:90`); shadow does not move, and refract's copy back (W12a's shadow arm) goes as terrain's do (`:123`). |
| W12 and W12a, depth textures tiled | W12a groundwork `9f77146da` (`ds_cache` resolves and seeds a `SuperTiled` surface through `depth_format`; `ds_cache.rs` and `depth_format.rs` are deleted since); the no-colour arm `44d81e41f` | `gc_tiled_rt` (off) | Shadow's depth pass takes the super-tiled depth surface and early depth: 1 draw in each of the tiled-shadow and early-depth columns, kicks, waits and RS jobs as off (`gc_scene_kicks_tiled.rs:274`, `:310`; `tests/gc_tiled_rt.rs:1032`). **The shadow arm** (item w12a-depth-tiled, behind `gc_tiled_rt`): `tiled_rt_spec` takes a depth texture as well as a PE-private depth (`ds_cache::shadow_depth_tiled_ok`), so refract's distance pass renders into a tiled colour shadow over a super-tiled depth texture with early depth, its span ending with a copy back, and no kick or wait added; the depth texture gets no depth TS (`backend::ds_fast_clear_of`; W12b's). The window samples it in place in dtpu modes 1 and 4; the other modes take the CPU resolve through `layout::depth_offset` (`tests/gc_tiled_rt.rs` `w12a_*`, `tests/gc_scene_kicks_tiled.rs` refract). |
| W7, TS buffer of a shadow colour surface | item w7-ts-color | `gc_tiled_rt` (off) | Wired: each W4 shadow carries a 128B TILED TS buffer, never valid. Tests: `tests/gc_tiled_rt.rs` (`w7_*`), `tests/gc_tiled_ez_golden.rs`, `tests/gc_ts_words.rs`, `tests/gc_ts_sizes.rs`. |
| W8, TS fast colour clear and the TS-sourced resolve | item w8-ts-pe-update | `gc_tiled_rt` (off) | Wired: the PE updates the TS on a draw, with `AUTO_DISABLE`. Tests: `tests/gc_tiled_rt.rs`, `tests/gc_ts_fast_clear.rs`, `tests/gc_ts_resolve_interp.rs`, `tests/gc_scene_kicks_tiled.rs`. |
| W9, depth TS and fast depth clear of PE-private depth | item w9-ts-depth | `gc_tiled_rt` (off) | Wired on the host: the depth fast clear and the in-place resolve. Tests: `tests/gc_tiled_rt.rs`, `tests/gc_ts_fast_clear.rs`, `tests/gc_ts_resolve_interp.rs`. No probe selector covers the depth TS. |
| W12a, SuperTiled depth textures for shadow draws | item w12a-depth-tiled (after super-order-depth) | `gc_tiled_rt` (off) | Wired: refract's distance pass takes a tiled colour shadow over a super-tiled depth texture. Tests: `tests/gc_tiled_rt.rs` (`w12a_*`), `tests/gc_depth_super_order.rs`, `tests/gc_depth_view_tiled_rt.rs`, `tests/gc_scene_kicks_tiled.rs`. |
| W12b, the TS-aware CPU depth read | `25674e9c8` (`depth_format::read_super_tiled_ts`), tests `6a3f36a5f` | none: never wired; the read and its tests are deleted since (issue #24) | Was bit-exact against the full read on synthetic and seeded random tile status (`tests/gc_depth_format_ts.rs:162`, `tests/gc_depth_format_ts_props.rs:102`). Needs W9's depth TS and the unanswered probe gate (W12's "Gate answer"). |

Terrain's RS total by knob setting (tile-in / copy back / other), from the
tests above:

| knobs | RS tile-in | copy back | other | total |
|---|---|---|---|---|
| none | 2 | 0 | 9 | 11 |
| `gc_tiled_rt`, or + `gc_tiled_sample` | 3 | 2 | 9 | 14 |
| + `gc_chain_open_kick` (all three) | 2 | 2 | 9 | 13 |
| + `gc_tiled_chain` (rt + sample + chain, C5 on or off) | 2 | 0 | 9 | 11 |

So terrain keeps two copy backs with `gc_tiled_rt`, with `gc_tiled_sample` and
with C5 (14, or 13 with C5); only W11's `gc_tiled_chain` removes them. Shadow
is the same in every setting but for its depth-only draw (W12a's no-colour
arm); refract gains its tiled shadow draw and copy back with `gc_tiled_rt`
(W12a's shadow arm), the copy back going with `gc_tiled_chain`, and C5's
kick. At that date W7 to W9 and W12a were wired behind `gc_tiled_rt`, then
default off, and W6 (the knob on by default) waited for plan #351's
i.MX8MP dEQP-GLES2 board run.

### What the X2 slices say

The knob does not make the slow scenes faster by itself. The figures stay in
the slices; this is what they show, in words.

- **Terrain** is held by the CPU waiting on GPU kicks, not by fragment work
  or by anything the tiled targets remove (the host pin is
  `tests/gc_chain_open_kick.rs`). With the knob on at one screen buffer
  (`tools/cts/log/2026-12-21-x2-glmark2-722a5b08-ab-ts/`) terrain did not
  move measurably. At 3 screen buffers with W12a
  (`tools/cts/log/2026-12-23-x2-glmark2-ed0102cf-abw12a/`) it barely moves,
  and its knob-on picture is wrong; that defect is open and waits for plan
  #351's board run.
- **Shadow and refract** are held by the display at one screen buffer (the
  `ab-ts` slice): the knob cannot show there. At 3 screen buffers with W12a
  (the `abw12a` slice), refract is faster with a matching picture and shadow
  is slightly faster.
- **chain_open_kick** (`gc_debug_set_chain_open_kick`, the mipmap chain stays
  in the open kick) is its own knob and was run off and on in one boot, at
  3 screen buffers with `gc_tiled_rt` left off in both arms
  (`tools/cts/log/2026-12-24-x2-glmark2-d540dd94-abchain/`, read its
  `README.md` and `cases.tsv`). Terrain: the kick waits leave the frame, out
  of the GL calls and into the swap, and the frame is then held by GPU time:
  the whole frame barely moves and the GPU time is about the same in both
  arms. Shadow and refract do not change beyond noise (refract's GL time
  moves to the swap). The pictures match in all three scenes. The verdict
  line, as the slice README states it: `board.sh x2 gm-abchain rc=5
  verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none
  resets=unread record=absent back_after=?s (kexec-dev: a development run,
  never a row)`. Both arms are console-green by the README's reading (the
  `not_back` is the lease key lost in the board's tmpfs after the reset). The
  W6 decision stays open: it is ordered after plan #351.
- **Tile status with the MMU off** is answered: the set-up is MMUv2 with the
  carve-out identity-mapped, and the colour TS works (`gc-ts-probe.md`). The
  PE updating the TS (W8) and the depth TS (W9) were drawn in those two
  slices; W9's own check is not a probe selector.

## Answer in short

History: the answer as designed, for the tiled shadows that are deleted
(issue #24); "Owned storage" near the end says what the tree does.

- **Early depth reaches terrain soonest, and with the least risk, through items
  W1 to W5.**
  - Terrain's 148-instruction pass (`gc-slow-terrain.md`, "The 52 kicks")
    renders into a 32-bit **TILED shadow** of the terrain target, under
    SINGLE_BUFFER(2). The shadow is the 64-bit `wide_target.rs` mechanism
    generalised to 32-bit pixels.
  - The same stream then copies the shadow back into the GL core's linear
    storage with the resolve engine (RS), in `frame_submit`, where the 4x
    MSAA resolve already sits (`frame_submit`, the `ms_dest_gpu != 0` block, `backend.rs:3264`).
  - Every reader downstream is unchanged: the mipmap chain, the overlay,
    tilt_h's sampling, `tiled_copy`, glReadPixels and the CPU readers. Each
    already waits for the render's kick, and that kick holds the copy back.
  - Terrain's depth is a renderbuffer that no CPU code ever reads
    (`gc-slow-terrain.md` (2): "Terrain's depth is a renderbuffer and is never
    sampled"). Its layout under SINGLE_BUFFER(2) therefore only has to agree
    between the PE and the rasteriser (RA). It is set super-tiled, as Mesa
    sets every depth surface (`etnaviv_resource.c:572-576`). The 64x64-padded
    allocation (`ds_cache.rs:367-368`) already fits that layout.
  - Early depth is then Mesa's rule (`early_z.rs`), applied only to draws into
    such a shadow.
  - Gain: terrain 0.75 to 1.6 ms a frame (`gc-terrain-overdraw.md`: 2.5 % of
    the fragments). Cost: three 800x600 RS copies, +0.7 to +3 ms on the host
    model (`gc-slow-host-counts.md`), at a rate nobody has measured.
- **Tile status (TS) and fast clear come after that (W7 to W9), behind the
  board probe.** The probe is item gt-tiled-probe (`gc-tiled-targets.md`
  step 0 (iii)): it shows whether TS works in the back end's GPU address
  set-up. **Answered on the Armadillo-X2: yes** (`gc-ts-probe.md`, "Result
  (item x2-ts-probe-c)"). The set-up is MMUv2 on with the carve-out
  identity-mapped, not "MMU off" as this note first said.
  - W8 fast-clears the colour of shadow targets.
  - W9 fast-clears the depth of PE-private depth surfaces. No CPU code reads
    those, so W9 needs no TS-aware CPU reader.
- **Direct sampling, tiled chains and depth textures (W10 to W12) are where the
  CPU readers start to matter.** Shadow's and refract's 30 to 150 ms
  (TS-aware depth resolve) is W12. It depends on the probe's depth dump and on
  depth-sample-design: if the texture unit samples D24S8, the CPU resolve goes
  away.
- **What it shares with plan #310** is in "Plan #310". In short:
  - `format_words` and `build_descriptor` in `texture.rs`;
  - `pe_color_format` and the RS-format choice in `backend.rs`;
  - `tiled_copy::wide_texels`;
  - one GL-core line in `src/backend.rs` `storage_current`.

  The GL core's texture classes are not touched.

## The interfaces this design assumes

Each item names the function it calls. The names and shapes below are what the
wiring needs. If the merged modules differ, the items take the merged names.

`layout.rs` (item gc-layout):

- `enum Layout { Linear, Tiled, SuperTiled }`. `Tiled` is 4x4 tiles,
  row-major, the layout of `wide_target::tiled_offset_bpp` (`wide_target.rs:205`) and `tiled_copy::tiled_offset` (`tiled_copy.rs:265`).
  `SuperTiled` is the 64x64 super-tile of a CACHE128B256BPERLINE core
  (`SUPER_TILED_NEW`, `regs.rs:519-520`).
- `padded(layout, w, h) -> (u32, u32)`: 16x4 for `Tiled` with RS alignment
  (`wide_target::padded`, `wide_target.rs:153`), 64x64 for `SuperTiled`, `(w, h)` for `Linear`.
- `offset(layout, x, y, padded_w, bpp) -> usize`: the byte offset of a pixel.
- `pe_stride(layout, padded_w, bpp) -> u32` (Mesa's `level->stride`) and
  `rs_stride(layout, stride) -> u32`. A tiled RS stride is the stride times 4,
  ORed with `TILING` and, for `SuperTiled`, `SUPER_TILED_NEW`
  (`emit_resolve`'s comment on a tiled source's stride, `backend.rs:1693`).

`ts.rs` (item gc-ts-words):

- `ts_bytes(surface_bytes) -> usize`: one 4-bit entry per 128-byte tile,
  aligned to `0x100` (`etnaviv_resource.c:205-227`). That is 30 KB for
  1600x1200 x 4.
- `TS_CLEAR_WORD = 0x1111_1111` (`etnaviv_screen.c:884-886`).
- `ts_fill_rect(ts_bytes) -> (16, align4(ts_bytes / 0x40))`: the RS window of
  the TS fill (`etnaviv_rs.c:337-360`).
- `auto_disable_count(padded_w, padded_h) = padded_w * padded_h / 16`
  (`etnaviv_rs.c:382-387`, `:470-475`).
- `color_clear_value(surf_format, rgba) -> u32` and
  `depth_clear_value(depth, stencil, has_stencil) -> u32`. The second gives the
  D24S8 word, `0xffffff00` for 1.0 and stencil 0 (`tools/vivante/README.md`,
  mode 8).
- `whole_word_clear(do_depth, do_stencil, has_stencil_object) -> bool`.
  Mesa's TS condition is `new_clear_bits == 0xffff` (`etnaviv_rs.c:467`). With
  no stencil object, a depth clear counts as Mesa's X8Z24 case (`:449-451`).

`early_z.rs` (item gc-early-z):

- `decide(EarlyZIn) -> EarlyZ { test: bool, write: bool, disable_zs: bool }`.
  The input fields are:
  - `target_linear`, `has_colour`;
  - `depth_test`, `depth_write`, `stencil_late`;
  - `shader_writes_depth`, `shader_discards`.

  This is `etna_update_zsa`, `etnaviv_state.c:992-1080`.
- `pe_bits(&EarlyZ) -> u32`: `GC_PE_DEPTH_EARLY_Z` (`regs.rs:422`), and
  `GC_PE_DEPTH_DISABLE_ZS` when nothing happens late.
- `ra_word(&EarlyZ) -> u32`: `GC_RA_EARLY_DEPTH_BASE | FORWARD_Z | FORWARD_W`,
  plus `TEST_ENABLE` when `test`, plus `WRITE_DISABLE` unless `write`
  (`regs.rs:338-344`, `etnaviv_state.c:1055-1063`).

## What exists today, in one table

History: "today" is `723a75c8`. `wide_target.rs`, `ds_cache.rs` and
`tiled_copy.rs` of this table are deleted since (issue #24), and owned
targets are tiled and take early depth since ("Owned storage" near the end).

| piece | where (723a75c8) | what it does now |
|---|---|---|
| SINGLE_BUFFER choice | `backend.rs:1107-1119` `single_buffer` | 2 for a 64-bit shadow, else 1 (or the opt-in MSAA value) |
| colour surface words | `backend.rs:2475` `emit_pe_state` (format, stride), `:2566-2582` (pipe addresses), `:2585-2596` (PE_LOGIC_OP) | linear at the GL core's pitch; the 64-bit shadow at `wide_target::stride`; `wide_target::bind` is called from inside the PE writer (`:2502`) |
| depth words | `backend.rs:2324-2353` | D24S8, no `SUPER_TILED` bit, so the PE writes the surface row-linear (case 169, `:2318-2322`) |
| TS words | `backend.rs:2602-2603`, `vivante/texture.rs:776` (`write_sampler`), `backend.rs:2650` | `PE_MEM_CONFIG` 0, `TS_MEM_CONFIG` 0, `TX_CTRL` 0, `TS_FLUSH_CACHE` with every draw's flushes |
| early depth | `backend.rs:2621` `emit_ra_state` | never: `WRITE_DISABLE` always, no `TEST_ENABLE`, no `PE_DEPTH_CONFIG_EARLY_Z` |
| clear | `backend.rs:3479-3526` `emit_clear`, from `record` `:4608` | a full-target quad, fused in front of the draw |
| RS | `backend.rs:1587` `emit_rs_copy` (flip study), `:1657` `emit_resolve` (4x MSAA, from `frame_submit` `:3232`, the block at `:3264`) | linear to linear, and super-tiled to linear with downsample |
| 64-bit shadow | `wide_target.rs` (`prepare` `:424`, `tile_in` `:519`, `bind` `:548`, `retire` `:617`, `released` `:660`); called from `draw_one` `backend.rs:4206-4209`, `finish` `:4717`, `gc_finish_previous` `:4751`, `kick_pending_retired` `:4787-4792` (all through `retire_wide_targets`, `:4833`) | CPU tile-in before the first draw, CPU untile when the kick retires |
| depth surfaces | `ds_cache.rs` (`Surface` `:88`, `select` `:334`, `copy_plane` `:577`, `seed_depth` `:787`, `resolve_depth` `:906`) | one D24S8 surface a (depth, stencil) pair, 64-aligned, row-linear, no TS (`:20-25`) |
| tiled sampling copies | `tiled_copy.rs` (`wanted` `:141`, `wanted_vs` `:197`, `refresh` `:462`, `lookup` `:640`) | 4x4 CPU copies for layered, 64/128-bit and vertex-stage textures |
| descriptor | `vivante/texture.rs:349` `format_words` (ADDRESSING `:371`, HALIGN 0 `:403`), `:411` `build_descriptor` (LINEAR_STRIDE `:532`, level addresses `:595`) | linear, or the tiled copy at HALIGN FOUR |
| GPU mipmap | `mipmap.rs:162` `record_level`, `:611` `chain_gpu` | one linear quad a level into the GL core's storage |
| state dedup | `backend.rs:2868` `pe_key`, `dedup.rs:87` `ROOM` | the PE group is keyed; `pe_key` returns false for a 64-bit shadow draw because `bind` runs inside the writer |
| GL-core hooks | `src/backend.rs:2229` `storage_current` (V3D arm only at that commit; the GC arm landed with W10, `vivante::storage::gc_storage_current`), called by `src/gl/texture.rs:991-996` `storage_back` from `settle_texture` `:1024` (every CPU write) and `src/gl/framebuffer.rs:3454` `gpu_idle_for_cpu` (glReadPixels, glCopyTex*, blits) | the V3D's lazy raster store; nothing for the GC at that commit (since W10 and W11 `vivante::storage::gc_storage_current` writes a tiled shadow or chain back) |

The CPU readers of render targets, and what each one waits for:

- **glReadPixels and glCopyTexImage2D**: `read_pixels_sync` →
  `gpu_idle_for_cpu` (`src/gl/framebuffer.rs:3361`, `:3435-3454`). This calls
  `backend::finish` (all four slots, `backend.rs:4717`) and then
  `storage_back`.
- **The depth resolve**: `src/gl/texture.rs:779-823` `resolve_depth` waits for
  the render's kick (`:795`), then `gc_depth_resolve` (`backend.rs:4473`)
  calls `ds_cache::resolve_depth`. glBlitFramebuffer's depth reaches the same
  function through `src/gl/blit.rs:1078`.
- **`tiled_copy::refresh`** waits for the target's kick, or a chain's kicks,
  with `finish()` (`tiled_copy::refresh`, `tiled_copy.rs:478`). It then reads the linear storage
  on the CPU (`:549`).
- **The CPU mipmap filter and `gc_return_mipmap_chain`** (`mipmap.rs:780`)
  wait for the chain's fence.
- **The window copy at present**: `eglSwapBuffers` →
  `finish`/`finish_previous` (`src/gl/egl.rs:2413`) → `swap_window_buffers`
  (`:2325`) → the board's `board_show`. The window stays linear in every item
  except W13.

## The fix items, in order

History: these items are not work to do as written. The code W1 to W12a
built on (`gc_tiled_rt`, `ds_cache.rs`, the shadows) is deleted (issue #24);
`gc-tiled-storage.md` section 6 says what the tree does.

Every item:

- ends with the pull request's CI gate on the current tip;
- runs `src/vivante/backend_tests.rs`'s rig with `dedup::set_verify(true)`, the
  `host-test` default, so that a missing input in a key shows up as a test
  failure;
- keeps every existing stream byte-identical when its knob is off.

Board checks are on the Armadillo-X2 only, under plan #323's rules
(`gc-tiled-targets.md`, "The change list"). They are listed as checks for the
item x2-gm-after; no item here runs the board.

The host tests take Mesa's words from the golden modes, by number. The tree
keeps no golden fixtures: tests such as `backend_tests.rs:2611`, `:2939` and
`:3139` copy the golden mode's words into their asserts, with the mode named.
Where the stand-in OSAL cannot run the GPU, a test runs a small **RS
interpreter** over the captured stream instead. The interpreter is a test
helper with Mesa's semantics for the subset used: a linear or tiled source and
destination, the stride times 4 for a tiled side, and fill mode. It works
through `layout::offset`, so it shows that the stream's strides and tiling bits
agree with `layout.rs`. It does not show what the hardware does.

### W1. The TS, RS and sampler-TS registers (regs only; about 1 h)

- **Touches**: `src/vivante/regs.rs`, which today stops at `GC_TS_MEM_CONFIG`
  (`:643`) and `GC_RS_FORMAT_*` (`:1150`).
- **Registers added**, values from `state_3d.xml.h`:
  - `GC_PE_MEM_CONFIG_COLOR_TS_MODE(x)` (bit 24) and `_DEPTH_TS_MODE(x)`
    (bit 26), `:1180-1186`;
  - `GC_TS_MEM_CONFIG_DEPTH_FAST_CLEAR` 0x1, `_COLOR_FAST_CLEAR` 0x2,
    `_DEPTH_16BPP` 0x8, `_DEPTH_AUTO_DISABLE` 0x10, `_COLOR_AUTO_DISABLE` 0x20,
    `:1456-1461`;
  - `GC_TS_COLOR_STATUS_BASE` 0x1658, `_SURFACE_BASE` 0x165c,
    `_CLEAR_VALUE` 0x1660, and the depth three at 0x1664, 0x1668, 0x166c;
  - `GC_TS_DEPTH_AUTO_DISABLE_COUNT` 0x1670, `GC_TS_COLOR_AUTO_DISABLE_COUNT`
    0x1674, `GC_TS_COLOR_CLEAR_VALUE_EXT` 0x16bc, `:1473-1495`;
  - `GC_RS_CLEAR_CONTROL_MODE_ENABLED1` 0x10000 and `rs_clear_bits(x)`,
    `:1400-1409`;
  - `GC_RS_DEST_STRIDE_TILING` 0x80000000 and `_SUPER_TILED_NEW` 0x08000000,
    `:1384-1386`;
  - `rs_extra_ts_mode(x)` (bit 24), `:1423-1425`;
  - `GC_RS_KICKER_INPLACE` 0x16b0, `:1428`;
  - `ts_sampler_config(i)` 0x1720 and `ts_sampler_status_base(i)` 0x1740,
    `:1501-1512`;
  - `GC_TX_CTRL_TS_ENABLE` 0x2, `tx_ctrl_ts_mode(x)` and `tx_ctrl_ts_index(x)`,
    `:1931-1938`;
  - `GC_TEX_HALIGN_SIXTEEN` 1 and `GC_TEX_HALIGN_SUPER_TILED` 2, from
    `common_3d.xml.h:124-128`, for `texdesc_halign` (`regs.rs:867`).
- **Allocation**: none.
- **CPU readers**: none.
- **Host test**: a `mod mesa_header` twin for `state_3d.xml.h`, in the style of
  `regs.rs` `tex_format_consts_match_mesa`. Every new `GC_TS_*`, `GC_RS_*`,
  `GC_PE_MEM_CONFIG_*` and `GC_TX_CTRL_*` constant is checked against its
  `VIVS_` define. The test fails if a value is mistyped.

### W2. One RS emitter (about 1.5 h; after tiled-copy-rs)

- **Touches**: `backend.rs` `emit_rs_copy` (`:1587`) and `emit_resolve`
  (`:1657`). Both become callers of one `emit_rs(c, &RsJob)`:
  - `RsJob` holds the source and destination addresses, their `Layout`,
    strides and format, `w` and `h`;
  - an optional fill: `clear_bits`, `fill`, `MODE_ENABLED1`;
  - an optional source TS: base, surface, clear value, mode;
  - `downsample` and `flip`;
  - `inplace_tiles`.

  The emitter writes Mesa's order: `GL_FLUSH_CACHE` COLOR|DEPTH, then the
  RA→PE stall, then the RS block (`etnaviv_rs.c:845-850`, `:262-277`).
- **Coordination**: item tiled-copy-rs (running) adds an RS linear→TILED copy
  to `backend.rs` and `tiled_copy.rs`. W2 makes that copy the third caller,
  not a fourth copy of the block. If tiled-copy-rs merges first, W2 only folds
  the existing blocks into its emitter.
- **Registers**: the `GC_RS_*` set of `regs.rs:1078-1149`, plus W1's
  `DEST_STRIDE_TILING`, `CLEAR_CONTROL` bits and `EXTRA_CONFIG` TS mode.
- **Allocation**: none.
- **CPU readers**: none.
- **Host tests**:
  - the 4x MSAA resolve stream (`backend_tests.rs`, the `msaa` cases) and the
    flip-study copy are byte-identical before and after;
  - new unit tests of `emit_rs` for the shapes the later items emit:
    - tiled→linear (W4);
    - linear→tiled (tiled-copy-rs, W4's tile-in);
    - the TS fill (W8, W9);
    - a TS-sourced resolve (W8).

    Each is checked against the words `etna_compile_rs_state` gives for the
    same `rs_state` (`etnaviv_rs.c`, the struct literals at `:337-360` and
    `:892-922`), and against the ts-golden mode once it is merged;
  - the RS interpreter, run over the tiled→linear words of a 64x8 surface
    filled through `layout::offset(Tiled, ..)`, gives back the linear image.

### W3. Depth surfaces carry a layout; PE-private surfaces (about 1.5 h)

- **Touches**: `ds_cache.rs`:
  - `Surface` (`:88`) gets `layout: Layout`, `Linear` at allocation;
  - `select` (`:334-509`) gets the draw's wanted layout and returns it;
  - `copy_plane` (`:577-654`), `seed_depth` (`:787-868`) and `resolve_depth`
    (`:906-1073`) refuse any surface that is not `Linear`. `copy_plane` returns
    `-ENOTSUP` with a line, as it already does for another stride (`:602-612`).
    `resolve_depth` and `seed_depth` answer as for a multisampled surface:
    1 or `-ENOTSUP`.

  Add a predicate `pe_private(key)`: no plane comes from a texture, so neither
  id has bit 30 (the GL core's texture bit, `src/gl/context.rs:664-666`). It
  is not the window, so neither id has bit 31. And scale is 1.
- **Coordination**: resolve-wide and resolve-own-kick (running or ready) change
  `resolve_depth`. W3 adds only the early return at its top, so rebase it after
  them.
- **The rule this sets up**: a surface whose layout is not `Linear` belongs to
  draws whose colour target is a tiled shadow, and only a PE-private surface
  may become one.
  - A non-private surface keeps `Linear`, so the depth textures of shadow and
    refract are not touched.
  - When a surface's layout changes, its planes become `Undefined`, unless a
    whole-clear value is kept (`Plane::cleared_value`). The PE never read the
    surface in another layout, so no conversion is needed. A live plane in
    another layout makes the draw keep the linear path (W4 asks `select`
    first).
- **Registers**: none in W3. W4 writes them.
- **Allocation**: unchanged. `align64(w) * 4` by `align64(h)` (`ds_cache.rs:367`)
  already holds a 64x64 super-tiled surface at that stride. Mesa's super-tile
  padding is 64x64 (`etnaviv_resource.c:389-393`).
- **CPU readers**: the three in `ds_cache.rs` refuse a non-linear surface, and
  so does glBlitFramebuffer's depth (`src/gl/blit.rs:1078`, through
  `resolve_depth`). This cannot happen for a private surface: only texture
  ids reach `resolve_depth` and `seed_depth`. The guard keeps a wrong read from
  being silent.
- **Host tests** (`ds_cache` unit tests, and `tests/gc_depth_resolve.rs`
  unchanged):
  - every `ds_retention` case on the host is unchanged;
  - a forced `SuperTiled` surface is refused by `copy_plane` across layouts,
    and copied within one layout;
  - `resolve_depth` of a non-linear surface returns 1 and writes nothing;
  - `pe_private` is false for a texture id, the window id and scale 2.

### W4. 32-bit TILED shadow targets, resolved by the RS in the same stream (about 2 h; knob, default off)

- **What**: a draw qualifies for a shadow when all of these hold:
  - it has one colour target of 4 bytes a pixel, of a format `pe_color_format`
    draws (`backend.rs:360`);
  - `w % 16 == 0` and `h % 4 == 0`, so the padded shadow is exactly the target
    and the RS writes nothing past the GL core's rows;
  - not MSAA, not drawn upward (`ms_via_scratch`, `negative_stride`);
  - the depth test is on, with a `pe_private` depth surface (W3). With the
    test off, the draw still takes the shadow when that surface is already
    `SUPER_TILED` and holds contents: drawn linear it would ask `ds_cache`
    for a live surface in another layout, which refuses the draw
    (`tests/gc_tiled_rt.rs`, case 6).

  Such a draw renders into a TILED shadow under SINGLE_BUFFER(2), with depth
  `SUPER_TILED`. At `frame_submit` the stream gets the RS tiled→linear copy of
  the shadow into the target's storage.

  That gives terrain's pass (800x600, depth16 renderbuffer) and no other
  terrain pass: only it tests depth into an FBO, and tilt_v draws into the
  window. A later draw into the same target in another kick (the overlay,
  `overlay-renderer.cpp:72-90`) finds the shadow in step with the storage, so
  it may take the shadow without a tile-in. A draw into the target that takes
  the linear path marks the shadow stale.
- **Touches**:
  - `wide_target.rs`:
    - `BPP` (`:79`) becomes a field of `Entry` and `Key`;
    - `padded` and `stride` (`:153-194`) take the bpp, or call
      `layout::padded` and `pe_stride`;
    - `wanted` (`:283-289`) takes the bpp set;
    - `prepare` (`:424`) skips the tile-in when the shadow is in step or
      the draw opens with a full, unscissored, unmasked colour clear (terrain
      clears first, `terrain-renderer.cpp:46-47`). Otherwise the tile-in is
      the RS linear→tiled job of W2, recorded before the draw, not the CPU
      loop of `tile_in` (`:239-258`), which stays for 64-bit;
    - `retire` (`:272-297`) leaves 4-byte entries alone, because the stream
      already wrote them back;
    - a new `state: InStep | ShadowNewer(kick) | StorageNewer`;
    - `ENTRIES` 8 (`:64`) is shared; the 64-bit entries keep their rules.
  - `backend.rs`:
    - `wide_target()` (`backend.rs:836`) also asks the W4 rule, and `single_buffer`
      (`:1107-1119`) gives 2 for it;
    - `draw_one`: the `wide_target` block (`:4206-4209`) calls `prepare`
      before the frame opens. The shadow is bound **in `draw_one`, not in
      `emit_pe_state`**. Its address goes into a field the PE writer reads
      (`g().shadow_gpu`, beside `ms_dest_gpu`), so that `pe_key`
      (`pe_key`, `:2868`) can key it (`k.u64(shadow_gpu)`, `k.u32(sb)`) instead of
      returning false. Today `pe_key` returns false for the 64-bit shadow at
      its early return (`:2870-2872`); once `bind` has moved, that case becomes keyed too;
    - `frame_submit` (`:3232`): after `emit_resolve`, if
      `g.shadow_dest != 0`, call `emit_rs(Tiled → Linear, A8R8G8B8, w, h)`
      into the target's storage at its pitch, then clear it. One frame has
      one target (`draw_one` `:2903`), so there is at most one shadow resolve
      a stream;
    - `Mark` (`:3033-3084`) saves and restores `shadow_dest` as it does
      `ms_dest` (`restore_ms_dest`, `:3080-3083`), so a draw recorded again in
      a new frame still resolves;
    - `emit_pe_state`: `PE_COLOR_STRIDE` = `layout::pe_stride(Tiled, w, 4)`
      at `:1665-1672`, and the colour address at `:1721-1722`. For depth,
      `pe_depth |= GC_PE_DEPTH_SUPER_TILED` (`backend.rs:2347`; `regs.rs:428`)
      when the draw's surface layout is `SuperTiled`.
  - `src/backend.rs` `storage_current` (`:2229`): one `gpu-vivante` arm
    that calls `vivante::backend::gc_storage_current(b)`, which marks the
    shadow of `b.base_gpu` `StorageNewer`. This is the only GL-core change,
    and it does not touch the texture classes.
  - A knob, `gc_tiled_rt` (test-knobs, default off), until the X2 has run it.
- **Registers**:
  - `PE_LOGIC_OP` SINGLE_BUFFER(2);
  - `PE_COLOR_STRIDE`, `PE_PIPE_COLOR_ADDR` 0/1;
  - `PE_DEPTH_CONFIG` `SUPER_TILED`, `PE_DEPTH_STRIDE` (unchanged value);
  - the RS block: `RS_CONFIG` `SOURCE_TILED`, `RS_SOURCE_STRIDE`
    `(pitch << 2) | TILING`, `RS_DEST_STRIDE` linear, `RS_WINDOW_SIZE`,
    `RS_SINGLE_BUFFER`, `RS_KICKER`.

  This is Mesa's combination for a TILED colour target with a super-tiled
  depth: the 128-bit formats, which Mesa keeps TILED (`etnaviv_resource.c:592-594`)
  while depth stays super-tiled (`:572-576`), under the mode
  `etnaviv_state.c:532-540` gives a target that is not linear.
- **Allocation**: one shadow a target, `w * h * 4` from a page boundary, as
  `wide_target::wanted` and `prepare` (`wide_target.rs:283`, `:424`). Terrain adds 1.92 MB to the carve-out. No TS yet.
- **CPU readers**:
  - **glReadPixels and glCopyTexImage2D**: they wait for every kick
    (`gpu_idle_for_cpu`), and the kick that rendered the shadow also wrote the
    storage back. Nothing changes for them.
  - **A CPU write** (glTexSubImage2D and the others through `settle_texture`):
    `storage_back` → `storage_current` marks the shadow `StorageNewer`, and the
    next shadow draw that does not clear tiles it in.
  - **`tiled_copy::refresh`**: it waits for `target_kick` (`tiled_copy::refresh`, `tiled_copy.rs:478`), and
    that kick holds the copy back. Unchanged.
  - **`mipmap.rs`**: the chain reads level 0 from the storage in a later kick.
    The RS ran earlier in GPU order, and every draw flushes the texture cache
    (`emit_flushes`, `backend.rs:2646`). Unchanged.
  - **The depth resolve**: never reaches the surface (W3).
  - **The window copy**: not involved.
  - **`texture_released`** (`gc_texture_released`, `backend.rs:4839`) drops the shadow, as
    today.
- **Host tests**, a new `tests/gc_tiled_rt.rs` in the stand-in-OSAL style of
  `tests/gc_tiled_copy_reuse.rs` (removed since, issue #24):
  - the knob on, an FBO with a 256x256 RGBA8 texture and a depth
    renderbuffer, a depth-tested draw. The stream holds:
    - `PE_PIPE_COLOR_ADDR` = the shadow, `PE_COLOR_STRIDE` = 1024;
    - `PE_LOGIC_OP` SINGLE_BUFFER 2;
    - `PE_DEPTH_CONFIG` with `SUPER_TILED`;

    and the last RS block before the kick's end copies tiled to linear into
    the texture's storage. The reference words come from golden mode 9
    (render into a texture through an FBO) for `PE_LOGIC_OP` and the
    colour format, and from mode 8 for the depth bits. Mesa's mode 9 target
    is super-tiled, so the colour format's `SUPER_TILED` and
    `SUPER_TILED_NEW` bits (`regs.rs:518-520`) are expected to differ, and
    the test says so;
  - the RS interpreter on that stream: a pattern laid into the shadow through
    `layout::offset(Tiled, ..)` ends up linear at the storage's pitch;
  - the same draw at 250x250, with a depth texture instead of a renderbuffer,
    or with the knob off, gives today's stream unchanged;
  - glTexSubImage2D after the render, then a draw that does not clear: the
    stream holds the linear→tiled tile-in before the draw;
  - glReadPixels after the render calls `finish` once and reads the storage
    (the count of `finish` calls, as the removed
    `gc_tiled_copy_reuse.rs` counted them);
  - `dedup` verify: two draws into the shadow in one stream keep the PE group
    (a hit), and a switch between shadow and linear rewrites it.

### W5. Early depth for draws into a tiled shadow (about 1.5 h; same knob)

- **What** (built; these `file:line` are at the tree as it stands, not at
  `723a75c8`): one decision per draw from Mesa's rule (`early_z::early_z`,
  `early_z.rs:136-184`), taken wherever the draw's words are emitted, not
  stored on `GcDraw`. `tiled_ez` (`backend.rs:1055`) answers for a draw
  only when it opens no clear quad, the stencil test is off, the depth test
  is on, and the target takes a tiled shadow (`trt_takes`,
  `tiled_rt::Track::takes`, `tiled_rt.rs:116`); every other draw keeps
  today's "never" through `draw_ez` (`backend.rs:1079`, `draw_early_z`,
  `early_z.rs:191-193`). What the rule reads of a draw that passes that gate
  (`EarlyZInput`, `early_z.rs:60-80`, built in `tiled_ez`):
  - colour layout `Tiled`, and `depth_func_always`, `depth_write`;
  - `writes_z` = `fs.viv.ps_depth_out_reg != SHC_VIV_NO_REG`
    (`src/shaderc/mod.rs:1140`, `:1165`);
  - `uses_discard` = `fs_discards` (`backend.rs:1085-1094`): the compiler's
    `uses_discard` flag, or a TEXKILL in the program words
    (`shader::discards`, `src/vivante/shader.rs:459`, the opcode in
    `src/shaderc/online/vivante/isa_tables.rs:177-179`). One pass over the
    words per shadow draw, uncached (Status, "The TEXKILL scan"); no
    `ShcViv` field.

  And what the rule says of a shadow draw (`early_z.rs`; each case is a row
  of `the_decision_table_follows_etna_update_zsa`, `:226-319`):

  - a plain depth-testing, depth-writing draw with neither: the test and the
    write are both early (`:144-160`; row "terrain tiled", `:234`) --
    `PE_DEPTH_CONFIG` `EARLY_Z` and `DISABLE_ZS`, `RA_EARLY_DEPTH`
    `TEST_ENABLE` without `WRITE_DISABLE`;
  - a program that discards: an early test and a late write -- the Status
    section's "Discard keeps the test early". `:146` withholds the early
    write from `uses_discard`; the early test at `:155` does not look at it.
    Words: `EARLY_Z` without `DISABLE_ZS`, `TEST_ENABLE` with `WRITE_DISABLE`
    (row "discard tiled", `:251-252`). Not "no early depth at all";
  - a program writing `gl_FragDepth`: no early depth, both halves late
    (`:146`, `:155`; row "writes z tiled", `:254-255`);
  - an enabled stencil test, whatever its ops: no early depth at all -- and
    not from the rule but from the gate: `tiled_ez` refuses such a draw
    before consulting Mesa's rule (`tiled_ez`, `backend.rs:1055`), so `draw_ez` answers
    today's words. The design's `stencil_late` input does not exist. Mesa's
    rule is not that strict: a stencil with non-KEEP ops is enabled and
    modified (`stencil_flags`, `early_z.rs:120-133`), its write is early on
    this part (`:145-147`), and the early test follows an early write
    (`!stencil_modified || early_zs`, `:155`; row "stencil replace tiled",
    `:276-284`). Only a discard pushes the modified stencil's write late and
    takes the test with it -- a fragment the early test killed could not
    carry out the stencil update the late pass owed it (row "stencil replace
    + discard tiled", `:285-293`). The back end keeps the whole stencil
    family out of the rule;
  - a clear quad (`is_clear`) is always "no" (`tiled_ez`, `backend.rs:1055`): Mesa has no
    clear quad to copy, and both halves stay off as today.

  The two halves leave one decision and the stream says so: `emit_pe_state`
  ORs `early_z.pe_bits` in (`backend.rs:2332-2339`), `emit_ra_state` writes
  `early_z.ra_word` (`:2621-2640`, the fallback equal to today's word
  asserted at `:2637`), and `pe_key` keys both words (`:2873-2882`).
- **Touches**: `backend.rs`:
  - `emit_pe_state` ORs in `early_z::pe_bits`, next to the existing
    `DISABLE_ZS` rule (`:2330`);
  - `emit_ra_state` (`:2621`) writes `early_z::ra_word` instead of the
    constant `WRITE_DISABLE`. The comment at `:2606-2620` stays: it is the
    reason both halves come from one decision;
  - `pe_key` adds the decision (`k.u32(ez.bits())`), because the fragment
    shader is not in the PE key today (`pe_key`, `:2868`). The RA group is unkeyed
    (`dedup.rs` `Group::Ra`) and compares words, so it needs nothing.
- **Registers**: `PE_DEPTH_CONFIG` `EARLY_Z` (and `DISABLE_ZS`) and
  `RA_EARLY_DEPTH` `TEST_ENABLE` and `WRITE_DISABLE`.
- **Allocation**: none.
- **CPU readers**: none. Early depth changes only which fragments the shader
  runs on, not what is stored. The PE-private rule of W3 keeps every reader
  away from these surfaces.
- **Host tests** (landed in `src/vivante/backend_tests_tiled_rt.rs`; the
  `tests/gc_tiled_rt.rs` integration test over the public entry points is the
  open item on top of it):
  - a depth-tested draw into a shadow writes `PE_DEPTH_CONFIG` and
    `RA_EARLY_DEPTH` as golden mode 8 has them for its depth-tested draw --
    both halves, in the same stream, from one decision:
    `a_draw_into_a_tiled_shadow_takes_early_depth_and_nothing_else_does`
    (`backend_tests_tiled_rt.rs:239-291`), and the halves never disagree over
    any input of the rule (`both_halves_follow_one_decision`,
    `early_z.rs:337-357`). Mode 8 is a sound reference for the early-depth
    fields even though Mesa renders super-tiled, not TILED: the rule asks
    only whether the first colour target is linear (`early_z.rs:141`,
    `ColorLayout`, `:37-46`);
  - the same test (`:262-293`): a discarding program -- the compiler's flag,
    and a TEXKILL in the words -- keeps the test early and the write late;
    only a shader writing `gl_FragDepth`, a stencil test, the knob off (a
    linear target) and the clear quad keep today's words (`WRITE_DISABLE`, no
    `EARLY_Z`). The design's "for a discarding shader ... both words are
    exactly today's" is what did not land: Mesa gives a discarding program an
    early test and a late write (Status, "Discard keeps the test early");
  - `tests/gc_texkill_scan.rs`: the TEXKILL scan finds the `discard` of a
    compiled test shader, finds none in `mipgen.frag`'s or the clear quad's
    programs, and agrees with the instruction decoder over a corpus.
- **Board check (session A, item x2-gm-after or a session of its own, X2
  only)**: run one image built from origin/main with W4 and W5, with
  `gc_tiled_rt` off and then on. Check:
  - gl_test case 3, the case that hung when the two halves disagreed;
  - case 44 (the 64-bit shadow) and case 169 (the depth canary);
  - the default set;
  - terrain's ms a frame and picture value.

  The off/on pair measures both the RS resolve's cost and early depth's gain
  (0.75 to 1.6 ms, `gc-terrain-overdraw.md`; the reading rule is in `gc-slow-host-counts.md`).

### W6. The knob on by default (about 0.5 h; after session A)

- **What**: if session A is green, `gc_tiled_rt` defaults on. If the RS resolve
  costs more than early depth saves, the W4 rule narrows to draws whose
  fragment program is long, using the instruction count the shader carries
  (`usc_dw / 4`).
- **Touches**: the knob's default in `backend.rs`.
- **Host test**: `tests/gc_tiled_rt.rs` without the knob set. The glmark2 host
  harness's 33 entries keep their GL errors and fallback counts.
- **W6: not taken (2026-12-04, plan #355 item w6-default, at `3e5216d1`).**
  `gc_tiled_rt` was left default off and no code changed. The cause is that
  session A was not green: no run ended `verdict=done`, because the lent
  machine's ssh key is lost at the board's reset, so every first jump ended
  `not_back` and the stop rule ended the session. gl_test cases 3, 44 and 169
  had no knob-on run, and no one-commit glmark2 off/on pair existed at a
  commit that carries W12a (shadow's depth pass takes the knob). So the
  "Green, and a picture match" rule below was not met. W6 can be taken again
  once a session A ends green, by one of the routes `x2-glmark2-slow-scenes.md`
  lists under "Why no turn from a lent machine can make session A green". Board
  results are slice directories under `tools/cts/log/<date>-x2-glmark2-<sha8>/`.
  The edit lists of w6-prep-c and w6-rehearsal still apply then (form A: the
  static's initial value 1, a default-restore used by every test epilogue that
  sets the knob to 0, and the pins those items listed).

### W7. TS buffers for shadow colour surfaces, programmed but never valid (about 1.5 h; after the probe)

- **Gate**: gt-tiled-probe (iii) shows a TS clear and resolve landing at the
  back end's addresses. The gate was first written as "with the MMU off";
  the GPU in fact runs MMUv2 with the carve-out identity-mapped (GPU address
  = physical address; `gc_render.c` enables it before the ring starts). Mesa
  never runs this back end's set-up (`gc-tiled-targets.md`, "Risks").
- **Gate answer (item x2-ts-probe-c, measured on the Armadillo-X2): go, 128B
  TS mode, TILED surface.** Probe arm 0 gave `YES`: the RS fill of the TS
  landed whole at the TS buffer, the resolve with the TS bound returned the
  clear value for every tile marked cleared, the surface was left as it was,
  no guard dword changed, and no fence timed out. The K0 control
  (the RS reading a TILED source with no TS) matched as well. The K3 pattern
  gave the predicted map: one 4-bit TS entry per 128-byte granule (two 4x4
  tiles), low nibble first. That confirms `ts.rs`'s TS layout for a TILED
  surface. The run's words are in the commit message that added this answer
  (`gc-ts-probe.md`, "Result (item x2-ts-probe-c)").
  Arms 1 to 3 have since run (item x2-ts-probe-d, the Armadillo-X2;
  `gc-ts-probe.md`, "Result (item x2-ts-probe-d)") and all give `YES`:
  `AUTO_DISABLE`, the 256B mode with Mesa's resolve word `0x382`, and a
  SUPER_TILED surface. W7 stays written for the 128B mode without
  compression; nothing the probe found asks for another mode. **W7 may
  follow.**
- **Status (item w7-ts-color, history): wired on the host behind
  `gc_tiled_rt`, then off by default.** `tiled_rt::shadow_of` allocates each W4
  shadow with its TS buffer after the pixels (`tiled_rt::ts_offset`,
  `0x100`-aligned; `tiled_rt::ts_bytes`, which is `ts::ts_size` of the TILED
  surface) and zeroes it on the CPU, so every tile reads "not cleared". A
  draw into that shadow writes `TS_COLOR_STATUS_BASE`,
  `TS_COLOR_SURFACE_BASE` (the shadow), `TS_COLOR_CLEAR_VALUE` and its
  `_EXT` half (both 0) after `PE_MEM_CONFIG` and `TS_MEM_CONFIG`, which stay
  0: the 128B mode, no fast clear, no compression, so the TS is never valid
  and the PE writes every tile as before. `pe_key` keys the TS base
  (`tiled_rt::ts_of`). No other surface gets a TS: a draw that takes no
  shadow, a level of a tiled mip chain (W11) and every draw with the knob
  off write none of these registers, so their streams are unchanged. The
  kick and RS job counts of terrain, shadow and refract do not move
  (`tests/gc_scene_kicks_tiled.rs`). Host tests: `tests/gc_tiled_rt.rs`
  (the `w7_` cases: the words, their order, the TS inside the shadow's
  allocation and zeroed over poisoned memory, the pixels unchanged, no TS
  without a shadow) and `tests/gc_tiled_ez_golden.rs` (the colour TS
  against Mesa's golden of mode 30: the same surface and status shape and
  clear words; `TS_MEM_CONFIG` differs only in Mesa's compression and
  stencil bits). What the TS buys is W8's, not W7's; no board run was made
  for W7.
- **What**: every W4 shadow gets a TS buffer of `ts::ts_bytes(w * h * 4)`,
  aligned to `0x100` inside the shadow's allocation, after the pixels. The
  shadow's draws then program:
  - `PE_MEM_CONFIG` `COLOR_TS_MODE(0)` (128-byte TS mode);
  - `TS_COLOR_STATUS_BASE`, `TS_COLOR_SURFACE_BASE` and
    `TS_COLOR_CLEAR_VALUE` (`_EXT` 0).

  `TS_MEM_CONFIG` stays 0 while the TS is not valid. This is Mesa's order
  (`etnaviv_emit.c:586-597`): `TS_FLUSH_CACHE` before any change of TS state
  (`:294-297`). Every draw already sends that flush (`backend.rs:2650`).
  Before the first fast clear, the TS is filled with the "not cleared" code by
  zeroing it on the CPU.
- **Touches**:
  - `wide_target.rs`: the allocation, and `ts_gpu` and `ts_valid` in `Entry`;
  - `backend.rs`: the TS writes in `emit_pe_state` replace `:2602-2603`, and
    `pe_key` keys `ts_gpu` and the valid bit;
  - `dedup.rs`: the PE `ROOM` of 128 words (`:93`) holds about 12 more words;
    check it in the test.
- **Registers**: `PE_MEM_CONFIG`, `TS_MEM_CONFIG`, `TS_COLOR_*`,
  `TS_FLUSH_CACHE`.
- **CPU readers**: none yet. With the TS never valid, the PE writes every tile,
  and W4's resolve copies them as before.
- **Host tests**:
  - the shadow draw's words carry the three TS registers, with the bases
    inside the allocation, `0x100`-aligned;
  - `TS_MEM_CONFIG` is 0;
  - with the knob off, the stream is today's.

### W8. Fast colour clear of shadow targets, and the TS-sourced resolve (about 2 h)

**Deleted (issue #24)**: W8 was built behind `gc_tiled_rt` on the shadows of `tiled_rt.rs`, and went with them. No draw path fast-clears. The text below is history.

- **Gate answer (items x2-ts-probe-c and x2-ts-probe-d, the Armadillo-X2):
  go for the fill and the TS-sourced resolve, with `AUTO_DISABLE` as
  written.** Arm 0 `YES` is the half W8 needed from the probe: the TS fill
  lands and the TS-sourced resolve honours the clear code (with the source's
  TS mode in `RS_SOURCE_STRIDE` bit 29, as `ts_resolve` writes it). Arm 1
  (`TS_MEM_CONFIG` `0x22`, `TS_COLOR_AUTO_DISABLE_COUNT` 256) gives `YES`
  too, so W8 programs `COLOR_AUTO_DISABLE` and its count as Mesa does
  (`gc-ts-probe.md`, "What each outcome means", row "`YES` and arm 1 `YES`").
  The probe does not cover the PE updating the TS on a draw into a cleared
  tile. That stays W8's own board check, after W7. **W8 may follow W7.**
- **Status (item w8-ts-pe-update, history): built on the host behind
  `gc_tiled_rt`, then off by default; the board check was still owed.** No board has
  run it: the probe cannot check the PE updating the TS, so W8 waits for its
  own X2 run (the "Board check" below) before W6 or W9 lean on it.
  - Validity lives in the stream's shadow track (`tiled_rt::Track`,
    `ts_clear`), not in the shadow, because nothing of a shadow carries over
    a kick. A shadow tracked anew (tiled in, or after another shadow) has no
    valid TS. A draw re-entering the same shadow in the same stream keeps it.
    A draw that is recorded again in a new frame rolls it back with the
    track.
  - The fast clear (`backend.rs` `emit_ts_fast_clear`, words
    `tiled_rt::fast_clear` = `rs_clear::colour_fast_clear` with
    AUTO_DISABLE) takes the clears `rs_clear_of` already gives the RS:
    whole, unscissored, every channel, the open stream's active shadow,
    and a shadow that has a TS. The TS fill replaces the fill of the pixels,
    with the fill's pixel as the clear value. A depth/stencil plane of the
    same clear stays its RS fill, recorded first. Any other clear keeps
    today's path, and the TS stays not valid.
  - While the TS is valid, the shadow's draws write `TS_MEM_CONFIG`
    `COLOR_FAST_CLEAR | COLOR_AUTO_DISABLE` and the clear value (`_EXT` the
    same word). So the PE reads the TS and marks the tiles it writes.
    `TS_COLOR_AUTO_DISABLE_COUNT` is written by the fast clear only, as
    Mesa does. `pe_key` keys the valid bit and the clear value.
  - The copy back of a shadow with a valid TS is the TS-sourced resolve
    (`tiled_rt::ts_resolve` = `rs_clear::ts_resolve`: TILED, the 128B mode,
    `RS_EXTRA_CONFIG` 0, probe arms 0 and 1). It sits behind the same flush
    and RA-PE stall as the plain copy back. `tiled_rt::RESERVE_WORDS` grew
    from 48 to 56 words so the longer resolve (50 words) fits; only a stream
    that tracks a shadow keeps that room.
  - The fast clear and the resolve write TS state outside a draw, so both
    call `dedup::invalidate()`.
  - Where the TS cannot be used, it is switched off instead. A tile-in, a
    new shadow, and an RS fill of the shadow's own pixels leave it not
    valid. W10's direct sampling (`gc_tiled_sample`) is refused while it is
    valid, because the sampler reads no TS (TX_CTRL 0): the copy back is
    made and the storage is sampled. On the GPU, AUTO_DISABLE stops the
    fast-clear reads once every tile has been written.
  - With the knob off no shadow is tracked, so no stream changes.
  - Host tests:
    - `tests/gc_tiled_rt.rs` (the `w8_` cases): the fast clear's and the
      resolve's words in the stream; the draw's TS words; the TS after a
      draw that covers half the target (left half written, right half still
      cleared, in the test's TS model); and the pixels equal to the knob-off
      run's over poisoned memory. Also: no valid TS for a scissored clear,
      with the RS clear off, or for a depth-only clear; knob off equal to
      the knob never set; a fresh fast clear in every frame.
    - `src/vivante/backend_tests_tiled_rt.rs`: the resolve survives a
      stream overflow, and no direct sampling with a valid TS.
    - `src/vivante/tiled_rt.rs`: the reserve and the two word builders.
    - `tests/gc_scene_kicks_tiled.rs` (`w8_`, the stand-in's
      `common/gc_scenes.rs` `TsTally`): per frame, terrain has one TS fill,
      one draw with a valid TS and one TS-sourced resolve. Its fill bytes
      fall by 1 920 000 and rise by 7 680, as priced below. Shadow and
      refract do not change. The RS job and kick counts do not move.
    - The fill's and the TS registers' words are checked against Mesa's
      in `tests/gc_ts_fast_clear.rs` (the ts-clear golden). Two differences
      remain. The golden's `TS_MEM_CONFIG` carries compression and depth
      bits ("Compression" below). The golden's core has no AUTO_DISABLE, so
      the count and its bit are not in it; probe arm 1 is their board
      answer.
- **What it saves: bytes, not RS jobs.** At the tip a clear is already an RS
  fill (`rs_clear.rs`, plan #328), not a quad. `tests/gc_scene_kicks_tiled.rs`
  pins "RS other" (fills and linear copies) at **9, 3 and 4** a frame for
  terrain, shadow and refract, knob off and on alike. W8 turns the fill of a
  W4 shadow's colour into a fill of its tile status: still **one RS job**,
  writing 7 680 bytes (800x600x4 / 128 B tiles x 4 bit, `0x100`-aligned)
  instead of **1.92 MB**. Terrain's pass is the only W4 shadow in the three
  scenes, so W8 as wired removes 1.92 MB a frame from terrain, 0.24 to 0.96 ms
  at the assumed 2 to 8 GB/s RS rate. The TS-sourced resolve skips reading
  cleared tiles: 0 to 0.96 ms more. Total **0.24 to 1.9 ms**. Shadow and
  refract: 0 bytes, 0 ms (their targets are textures). Source:
  `gc-slow-host-counts.md`, "Predicted effect of W7 to W9". No RS job count
  in any scene moves.
- **Host-priced (commit 4a03e8bc, plan #355 item w8w9-host-price).** Scratch
  instrumentation (not committed) in the scene harness of
  `tests/gc_scene_kicks_tiled.rs` (`tests/common/gc_scenes.rs`, the stand-in
  OSAL, GPU model Done, frame 6) printed every RS fill of a frame: window
  size, `RS_CLEAR_CONTROL` bits, destination. Fills write window width x
  height x 4 bytes. Knob off and on give the same fills for shadow and
  refract; terrain's knob-on stream adds only the W4 tile-in and copy-back
  jobs. Colour fills (bits `0xffff`) a frame:

  | Scene | Window | Offscreen colour | Of which W8 replaces |
  |---|---|---|---|
  | terrain | 1.92 MB (800x600) | four 256x256 targets, 0.26 MB each, and two 800x600 targets, 1.92 MB each (one fused with the depth pass's depth clear, the W4 shadow's; one without depth); 4.89 MB, 6.81 MB with the window | **1.92 MB** (the shadow's colour) as wired |
  | shadow | 1.92 MB | none (its offscreen clear has colour mask 0) | **0 B** |
  | refract | 1.92 MB | 1600x1200, 7.68 MB: a texture target, not a W4 shadow | **0 B** as wired; 7.68 MB only after W10 to W12 let a texture target carry a TS |

  So W8 as wired saves 1.92 MB a frame on terrain and 0 B on shadow and
  refract, as the paragraph above predicted. The window's 1.92 MB is W13's,
  not W8's. The clear W8 replaces is the full, unscissored, all-channel
  colour clear of a W4 shadow, an RS fill today.
- **What**: in `record` (`backend.rs:4608`), a colour clear of a shadow
  target that is full, unscissored and has every channel
  (`clear_components == 0xf`) becomes:
  - the RS TS fill of the shadow's TS (W2's fill job:
    `ts::ts_fill_rect`, `TS_CLEAR_WORD`, `MODE_ENABLED1`, bits 0xffff,
    `etnaviv_rs.c:337-360`);
  - `TS_COLOR_CLEAR_VALUE` = `ts::color_clear_value`;
  - `TS_COLOR_AUTO_DISABLE_COUNT` = `ts::auto_disable_count`, and
    `TS_MEM_CONFIG` `COLOR_FAST_CLEAR | COLOR_AUTO_DISABLE`
    (`etnaviv_rs.c:373-387`).

  Then the TS is valid. A clear fused with depth keeps its quad for the depth
  only (colour mask 0) until W9. A scissored or masked clear keeps the quad,
  as Mesa's state tracker does (`etnaviv_screen.c:242`).

  The frame-end resolve of W4 becomes a TS-sourced copy, as Mesa's
  `etna_try_rs_blit` does (`etnaviv_rs.c:852-891`):
  - `TS_FLUSH_CACHE`;
  - `TS_MEM_CONFIG` `COLOR_FAST_CLEAR`;
  - `TS_COLOR_STATUS_BASE`, `SURFACE_BASE` and `CLEAR_VALUE` of the source;
  - `RS_EXTRA_CONFIG` `TS_MODE`.

  Cleared tiles then read as the clear value. A TILED source has no in-place
  resolve (`etnaviv_rs.c:164-181` requires super-tiled), but W4's copy is not
  in place anyway. It goes to the linear storage.
- **Validity**: valid after the fill. Invalid after a tile-in (an RS or CPU
  write outside the PE) and after `StorageNewer`. The TS stays valid after a
  resolve without compression (`etnaviv_rs.c:933-939`).
- **Compression, an open point**: the README's measurement of Mesa's GC7000UL
  row (`tools/vivante/README.md:720-727`) shows Mesa writing
  `TS_MEM_CONFIG` 0x43c2 in mode 8. That includes `COLOR_COMPRESSION` 0x80
  and `DEPTH_COMPRESSION` 0x40. `gc-tiled-targets.md` read V4Compression 0
  from the hwdb, and Mesa compresses only with v4 or MSAA
  (`etnaviv_resource.c:196-199`). So the shim's row and the hwdb row may
  differ on `v4_compression`. This design programs no compression. Probe
  arm 2 (item x2-ts-probe-d) shows that a resolve with Mesa's word `0x382`
  (compression bit 7, 256B mode) still returns the clear value for a
  fast-cleared tile on the Armadillo-X2; it writes no compressed data, so it
  does not settle the compression itself. Until ts-golden settles which row
  is right, the W8 tests compare `TS_MEM_CONFIG`
  with bits 0x40, 0x80, 0xf00 and 0x4000 masked, and say so.
- **Touches**:
  - `backend.rs`: `emit_clear` (`:3479-3526`) is split into
    `emit_fast_clear` and the quad;
  - `record` picks between them;
  - `frame_submit` passes the TS to the resolve;
  - `wide_target.rs` keeps the valid bit.
- **Registers**: `TS_COLOR_CLEAR_VALUE`, `TS_COLOR_AUTO_DISABLE_COUNT`,
  `TS_MEM_CONFIG`, the RS fill block, `RS_EXTRA_CONFIG` `TS_MODE`.
- **CPU readers**: glReadPixels and the others read the linear storage, which
  the TS-sourced resolve has filled. `tiled_copy`, mipmap and the overlay are
  unchanged, as in W4.
- **Host tests**:
  - a cleared and drawn shadow: the stream holds the fill words of the
    ts-golden mode (Mesa's colour TS fill) and no clear quad;
  - the frame-end resolve carries the TS source registers;
  - the RS interpreter, extended with Mesa's TS semantics (a tile whose entry
    is the clear code reads the clear value), gives the clear colour where the
    draw did not cover, and the drawn pixels where it did;
  - a scissored clear keeps the quad.
- **Board check**: terrain's ms a frame (a W4 shadow's 1.92 MB colour fill
  shrunk to a 7 680-byte TS fill in the same RS job, 0.24 to 1.9 ms,
  `gc-slow-host-counts.md`; gl_test's clear cases). The RS job count stays;
  the bytes-written page falls by 1.92 MB.

### W9. Depth TS and fast depth clear for PE-private surfaces (about 2 h)

**Deleted (issue #24)**: W9 was built behind `gc_tiled_rt` on the surfaces of `ds_cache.rs`, and went with them. No depth surface has tile status. The text below is history.

- **Gate answer (items x2-ts-probe-c and x2-ts-probe-d, the Armadillo-X2):
  open, after W8; it may follow W8 only with its own depth-TS board check.**
  Every colour arm of the probe is `YES` (arms 0 to 3, including a
  super-tiled surface, the layout W9's depth surfaces have). That does not
  cover depth: the probe has no depth-TS arm, so W9's own board check stays. `TS_DEPTH_*` use the same RS
  and the same register pattern as the colour TS that worked, so a depth TS
  is likely to work, but that is not proven. As with W8, it saves bytes,
  not RS jobs: terrain's pass's depth fill, 1.92 MB, becomes a 7 680-byte TS
  fill in the same job (0.24 to 0.96 ms). Shadow and refract get 0 without W12.
- **Gate (item w9-ts-depth): host-only behind `gc_tiled_rt`, board check
  not answered.** No probe selector covers the depth TS (`gc-ts-probe.md`,
  "Not answered by any selector"), and no X2 run has drawn with it. So W9
  was built on the host behind the knob, then off by default, and
  goes no further (W6 does not take it) until an X2 run checks a depth fast
  clear, a depth-tested draw through the valid depth TS and the in-place
  resolve: gl_test's depth and stencil cases (3, 9, 12, 23, 169) with the
  knob off and on, and terrain's pictures. If that run says no, the
  fallback is to drop the depth fast clear (`emit_ts_fast_clear` asks
  `ds_fast_clear_of`) and keep the plain RS fill.
- **Status (item w9-ts-depth): built on the host behind `gc_tiled_rt`.**
  - Which surfaces: the super-tiled depth surface of a draw into the open
    stream's shadow (W4), which `ds_cache::pe_private` keeps to
    renderbuffers no CPU path reads. W12a's no-colour arm (a depth texture)
    gets none; that is W12b's.
  - Which clears: one that `rs_clear_of` already gives the RS (whole,
    unscissored) and that writes the whole D24S8 word: depth with its write
    mask, and the stencil with every bit or no stencil object at all (the
    stencil byte then belongs to no one and is cleared to 0, as Mesa clears
    X8Z24). A depth-only clear of a depth/stencil object is bits 0xeeee and
    stays the plain RS fill, as in Mesa. Any other clear keeps today's path.
  - The fast clear (`tiled_rt::depth_fast_clear` =
    `rs_clear::depth_fast_clear`, AUTO_DISABLE, 128B, no compression) is
    recorded after the colour's fast clear of the same clear (W8) and keeps
    its `TS_MEM_CONFIG` bits. The TS buffer is `tiled_rt::depth_ts_of`'s:
    one per depth surface, `ts::ts_layer_stride` of its bytes (one byte per
    256, `0x100`-aligned), zeroed, kept in a pool of four.
  - Validity lives in the backend's `ds_ts` (with the depth/stencil key),
    not in the shadow track, because the depth surface outlives the track.
    While it is valid every draw whose `PE_DEPTH_ADDR` is that surface
    writes `TS_MEM_CONFIG` `DEPTH_FAST_CLEAR | DEPTH_AUTO_DISABLE` (with the
    colour's bits) and `TS_DEPTH_STATUS_BASE`, `_SURFACE_BASE` and
    `_CLEAR_VALUE` after the colour TS words (Mesa's order); `pe_key` keys
    them. `PE_MEM_CONFIG` stays 0 (`DEPTH_TS_MODE(0)`, the 128B mode).
  - It ends with an RS in-place resolve of the surface through its TS
    (`tiled_rt::depth_resolve` = `rs_clear::inplace_resolve`, behind the
    colour and depth flush and the RA-PE stall), so the surface is whole for
    everything that does not read the TS: at the stream's end (before the
    colour copy back), before a plain RS fill of that surface, and before
    `ds_cache::select_in` changes the surface's layout in place. The stream
    keeps `tiled_rt::DS_RESERVE_WORDS` (64) free for it while the TS is
    valid. A surface reallocated (`Selected::fresh`) drops it unresolved.
    A draw recorded again in a new frame rolls it back with the `Mark`.
  - `RS_KICKER_INPLACE` is given the surface's bytes over the 128-byte TS
    tile (`tiled_rt::depth_resolve_tiles`, as Mesa's `etna_try_rs_blit`
    passes `layer_stride / tile size`). `rs_clear::inplace_tile_count`
    (pixels / 16) is twice that for a 32-bit surface; no board has run
    either.
  - With the knob off no shadow is drawn into, so no depth TS is made valid
    and no stream changes.
  - Host tests:
    - `tests/gc_tiled_rt.rs` (the `w9_` cases, with a depth TS, a PE depth
      write and the in-place resolve added to the test's GPU model): the
      fast clear's and the resolve's words in the stream and their order,
      the draw's TS words, the depth surface after a draw that covers half
      the target (the PE's depth on the left, the clear word everywhere
      else, over poisoned memory) for a depth clear, a colour and depth
      clear and a depth and stencil clear; no valid depth TS for a
      depth-only clear of a depth/stencil object, a scissored clear or the
      RS clear off; a fresh fast clear and resolve every frame; the resolve
      before a draw that wants the surface linear; the knob-off stream
      without a depth TS word.
    - the same file's `w9_the_depth_fast_clear_is_mesas_ts_clear_golden`:
      `tiled_rt::depth_fast_clear` against Mesa's ts-clear golden (cs_golden
      mode 29): the depth TS fill register for register, the depth TS
      bases and clear word; `TS_MEM_CONFIG` with the compression bits masked
      and the AUTO_DISABLE bit, which the golden's core lacks.
    - `src/vivante/tiled_rt.rs` unit tests: the TS size, the reserve, both
      word builders, the clear rule.
    - `tests/gc_scene_kicks_tiled.rs` (`w9_`, `TsTally`'s `ds_clears`,
      `ds_resolves`, `ds_draws`): terrain has one depth fast clear, one
      draw with a valid depth TS and one in-place resolve a frame; its fill
      bytes fall by 2 129 920 and rise by 8 448, the price below. Shadow and
      refract do not change. No RS job, kick or knob-off count moves;
      terrain's knob-on RS-to-tiled count is one more
      (`gc_scene_kicks_tiled_rt.rs`: the depth TS fill is a DEST_TILED
      fill). The in-place resolve is one RS job a frame that no RS column
      counts (`RS_KICKER_INPLACE`, not `RS_KICKER`).
- **Host-priced (commit 4a03e8bc, same run as W8's figures).** Depth fills
  (bits `0xeeee`: depth bytes only) a frame, window and padded surface size
  as the RS writes it:

  | Scene | Window depth | Offscreen depth | Of which W9 replaces |
  |---|---|---|---|
  | terrain | 832x640, 2.13 MB (800x600 unpadded, 1.92 MB) | one more 832x640, 2.13 MB (the pass's depth clear, fused with its 800x600 colour clear) | **2.13 MB** (1.92 MB unpadded) as wired |
  | shadow | 2.13 MB | 1600x1216, **7.78 MB** (1600x1200 unpadded, 7.68 MB), depth only, colour mask 0 | **0 B** as wired; 7.78 MB only with W12 |
  | refract | 2.13 MB | 1600x1216, **7.78 MB**, fused with a 7.68 MB colour clear | **0 B** as wired; 7.78 MB only with W12 |

  - The window clears are 3.84 MB a frame unpadded (two 800x600x4 fills), 4.05
    MB as the RS writes them (1.92 MB colour + 2.13 MB depth). Window
    surfaces stay linear, so neither W8 nor W9 touches them (W13 would).
  - The earlier figure "about 7.65 MB" for the offscreen depth is this run's
    7.68 MB unpadded, 7.78 MB padded (about 1.7 % apart).
  - **W12 dependency.** The offscreen depth of shadow and refract is a depth
    texture (`tiled_rt::spec_of` refuses it), so it is not a PE-private
    surface and W9 as written does not reach it. W9's TS fill replaces it only
    once W12 makes that surface super-tiled with a TS and gives the CPU depth
    resolve (`resolve_depth`) a TS-aware read (W12b). At the TS ratio
    above (7 680 B for 1.92 MB) the 7.78 MB fill becomes about 31 KB. Without
    W12, W9's saving on shadow and refract is 0 B a frame.
  - Together, as wired, W8 and W9 remove 1.92 MB colour + 2.13 MB depth
    (4.05 MB) a frame from terrain's fills (of 11.07 MB) and 0 B from shadow
    and refract. After W12, W9 adds about 7.78 MB a frame to each of shadow
    and refract.
- **What**: a `SuperTiled` (private) `ds_cache` surface gets a TS buffer of
  `ts::ts_bytes(stride * rows)`. A depth clear for which
  `ts::whole_word_clear` holds becomes:
  - the RS TS fill;
  - `TS_DEPTH_CLEAR_VALUE` = `ts::depth_clear_value`;
  - `TS_DEPTH_AUTO_DISABLE_COUNT`;
  - `TS_MEM_CONFIG` `DEPTH_FAST_CLEAR | DEPTH_AUTO_DISABLE`
    (`etnaviv_rs.c:467-480`).

  Terrain's depth16 has no stencil object, so this is the case Mesa
  fast-clears (`gc-tiled-targets.md`, "Fast clear"). The fused colour and
  depth clear of terrain's pass then becomes two TS fills with no quad.
- **CPU readers**: none. A private surface is never read by `resolve_depth`
  or `seed_depth`.
  - `copy_plane` between two private surfaces of one renderbuffer must
    resolve first: an RS in-place resolve of the source (super-tiled, so
    `RS_KICKER_INPLACE` with the tile count, `etnaviv_rs.c:164-181`), then
    `finish`. A smaller first step is to drop the TS (set it invalid after an
    in-place resolve) before the copy.
  - `Plane::cleared_value` and `Selected::restore` (`ds_cache.rs:307-314`) are
    unchanged in meaning. A restore is a clear like any other, so it becomes a
    TS fill.
- **Touches**:
  - `ds_cache.rs`: `Surface` gets `ts: Option<(gpu, valid)>`, `alloc`
    (`:1365-1368`) adds the TS bytes, and `copy_plane` resolves first;
  - `backend.rs`: `emit_pe_state` adds the depth TS bits to `PE_MEM_CONFIG`
    (`DEPTH_TS_MODE`) and writes `TS_DEPTH_*`; `record` and `emit_clear` route
    the depth clear; `pe_key` keys the TS.
- **Registers**: `PE_MEM_CONFIG` `DEPTH_TS_MODE`, `TS_DEPTH_STATUS_BASE`,
  `_SURFACE_BASE`, `_CLEAR_VALUE`, `TS_DEPTH_AUTO_DISABLE_COUNT`,
  `TS_MEM_CONFIG`, `RS_KICKER_INPLACE`.
- **Host tests**:
  - the fused clear of an FBO with a depth renderbuffer and no stencil gives
    two TS fills and no quad, with the depth fill's words as the ts-golden
    mode's depth TS clear;
  - with a stencil object, a depth-only clear keeps the quad (Mesa: RS fill
    with bits 0xeeee, golden mode 8);
  - `copy_plane` of a TS surface records an in-place resolve and a `finish`
    first;
  - every `ds_retention` case is unchanged.
- **Board check**: terrain's ms a frame; gl_test's depth and stencil cases
  (3, 9, 12, 23, 169) on the X2.

### W10. Single-level shadow targets sampled directly (about 2 h; after tiled-copy-rs)

**Deleted (issue #24)**, with the knob `gc_tiled_sample` and the shadows. A colour texture is owned storage, sampled in place. The text below is history.

- **What**: a 2D texture with one level whose storage has a shadow in step is
  sampled from the shadow. The words, at the tree as it stands -- recorded
  for a single-level TILED 32-bit shadow, terrain's 256x256 RGBA8 height and
  normal maps as the size:
  - CONFIG0, ADDRESSING `TILED` is the field's value **0**
    (`GC_TEX_ADDRESSING_TILED`, `regs.rs:838`, shift 20 `:835-837`;
    `TEXTURE_ADDRESSING_MODE_TILED` 0x0, `common_3d.xml.h:131`;
    `VIVS_TE_SAMPLER_CONFIG0_ADDRESSING_MODE`, `state_3d.xml.h:1605-1607`).
    Mesa writes the field only for a linear resource
    (`etnaviv_texture_desc.c:179-182`), and `format_words` writes the same
    zero for a tiled side (`vivante/texture.rs:371`);
  - CONFIG1 **0x04321000** = HALIGN SIXTEEN (`TEXTURE_HALIGN_SIXTEEN` 1,
    `common_3d.xml.h:125`; field bits 28:26: `texdesc_halign`,
    `regs.rs:867-869`, `VIVS_TE_SAMPLER_CONFIG1_HALIGN` mask 0x1c000000,
    `state_3d.xml.h:1682-1684`) over the RGBA8 base `0x00321000` -- the base
    of Mesa's own words without SWIZZLE_A = ONE (`vivante/texture.rs:394`, SWIZZLE_A).
    Mesa takes HALIGN from the resource: a TILED resource the resolve engine
    may touch is 16x4-padded and gets SIXTEEN (`etna_layout_multiple`,
    `etnaviv_resource.c:357-362`, `:384-388` -- W4's qualification
    `w % 16 == 0`, `h % 4 == 0` puts a shadow in exactly that shape), and the
    sampler descriptor ORs it in (`etnaviv_texture_desc.c:183-186`);
  - LINEAR_STRIDE **0x400** = 256 x 4: Mesa's `levels[0].stride`
    (`etnaviv_texture_desc.c:190`, laid out by `setup_miptree`,
    `etnaviv_resource.c:327-332`); the copy path computes the same number for
    the same size (`vivante/texture.rs:532`);
  - SLICE **0x40000** = the whole 256x256 layer: Mesa's
    `levels[0].layer_stride` (`etnaviv_texture_desc.c:192`); the copy's is
    `align4(w) * align4(h) * bpp` (`tiled_copy.rs:652`, used at
    `vivante/texture.rs:553`);
  - LOD 0 = the shadow -- and it is the only word that differs from the RS
    tiled copy's descriptor of the same size and format: Mesa's LOD words are
    `bo + levels[lod].offset` (`etnaviv_texture_desc.c:204-205`), and every
    other word of that copy is in place today
    (`vivante/texture.rs:595` with `tiled_copy::lookup`'s SIXTEEN,
    `tiled_copy.rs:640-654`).

  TX_CTRL stays **0** without W8: `write_sampler` writes 0, "no tile status"
  (`vivante/texture.rs:776`). With W8 it is **`0x42 | slot << 2`**: TS_ENABLE 0x2
  and TS_INDEX `slot << 2` (`state_3d.xml.h:1931-1938`, `regs.rs:1158-1164`)
  plus 128B_TILE 0x40 (`state_3d.xml.h:1939`), which Mesa sets whenever the
  TS mode field is 0 (`etnaviv_texture_desc.c:302-307`) -- and 0 is the
  128-byte TS mode W7 programs. 0x42 is Mesa's own word from the board:
  `TX_CTRL[0]` 0x42 with TS_ENABLE in terrain's stream, at slot 0 where
  `slot << 2` vanishes (`gc-slow-terrain-stream-diff.md:165`, `:231`).

  This replaces `tiled_copy`'s vertex-stage copy for terrain's height and
  normal maps (`tiled_copy.rs:197-203`), and the RS copy tiled-copy-rs adds in
  its place. The frame-end resolve of W4 is then left out for a target nobody
  samples linear: it becomes lazy, done by `gc_storage_current` (an RS
  tiled→linear job and a `finish`) before a CPU reader. With W8 in, the
  sampler reads through the TS (`TS_SAMPLER_CONFIG`, `_STATUS_BASE`,
  `_CLEAR_VALUE`, TX_CTRL `TS_ENABLE` and `TS_INDEX`; `etnaviv_texture.c:80-159`,
  level 0 only, `:151-156`).

  The shadow rule of W4 widens to such textures even without a depth test.
  Height and normal are 256x256, which is RS-sized.
- **Touches**:
  - `texture.rs`: `build_descriptor` (`:411`) asks
    `wide_target::sampled(t)` next to `tiled_copy::lookup` (`:415`);
    `write_sampler` (`:775`) writes TX_CTRL;
  - `tiled_copy.rs`: `wanted_vs` (`:197-203`) is false for a texture with a
    shadow;
  - `wide_target.rs`: a `sampled_by` kick, so a shadow a pending kick samples
    is never freed (as `tiled_copy::busy`, `tiled_copy.rs:629`);
  - `backend.rs`: the frame-end resolve is skipped for lazy entries.
- **CPU readers**: this is the first item where the storage is behind the
  shadow after a kick. Every CPU reader must go through `storage_current`:
  - glReadPixels and glCopyTexImage2D through `gpu_idle_for_cpu`
    (`src/gl/framebuffer.rs:3454`) do already;
  - so does a CPU write through `settle_texture` (`src/gl/texture.rs:1024`);
  - `tiled_copy::refresh` of a layered texture never meets a 2D shadow;
  - `mipmap.rs` `chain_gpu` (`:611-708`) reads level 0 linear, so it resolves
    first (record the RS job before the level kicks);
  - `src/gl/texture.rs` `resolve_depth` is not involved (colour only).

  A reader that bypasses `storage_current` would read stale texels. The host
  test below fails for each of them.
- **Registers**: `TEXDESC_CONFIG0` addressing, `CONFIG1` HALIGN, LOD 0,
  `NTE_DESCRIPTOR_TX_CTRL`, `TS_SAMPLER_*` (W8 and later).
- **Host tests**:
  - `tests/gc_tiled_copy_reuse.rs` (removed since) changes: a rendered height map is sampled
    by the vertex stage with no copy and no `finish` (counted), and the
    descriptor's words equal the RS tiled copy's of the same size and format
    with LOD 0 alone changed (the list above) -- *not* golden mode 26's.
    Mode 26 cannot pin this case: its CONFIG1 is `0x08521000`
    (`vivante/texture.rs:381-383`), whose HALIGN field is 2 = SUPER_TILED
    (`regs.rs:867-874`, `state_3d.xml.h:1682-1684`), and HALIGN 2 comes only
    from a super-tiled resource (`etnaviv_resource.c:389-393`): Mesa samples
    that dEQP texture from a super-tiled one, and the word's base is the
    GL_RGB one with SWIZZLE_A = ONE, not RGBA8's. No golden word in the tree
    carries HALIGN SIXTEEN -- the recorded CONFIG1 words are 0x00321000,
    0x00321002, 0x00521000 (HALIGN 0) and 0x08321000, 0x08500000, 0x08521000
    (HALIGN 2), `tex_layout.rs:31-35`, `gc-slow-terrain-stream-diff.md:165`;
  - so HALIGN SIXTEEN for a TILED target is pinned by the host test of the
    identical words, not by a golden:
    `a_render_into_the_texture_is_tiled_by_the_rs_with_no_finish`
    (`tests/gc_tiled_copy_reuse.rs:500`, removed since) asserts SIXTEEN in the RS copy's
    CONFIG1 (`:582-583`), and Mesa's derivation is the source lines above
    (`etnaviv_resource.c:384-388`, the HALIGN-feature comment
    `etnaviv_texture.c:230-232`, `etnaviv_texture_desc.c:183-186`). A golden
    that pins it outright would be a new cs_golden mode sampling a
    single-level TILED 16x4-aligned texture -- Mesa's `rs_align` case,
    `etnaviv_resource.c:357-362 -- and none of the current modes samples
    one;
  - glReadPixels and glTexSubImage2D after the render resolve first (an RS job
    and one `finish`);
  - glGenerateMipmap of such a texture records the resolve before the first
    level kick.

### W11. Tiled mipmap chains (two items of about 2 h each)

**Deleted (issue #24)**, with the knob `gc_tiled_chain`. The levels of an owned texture are one TILED resource from their allocation. The text below is history.

- **W11a, layout and descriptor**: a 2D RGBA8 texture whose chain the GPU
  makes (`mipmap.rs` `chain_gpu`) gets a tiled chain beside its storage. The
  chain's levels are laid out as `layout::padded(Tiled, ..)` at 64-byte
  boundaries, `tiled_copy::tiled_layout`'s rule with 16x4 padding. The
  descriptor samples it: TILED, HALIGN SIXTEEN, one level address each
  (`vivante/texture.rs:586` and `:595`, the same path the copy uses).
  - Host test: a unit test of the chain layout against `layout::offset`, and
    the descriptor words for a 3-level chain.
- **W11b, the chain drawn tiled**: `record_level` (`mipmap.rs:162`)
  renders level `l` into the tiled chain under SINGLE_BUFFER(2), sampling
  level `l - 1` tiled. Levels smaller than 16x4 are still drawn: the PE pads,
  only the RS needs 16x4. Level 0 is the W4 shadow.
  - `gc_return_mipmap_chain` (`:780`) and `storage_current` untile the
    chain on the CPU: through `layout::offset`, after the fence, levels RS-sized
    by the RS, and the rest on the CPU. Mesa does the same: a HALIGN_FOUR or
    small level is detiled in software, `etnaviv_transfer.c:357-361`.
  - Terrain, tilt_h and bloom then sample tiled chains with no resolve. Refract's
    1600x1200 colour chain needs its depth to be private, which it is not (a
    depth texture), so it waits for W12.
  - Coordination: mip-one-kick (ready) records the chain in one kick. W11b
    goes after it.
  - Landed, unwired (71f861de): `tex_layout::tiled_chain` (each level's
    size, offset, pitch and span from `tex_words`) and
    `Chain::untile_level` / `tile_level`, the CPU untile through
    `layout::offset` (`tests/gc_tiled_chain.rs`). `record_level` and
    `gc_return_mipmap_chain` do not call them yet.
  - Host tests: `tests/gc_mipmap_gpu.rs` with tiled levels (the target
    addresses step through the tiled chain, `PE_LOGIC_OP` SINGLE_BUFFER 2);
    glReadPixels of level 2 after the chain returns the box filter's pixels
    through the CPU untile (the stand-in OSAL's memory is filled through
    `layout::offset` by the test, as the GPU would have).

### W12. Depth textures tiled, with a TS-aware CPU resolve (two items; after the probe and depth-sample-design)

**History.** A depth texture is owned SUPER_TILED D24S8 storage, sampled in
place, with no CPU resolve; `ds_cache.rs` and the W12a arm behind
`gc_tiled_rt` are deleted (issue #24).

- **Gate**: gt-tiled-probe (ii) dumps the D24S8 surface under SINGLE_BUFFER(2)
  with and without `SUPER_TILED`. depth-sample-design and the X2 depth-TPU
  session decide whether the CPU resolve stays at all.
- **Gate answer (item x2-ts-probe-d, the Armadillo-X2): both halves are
  answered; W12a may follow once the CPU paths use the `Interleaved` order,
  W12b after W9.** Case 247 mode 3 (the control) reads `ROW_LINEAR`, and
  mode 1 (SINGLE_BUFFER(2) with `PE_DEPTH_CONFIG` SUPER_TILED, the pair
  gc_tiled_rt's depth-only arm emits) reads `SUPER_INTERLEAVED`: the PE
  writes the D24S8 surface in 4x4 tiles in the `Interleaved` super-tile
  order. `ds_cache`'s `resolve_depth`, `seed_depth` and `copy_plane` (and
  `depth_format`'s super-tiled read and write), all deleted since (issue #24),
  reached a `SuperTiled` surface through `layout::depth_offset`, which uses
  `layout::DEPTH_SUPER_ORDER` (`Interleaved`), so they read and wrote it in
  the PE's order (item super-order-depth, `tests/gc_depth_super_order.rs`). Colour and textures
  keep `layout::SUPER_ORDER` (`Drm`), which the board did not decide. Colour TS:
  arms 1 to 3 `YES` (`gc-ts-probe.md`, "Result (item x2-ts-probe-d)").
  The answer below, item x2-ts-probe-c's, is kept for its TS half; its
  "Which granule and order?" bullet is superseded by this one.
- **Earlier gate answer (item x2-ts-probe-c, the Armadillo-X2): the TS half
  is answered, the layout half is not.**
  - **Does TS work in the back end's set-up (MMUv2, carve-out
    identity-mapped)?** Yes, for a TILED colour surface in 128B mode (case
    246 arm 0 `YES`; `gc-ts-probe.md`, "Result (item x2-ts-probe-c)"). So
    W12b (the TS-aware CPU resolve) is possible. It still waits for W9's
    depth TS and its board check.
  - **Which granule and order?** Arm 2 (256B granules, Mesa's `0x382`) and
    arm 3 (super-tiled, `Drm` or `Interleaved`) did not run. Case 247 (the
    D24S8 layout under SINGLE_BUFFER(2)) did not run either: one jump a
    lease, and arm 0 came first.
  - So `layout::SUPER_ORDER` stays the host's assumption, and W12a gets no
    layout answer. The CPU depth resolve stays as it is.
- **W12a**: a depth texture's surface (not private) may be `SuperTiled` when
  its draws are shadow draws (refract's colour pass with W11), or when it has
  no colour target (shadow's depth pass, under SINGLE_BUFFER(2) with Mesa's
  dummy target, `etnaviv_state.c:397-407`).
  - **Status (history): landed behind `gc_tiled_rt` (then off), both arms, host-tested; no
    board run.** The no-colour arm is `backend::depth_only_tiled`
    (`ds_cache::depth_only_tiled_ok`); the shadow arm is `tiled_rt_spec`
    asking `ds_cache::shadow_depth_tiled_ok` (a PE-private depth, or a depth
    texture) instead of `pe_private` (item w12a-depth-tiled). The CPU paths
    reach the surface in the PE's `Interleaved` order
    (`layout::depth_offset`, item super-order-depth). A depth texture gets
    no depth TS (`backend::ds_fast_clear_of` keeps W9 to PE-private
    surfaces); that is W12b. Host tests: `tests/gc_tiled_rt.rs`
    `w12a_a_depth_texture_under_a_tiled_shadow_is_super_tiled_resolved_and_sampled_as_linear`
    (the CPU resolve gives the linear path's texels; dtpu mode 4 samples the
    surface in place), `w12a_knob_off_a_depth_texture_pass_is_the_stream_of_before`,
    `the_shadow_depth_predicate`, and refract's knob-on columns of
    `tests/gc_scene_kicks_tiled.rs`. Open for a board: whether the texture
    unit walks a PE-written super-tiled D24S8 surface in the same order,
    and the knob-on refract picture.
  - `ds_cache::resolve_depth` and `seed_depth` read and write through
    `layout::offset(SuperTiled, ..)` instead of refusing (W3).
  - `copy_plane` converts between layouts on the CPU.
  - `ensure_no_colour_surface` (`backend.rs:1372-1384`) gets a tiled dummy.
  - Host test: `tests/gc_depth_resolve.rs` extended, bit-exact floats from a
    surface filled through the layout, at its (w, h, pitch) cases.
- **W12b**: depth TS on those surfaces (W9's code), and `resolve_depth` reads
  the TS first. A tile whose entry is the clear code takes the clear value's
  float, with no read of the surface. This is shadow's and refract's 30 to
  150 ms (`gc-tiled-targets.md` change 3).
  - Host test: a synthetic TS, with cleared tiles giving the clear float and
    written tiles giving the converted words, bit-exact against the full read.
  - If the texture unit samples D24S8 (depth-sample-gc), W12b goes: the
    sampler reads the TS itself (one-level depth textures,
    `etnaviv_texture.c:151-156`).

### W13. The window tiled, resolved at the swap (optional, last)

As `gc-tiled-targets.md` step 6: a shadow of the EGL back buffer, with the
frame-end resolve of W4 recorded in the last kick before
`finish_previous` (`src/gl/egl.rs:2413`), so the window copy
(`swap_window_buffers`, `:2325`) reads resolved pixels. glReadPixels on the
window goes through `gpu_idle_for_cpu`'s `finish`.

- Host tests: the swap's last stream ends with the RS resolve, and glReadPixels
  on the window reads after it.
- Highest risk: the LCDIF must never scan a buffer being written
  (`imx8mp-frame-floor.md`, #923).

## Order, dependencies and risk

History: the order and risks as designed, for the knob `gc_tiled_rt` and the
shadows, which are deleted (issue #24).

| item | depends on | board gate before it ships on | gain (model) |
|---|---|---|---|
| W1 | gc-groundwork-mod not needed | none | none |
| W2 | W1, tiled-copy-rs | none | none |
| W3 | gc-groundwork-mod (layout), resolve-wide, resolve-own-kick | none | none |
| W4 | W2, W3 | session A (knob) | none by itself; costs three 800x600 RS copies in the host model (`gc-slow-host-counts.md`) |
| W5 | W4, gc-early-z | session A | terrain 0.75 to 1.6 ms (`gc-terrain-overdraw.md`) |
| W6 | session A | none | as W5 |
| W7 | W4, gc-ts-words | gt-tiled-probe (iii): **go** (arms 0 to 3 `YES` on the Armadillo-X2; W7 keeps 128B TILED; `gc-ts-probe.md` "Result (item x2-ts-probe-c)" and "Result (item x2-ts-probe-d)") | none |
| W8 | W7 | probe arms 0 and 1 `YES` (**met**, `AUTO_DISABLE` as written), then an X2 run of the PE updating the TS | RS-fill bytes, not jobs ("RS other" 9, 3, 4 a frame unchanged, `gc_scene_kicks_tiled`): terrain's 1.92 MB colour fill becomes a 7 680-byte TS fill, 0.24 to 0.96 ms, plus 0 to 0.96 ms of resolve read, 0.24 to 1.9 ms as wired; -1.3 to +3.4 ms with W10 to W12; shadow, refract 0 as wired, refract -1.9 to +7.7 ms with W10 to W12 (`gc-slow-host-counts.md`) |
| W9 | W3, W8 | W8's gate (probe half met, colour arms 0 to 3 `YES`), then an X2 run with a depth-TS check: **open**; no probe selector covers the depth TS, so W9 is built host-only behind `gc_tiled_rt` (item w9-ts-depth) | RS-fill bytes, not jobs: terrain's 1.92 MB depth fill becomes a 7 680-byte TS fill, 0.24 to 0.96 ms, 0.5 to 2.9 ms with W8's colour; shadow 0.96 to 3.84 ms only with W12 (`gc-slow-host-counts.md`) |
| W10 | W4, tiled-copy-rs | an X2 run | terrain 4 to 6 ms (the part tiled-copy-rs has not already taken) |
| W11a, W11b | W10, mip-one-kick | an X2 run | the chains' resolves, and texture-cache locality (unmodelled) |
| W12a, W12b | gt-tiled-probe (ii), depth-sample-design | gt-tiled-probe (ii) and (iii), then an X2 run: (iii) **met** for W12b (after W9); (ii) **answered** for W12a: the PE's super-tiled depth is `Interleaved`, so W12a follows a host fix of the CPU paths' order (`layout::SUPER_ORDER` is `Drm`) | shadow and refract 30 to 150 ms, if the CPU resolve stays |
| W13 | W8 | an X2 run, every scene | terrain about 2 ms |

Why W1 to W5 is the least risk for terrain's early depth:

- **Nothing a CPU reads changes layout.** The storage is written back in the
  kick that renders it. The depth surface it uses is one only the PE touches
  (W3's rule).
- **Every register combination is one Mesa emits on this part**: a TILED colour
  target under SINGLE_BUFFER(2) with a super-tiled depth (Mesa's 128-bit
  targets), early depth from one decision, and an RS tiled→linear copy (Mesa's
  transfer and flush path).
- **The PE's TILED write is proven** on this board for 64-bit pixels (gl_test
  44, `wide_target.rs:25-32`).
- **The RS reads a TILED (not super-tiled) source on the board**: the TS
  probe's K0 control matched on the Armadillo-X2 (`gc-ts-probe.md`, "Result
  (item x2-ts-probe-c)"); #8's 4x scratch was super-tiled and came back empty.
  **What is not proven** is the RA's early depth against a super-tiled depth
  surface under SINGLE_BUFFER(2). Session A answers it with the knob. Turning the knob off restores today's
  streams byte for byte. (Answered since: "What this note does not settle".)
- **No TS is needed**, so it never depended on the TS probe.

## Plan #310: what it shares with this work

Plan #310 is changing the `src/vivante` texture formats for ES 3.0 and the GL
core's texture classes (`docs/notes/gl-texture-classes-es3.md`). The overlap:

- **`texture.rs` `format_words`** (`vivante/texture.rs:349`). #310 adds `gc_texfmt` arms
  (`gc_texfmt`, `vivante/texture.rs:98`) and format_ext words. W10 and W11 change the ADDRESSING argument and
  CONFIG1's HALIGN (`:371`, `:403`). Keep HALIGN a parameter of
  `format_words` (today the `tiled` flag is its only layout input), so the two
  edits touch different lines.
- **`texture.rs` `build_descriptor`'s LINEAR_STRIDE and level addresses**
  (`vivante/texture.rs:532`, `:586-595`). #310's 64-bit and 128-bit classes go through the
  tiled copy here (`copy_bpp`). W10 and W11 add a third source, the shadow, in
  the same `match`.
- **`tiled_copy.rs` `wide_texels` and `copy_bpp`** (`:167-178`). #310's
  classes decide which textures copy. W10 narrows `wanted_vs` for shadowed 2D
  textures only.
- **`backend.rs` `pe_color_format`** (`:360`), `GC_INTEGER_RT_FORMATS`
  (`:393-409`) and `ms_rs_format` (`:1619-1625`). W4's "4 bytes a pixel, a
  format the PE draws" rule and the RS format of the resolve come from these.
  Make the RS format one function, `rs_format_of(surf)`: A8R8G8B8 for every
  4-byte class (a bit copy), R5G6B5 or A4R4G4B4 for 16-bit, and none for
  64-bit (the RS copies no 64-bit format, `wide_target.rs:22-23`). #310's new
  render-target classes then get a shadow, or not, from that one place.
- **`wide_target.rs`**: #310's 64-bit integer render targets are its current
  users (`:3-4`). W4 generalises the module by bpp and must keep their
  CPU-retire path.
- **The GL core**: only `src/backend.rs` `storage_current` (W4, one arm). No
  texture-class or `src/gl/texture.rs` change is needed. `storage_back` and
  `settle_texture` already call it (`src/gl/texture.rs:991-996`, `:1024`).

Rebase each W item on the current origin/main before the pull request's CI gate
runs. Grep `tests/` and `src` for struct literals of anything that
gains a field (`GcDraw`, `wide_target::Entry`, `ds_cache::Surface` are
private; `YakoglBackend` is not touched by any item).

## Session A: the run sheet

**History: this sheet cannot be run from main.** The knob `gc_tiled_rt` and
its images' options are deleted (issue #24). What the session was to answer
is answered by the code that shipped or can no longer be run ("What this note
does not settle").

**Session A (2026-11-29): the knob-on arm ran, measured on the Armadillo-X2.**
One three-scene glmark2 image with `CONFIG_GLMARK2_GC_TILED_RT=y`, read from
the console. The picture means matched, and the run passed with 0 GL errors,
0 GPU resets and 0 refused draws. W4 and W5 cost nothing on the board and
gained nothing measurable. The figures and the verdict line are not kept in
this note (owner's rule of 2026-12-06): a board result is its slice directory
`tools/cts/log/<date>-x2-glmark2-<sha8>/`. The run was **not green** by the
rule below. The lent machine's key does not survive the reset, so there was no
`verdict=done`. There was no same-commit off arm and no gl_test cases 3, 44 or
169. W6 stays undecided. W7 to W9 were closed then; the TS probe has since
opened them (`gc-ts-probe.md`, "Result (item x2-ts-probe-c)").

**Session A (2026-11-25): stopped, not run.** The podman container
`slint-launcher` runs with autostart on, and `tools/board.sh x2 run` refuses a
jump while a container runs; the plan's rules forbid stopping it and the owner
did not answer. No measurement exists (`x2-glmark2-slow-scenes.md`, "Stop,
2026-11-25: session A not run"). **W6 stays undecided (it waits for plan #351); W7 to W9 are
wired behind the knob, then default off (the slices are named under "What the X2
slices say").** The rule for when a session runs (noise threshold
+-3 ms per scene; the table's W6 to W9 rows above hold the gates):

- W6 (default on): go if session A is green, the on arm's pictures match, and
  terrain on minus off is at most +3 ms with shadow and refract within +-3 ms.
  Hold if a picture or a case differs or the delta is above +3 ms (narrow the
  W4 rule first). Drop if the knob costs more than +3 ms on terrain and no
  narrowing recovers it.
- W7: go only if probe (iii) shows a TS clear and resolve landing at the back
  end's addresses (arm 0 `YES`); hold while that is unanswered; drop if it
  answers no. **Answered: go** (item x2-ts-probe-c, the Armadillo-X2; arms 1
  to 3 `YES` too, item x2-ts-probe-d).
- W8: go only after W7 is go and an X2 run confirms the colour TS; otherwise
  hold; drop with W7. The probe half is met with `AUTO_DISABLE` (arm 1
  `YES`, item x2-ts-probe-d).
- W9: go only after W8 and a depth-TS check on an X2 run; otherwise hold; drop
  with W8. Session A moves only W6. **Wired:** behind `gc_tiled_rt` (item
  w9-ts-depth, then default off); no probe selector covers the depth TS
  (`gc-ts-probe.md`), so the knob was left off by default.
- W12a: go only after the CPU depth paths use the order case 247 mode 1
  found (`Interleaved`, item x2-ts-probe-d): **met** (item
  super-order-depth), and W12a is built behind `gc_tiled_rt` (item
  w12a-depth-tiled); the X2 A/B run of shadow and refract is the `abw12a`
  slice. W12b with
  W9.

The X2 session that W4 and W5 name ("Board check (session A ...)", above). It
only measures: no code changes, and no default moves (W6 is a separate item,
ordered after plan #351's i.MX8MP board run). Every fact below is read from the
tree. No board address, host name, UART path or credential is written here,
and none may go into a record.

### Before any jump

1. **One commit.** `git fetch origin`, `SHA=$(git rev-parse origin/main)`, the
   same `SHA` for every image. It must carry W1-W5. Check, and stop with no
   board touched if any of these finds nothing:
   - `git grep -n 'TS_COLOR_STATUS_BASE' $SHA -- src/` (W1; today it finds
     nothing, "What exists today" above);
   - `git grep -n 'gc_debug_set_tiled_rt' $SHA -- src/ driver/samples/` (the
     knob and both samples' calls, `driver/samples/zephyr/glmark2/src/main.cpp:1783-1786`,
     `driver/samples/zephyr/gl_test/src/main_imx8mp.c:597-604`);
   - `git grep -n 'early_z::' $SHA -- src/vivante/backend.rs` (W5's
     `early_z::pe_bits` and `early_z::ra_word`, W5 "Touches" above);
   - `git ls-tree --name-only $SHA tests/gc_tiled_rt.rs` (the host test of
     W4 and W5, "Host tests" of each).

   Write down `SHA` and `<sha8>` (its first eight characters).
2. **Reachability from the leased worker, first.** This is the cause of the
   2026-11-11 stop (`docs/notes/x2-glmark2-slow-scenes.md:41-54`): ping by the
   board's name (`BOARD_HOST` from the environment) and ssh with the
   persisted key, not a per-task forward. Then `tools/board.sh x2 status`
   (reads the board, no jump). Any failure: no image is built for the board,
   no jump is made, the report says the session did not start and why.
3. **Two images from `SHA`, knob off and on, both from `origin/main` only.**
   `tools/cts/x2-glmark2-scenes.sh` refuses a commit that is not an ancestor of
   `origin/main`, tracked changes when it builds `HEAD`, and an image without
   `gc_wdog_arm: armed` (`tools/cts/x2-glmark2-scenes.sh:29-32`, `:357-368`,
   `:405-406`); `tools/board.sh` refuses such an image too (`tools/board.sh:127-129`).
   Check each image with `grep -aF 'gc_wdog_arm: armed' <zephyr.bin>`.
   `NETBOOT_NO_WATCHDOG=1` is never set; the script unsets it and
   `BOARD_UART` for every board call (`x2-glmark2-scenes.sh:33`, `:421`).
   - glmark2: `--commit "$SHA"` is the off image; the on image adds
     `--conf CONFIG_GLMARK2_GC_TILED_RT=y`, the only key accepted
     (`x2-glmark2-scenes.sh:19-22`, `:321`). On rows read `<sha8>+tiled_rt` in the commit column
     and their directories get `-tiled_rt`, so both arms share one `<outdir>`.
   - gl_test: `IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh <name> <first case> [-D...]`
     builds `armadillo_x2/mimx8ml8/a53` into `$IMX8MP_OUT/x2/<name>` with
     `CONFIG_GC_BOARD_WDOG_SELF_ARM=y` by default
     (`tools/cts/imx8mp-gltest-build.sh:21-23`, `:56-59`;
     `tools/cts/imx8mp-env.sh:18-22`). A sweep covers 48 case numbers from
     the first case (`GC_GL_TEST_SWEEP_FIRST`, `driver/samples/zephyr/gl_test/Kconfig:237`), so
     cases 3 and 44 come from first case 0 and case 169 from first case 144
     (selector = case - first, `imx8mp-gltest-build.sh:8-9`: 3, 44, 25). Four
     images, each pair off and on, the on ones with
     `-DCONFIG_GL_TEST_GC_TILED_RT=y` (`GL_TEST_GC_TILED_RT`, `Kconfig:395`). Build from a
     `git worktree add --detach` of `SHA`, never from a tree with changes.
   - `--dry-run` (the script) and `DRYRUN=1` (the build script) touch no board;
     run them first (`x2-glmark2-scenes.sh:40-41`,
     `imx8mp-gltest-build.sh:25`).
4. **Resources and the console.** `target:x2` and `target:x2-console`, and
   optionally `target:x2-display`. The console only reads: no character is
   sent to it, and `target:x2-display` (the NanoKVM) is observation only.
   `BOARD_UART` comes from the environment only (`tools/board.sh:205-211`).
   Never `target:imx8mp*`, `am62p*`, `rpi4*`, `rpi5*`, the NanoPC-T6 or the
   STM32MP257F-DK. Nothing is installed or persisted, the eMMC boot
   partitions, the U-Boot environment and swupdate are not touched, and the
   board is left as found (`docs/notes/gc-ts-probe.md:106-108`, `:683-697`).

### The order

Terrain, shadow, refract, then gl_test cases 3, 44 and 169. Each is run off,
then on, from the one `SHA`:

| # | what | off, then on |
|---|---|---|
| 1 | terrain | one script call each: a run without a selector, then PERF pages `0x1000`, `0x1001`, `0x1003` (and `0x1004` when `gm_perf_page.h` has five pages), `x2-glmark2-scenes.sh:377-381` |
| 2 | shadow | the same |
| 3 | refract | the same |
| 4 | gl_test case 3 (the case that hung when the two halves disagreed, W5 above) | one boot each |
| 5 | gl_test case 44 (the 64-bit shadow) | one boot each |
| 6 | gl_test case 169 (the depth canary) | one boot each |

The glmark2 scenes go before gl_test so that a case 3 hang in the on arm
still leaves their numbers.

### The invocations

From the checkout of `SHA` with `ZEPHYR_WS` and `GLMARK2_SRC` set
(`x2-glmark2-scenes.sh:43-46`, `:354-355`), `BOARD_HOST` from the environment,
and `<outdir>` outside the tree. One scene a call, so a stop is read between
scenes:

```sh
tools/cts/x2-glmark2-scenes.sh --dry-run --commit "$SHA" <outdir> terrain shadow refract
tools/cts/x2-glmark2-scenes.sh --dry-run --commit "$SHA" --conf CONFIG_GLMARK2_GC_TILED_RT=y <outdir> terrain shadow refract
tools/cts/x2-glmark2-scenes.sh --commit "$SHA" <outdir> terrain
tools/cts/x2-glmark2-scenes.sh --commit "$SHA" --conf CONFIG_GLMARK2_GC_TILED_RT=y <outdir> terrain
# the same two lines for shadow, then for refract
```

Each call runs `tools/board.sh x2 run <image> <logdir> <name>` once a run
(`x2-glmark2-scenes.sh:414-425`; usage `tools/board.sh:10`), with `SEL` set to
the page selector. The gl_test boots, one case each, the image of its first
case:

```sh
env -u NETBOOT_NO_WATCHDOG -u BOARD_UART SEL=3  tools/board.sh x2 run <gt0-off image>   <logdir> gt-case3-off
env -u NETBOOT_NO_WATCHDOG -u BOARD_UART SEL=3  tools/board.sh x2 run <gt0-on image>    <logdir> gt-case3-on
# SEL=44 on the gt0 images (gt-case44-off, -on); SEL=25 on the gt144 images (gt-case169-off, -on)
```

`tools/board.sh x2 stage <image> <logdir>` goes as far as the jump and never
calls it (`tools/board.sh:86`): use it to check an image and the board
again without a jump.

### The words to quote

- **The verdict line**, verbatim, one per run (`tools/board.sh:168-171`, `:1439`):
  `board.sh x2 <name> rc=<rc> verdict=<v> boot=kexec-dev DEV boot_verdict=<bv> result=<...> resets=<n> record=<w0,w1,w2> back_after=<s>s`.
  A kexec-dev run says `DEV` and is never a row (`tools/board.sh:34`).
  `verdict=done` is the only pass; `done_with_resets` is not clean
  (`tools/board.sh:173`).
- **The record words**: the `record=` field, three words on the X2, w3 is not
  stored (`tools/board.sh:1698`). For a PERF page, quote the words and the
  decoded `v0..v3` (`yakogl-tools record --words 3`,
  `x2-glmark2-scenes.sh:280-288`): page 0's `v1` is the frame in us and gives
  `ms/frame` (`:25`); pages 1, 3 and 4 give the swap and kicks, the GPU and
  the CPU fallbacks (`driver/samples/zephyr/glmark2/src/gm_perf_page.h:17-34`).
- **gl_test**: the CASE record of cases 3, 44 and 169 (status, first bad check,
  got, want; `imx8mp-gltest-build.sh:8-9`).
- **The arm is the console's**: the on images print `glmark2: gc_tiled_rt=1 ...`
  (`main.cpp:1786`) or `gc_gl_test: gc_tiled_rt=1 ...` (`main_imx8mp.c:603`).
  An "on" row without its line is not an on row; an off row has neither.
- The `resets=` field is quoted as it is, never folded into a pass.

### The records

`<logdir>` is `records/x2/`. Each run writes
`records/x2/<YYYYMMDD-HHMM>-<name>-<sha8>/` with `meta.txt`, `console.txt`,
`INDEX.txt` and the backend's files (`tools/board.sh:196-203`), gitignored
(`.gitignore:9-10`); the copies are redacted (IPv4 to 192.0.2.n, the board's
host name to `<board-host>`, `tools/board.sh:203-204`). A note quotes
the verdict line and the words only. The `*.out` and `table.tsv` of
`x2-glmark2-scenes.sh` are read before anything of them is quoted: no address,
UART path or credential.

### Green, and a picture match

- **Green**, per arm: every run ends `verdict=done` with `resets=0`; the marker
  and (on) the knob line are in the console; the glmark2 table has an
  `ms/frame` for each scene; gl_test cases 3, 44 and 169 each end with a CASE
  record that passes; the on arm's page 4 fallbacks are no worse than off's.
  Session A is green when both arms are. A cost row is not a verdict: the
  criterion does not judge speed, and W6 is not decided here (it needs green
  and a match, and is ordered after plan #351's board run).
- **A picture match**: the on arm's picture equals the off arm's for terrain,
  shadow and refract. The compared value is the scene's picture value
  (five probes, crc16 of a 40x30 grid, the crc of the channels `>> 4`, the
  mean colour, `black`; `main.cpp:357-435`), which a console prints as the
  `glmark2-picture:` line (`tools/board.sh:284-285`, `main.cpp:105`, `:512`).
  Quote it for both arms from the X2 console record; `target:x2-display`
  corroborates by eye and a picture seen without a value is written as such.
  Equal crc16 is a match; a different one is a match only inside the picture
  value's tolerance (`driver/docs/glmark2.md`, "The picture value"), the
  quantised crc and the mean decide. `black`, or a difference above it, or a
  case that passes in one arm only, is a mismatch: the knob stays off and the
  row says so.

### Console-green (X2, one-boot A/B images)

A grade of its own, for the X2 only, and never written as `green`. A lent task
machine's ssh key goes into the board's tmpfs for one lease and is lost at the
first reset, so a jump from a lent worker always ends `verdict=not_back` and
the stop rules then end the session
(`x2-glmark2-slow-scenes.md`, "Why no turn from a lent machine can make
session A green"); this is plan #355's planner decision for that third route.
An arm is console-green when all four of these hold:

- **(a) One-boot A/B image.** The arm is read from a single boot that runs both
  knob states, from the A/B options added by plan #355's items `ab-glmark2` and
  `ab-gltest` (glmark2's `CONFIG_GLMARK2_GC_TILED_RT_AB`, or the gl_test A/B
  option; their exact spelling is those items' to settle and this rule does not
  depend on it). An arm whose two knob states came from two separate images or
  two separate boots is not console-green.
- **(b) The one boot's console record is whole.** It carries the watchdog
  marker `gc_wdog_arm: armed` (`x2-glmark2-scenes.sh:119`, `tools/board.sh:588`),
  both knob lines — the on arm's `glmark2: gc_tiled_rt=1 ...` or
  `gc_gl_test: gc_tiled_rt=1 ...`, and the off arm's own line ("The words to
  quote" above) — and then either an `ms/frame` and a `glmark2-picture:` line
  (`main.cpp:1421`) for every scene and every arm of that boot, or the CASE
  pass record for every case and every arm. A scene or a case missing from the
  record leaves the arm not console-green.
- **(c) The board is shown back in Linux.** The same console record shows the
  board back in Linux after the reset, inside the runner's limit, so the
  `not_back` comes from ssh finding no key and not from a hang. Without that
  line the run is the hang the stop rules name, and no grade is given.
- **(d) The verdict line is quoted as it is.** The run's own
  `verdict=not_back` line, with its `resets=`, `record=` and `back_after=`
  fields, quoted verbatim beside the console record ("The words to quote"
  above). The verdict is never rewritten to `done`.

Console-green may support W6 only as the input to a later W6 decision item. It
changes no default by itself, it does not make session A green (session A is
green only when every run ends `verdict=done`), and it does not answer W7 to
W9: whether the TS works is the probe's answer (W7's gate answer), not the
console's.

The stop rules are unchanged. A lease that gets one jump yields one
console-green grade per image and no further jump ("The stop rules" below); a
hang, a `failed` or `died_after` verdict, and a fence timeout are still the
finding, and a run that ends any other verdict is still a row.

### The stop rules

- A run that does not come back (`board.sh` rc 5 or 6, `verdict=not_back`): the
  whole session stops, no retry, the board is released and the report says it
  needs a person (`x2-glmark2-scenes.sh:35-38`, `:467-470`; `tools/board.sh:2774`).
  The runner's limit is the limit (1500 s in all for x2 kexec-dev,
  `tools/board.sh:370-371`, `run_kexec` `:2774`): it is not raised and `NETBOOT_NO_WATCHDOG=1`
  is not set.
- A refused run (rc 3): stop, nothing retried (`x2-glmark2-scenes.sh:36-37`);
  the cause is reported.
- A hang or `failed`/`died_after` verdict of an on arm run: that is the
  finding. No retry and no further on run in the session; the off rows taken
  stay valid. A fence timeout is the hang's own sign (`gc-ts-probe.md:100-105`).
- Any other verdict that is not `done` (rc 4) is a row, and the next run goes
  on (`x2-glmark2-scenes.sh:37-38`).
- The frame is `gc-ts-probe.md:87-108`: the supervisor feeds the self-armed
  WDOG1 and resets the SoC, so a hang is a verdict, never something to wait out.
- At every stop the board is left as found, `tools/board.sh x2 status` is run
  once more and quoted, and nothing goes into `README.md`.

### Where session A's results go

X2 numbers are development measurements (`x2-glmark2-scenes.sh:25-27`). A
board result is its record, and the record is a slice directory, never a row
in a note (owner rule of 2026-12-06, `CLAUDE.md`, "A board result is its
record"):

- The glmark2 and gl_test A/B results become slice directories
  `tools/cts/log/<date>-x2-glmark2-<...>-<sha8>/` (and the gl_test slice
  beside it; `tools/cts/log/README.md`), made from the one-boot A/B console
  with `tools/cts/x2-glmark2-scenes.sh --ab-slice` (read the script's usage).
  Each says in its README that it was measured on the Armadillo-X2, carries
  the knob arm in `cases.tsv` (`gc_tiled_rt=off|on`), keeps the run's own
  `verdict=` line, and is checked by `python3 tools/cts/slices.py check <dir>`.
  A pull request with a result adds that directory and nothing else.
- `docs/notes/x2-glmark2-slow-scenes.md`, `gc-slow-terrain.md` and
  `gc-slow-shadow-refract.md` gain the cause and the gain or loss per scene in
  words, with the slice paths. They never carry the figures. The terrain
  prediction in `gc-terrain-overdraw.md` stays a prediction, compared against
  the slice in words and not edited.
- The console-green grade ("Console-green (X2, one-boot A/B images)" above)
  is written into the slice's README or notes as a word beside the
  `verdict=` line, never in place of it and never as `green`.
- "What this note does not settle" below loses the bullets session A answers,
  each replaced by the slice path that answers it.
- The report gives the comment texts for #1204, #1106 and #15, and the title
  and text of a new issue for each new defect. Agents never run `gh`.

## Rule: TS register writes belong to the PE group, and a change of TS state must reach it

History: W7 to W9 are deleted (issue #24), and `emit_pe_state` writes no
`TS_COLOR_*` or `TS_DEPTH_*` register today (`TS_MEM_CONFIG` is 0). The rule
holds for any later wiring.

W7 to W9 wrote the `TS_COLOR_*` and `TS_DEPTH_*` registers from
`emit_pe_state`, so they sat in `Group::Pe` (`dedup.rs`, `enum Group`), the group that
`dedup::group_keyed` skips when its key is equal (`backend.rs:3081`). Two
consequences, both checked at that time by the W7 host test:

- `pe_key` (`backend.rs:2868`) must key every input of those words: the TS
  base, the valid bit and the clear value. A TS word the key does not name is
  skipped on a draw that needs it written.
- A TS state that changes outside a draw (a fast clear, a resolve that
  leaves the TS valid or not, a CPU zeroing of the TS buffer) calls
  `dedup::invalidate()` (`dedup.rs:166`), as every kick that touches colour or
  depth state already does, so the next draw writes the group whole.

Room is speed only: a group longer than its `ROOM` is written whole and not
kept (`dedup.rs` tests, `TS_REGISTERS_W7_W9`).

## Owned storage (issue #24) and the tiled paths

**One storage for a colour texture.** Under the GC7000's own table an
uncompressed colour texture, and a colour renderbuffer that stores one sample a
pixel, is owned TILED storage with 16x4 padding (`vivante::owned`,
`gc-tiled-storage.md`). Its draws carry `GlesDraw::target_tiled` bit 0 and
`backend::owned_target` is true: the back end renders in place
(`g.owned_rt`, found by `backend::owned_takes`) and the texture is
sampled in place. There is no shadow, and no shadow means no tile-in, no
copy back, no W8 fast clear and no W9 depth TS.
The draw's depth surface is the depth image's own super-tiled storage
(`backend::owned_depth`), and early depth
follows from that surface, so what is lost is the shadow and what hangs off
it, not every tiled path. There is no twin and no switch.

**So `gc_tiled_rt`, `gc_tiled_sample` and `gc_tiled_chain` reached none of an
owned target**, and they are deleted with the code they switched and the
tests that pinned it on linear storage (`tiled_rt.rs`, issue #24).

**No tile status.** Owned targets have none today: no draw path
fast-clears one, and the PE writes every tile.

**What is open.** If W7 to W9's tile status is wanted, it would be wired to
the owned level itself: the texture's storage as the surface, no tile-in and
no copy back, and a TS buffer of the owned layout's size (16x4 padding, not
the shadow's 4x4), with `owned_target_refusal`'s refusals kept. A draw with
no colour target gets SINGLE_BUFFER 2 but not early depth: the
`ColorLayout::Absent` arm of `early_z.rs` has no caller since the knob went
(W12a's no-colour arm took it only with the knob on). The W4 half of the shadow's gain disappears with owned storage
by design.

## What this note does not settle

- The RS rate for an 800x600 tiled→linear copy, and so W4's cost. This can no
  longer be run as session A: W4's copy is deleted.
- Answered by the code that shipped: the RA's early depth against a
  super-tiled depth surface when the colour is TILED under SINGLE_BUFFER(2).
  Owned targets take early depth so, with no knob (`backend::tiled_ez`); the
  depth's base is on a page (`owned::SUPER_BASE_ALIGN`, which records what the
  board showed).
- The TS beyond the probe: the PE updating the TS on a draw, compressed tile
  data, and the depth TS. Every probe arm (0 to 3: 128B TILED, `AUTO_DISABLE`,
  256B with Mesa's `0x382`, SUPER_TILED) works on the Armadillo-X2
  (`gc-ts-probe.md`, "Result (item x2-ts-probe-c)" and "Result (item
  x2-ts-probe-d)").
- Answered by the code that shipped: the CPU depth resolve did not survive. A
  depth texture is sampled from its owned SUPER_TILED storage. (The depth
  layout under SINGLE_BUFFER(2) with SUPER_TILED is `Interleaved`, case 247
  mode 1, item x2-ts-probe-d.)
- How many of terrain's fragments early depth rejects: `gc-terrain-overdraw.md`
  models 0.019 to 0.030 of them in `make_grid`'s order, which the model finds
  already at the per-pixel floor. Session A's off/on measurement of it can no
  longer be run: the knob is deleted.
  The knob-on arm of 2026-11-29 bounds it from above: terrain with W4 and W5
  on was not measurably faster than off (see the slice directories
  `tools/cts/log/<date>-x2-glmark2-<sha8>/`).
  Early depth rejects too little to show in the frame, as the model said.
  No counter of rejected fragments was read.
