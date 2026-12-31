<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P: three mip levels a render for the PowerVR mipmap chain (design of candidate 2)

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `6a7021ec`, `074492c5`, `8b837abd`, `76ef6dac`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Plan #329 item pvr-mip-three-levels-design, issue #1199. Written 2026-11-07
at main `0afc6847`. Every line number is that commit's. Since `4370107f` and
`ea371491`, the commits of `am62p-slow-terrain.md` and `pvr-mip-tail-e1.md`,
no file this note cites under `src/pvr`, `driver/src` or `tools/shaders` has
changed, so their line numbers still hold. This is a design only: no code was
changed, built or run, and no board was used. Every figure is either a record
that a cited note or `9af85cd53:tools/cts/RESULTS.md` gives, with its commit, or a
prediction marked as one.

**Candidate 2** (`am62p-slow-terrain.md:241-265`): render level 1 from level
0 alone. Then render levels l+1, l+2 and l+3 from level l in one render with
three colour targets. An 800x600 chain then takes 4 renders (1; 2-4; 5-7;
8-9) and a 256x256 chain takes 4 (1; 2-4; 5-7; 8). This is route 3 of
`pvr-mip-fewer-kicks.md` (`:206-237`) with level 1 drawn alone. Drawing it
alone keeps levels 1 and 2, the only levels terrain's per-frame chains are
read at (`terrain-mip-usage.md:24-28`), as TPU samples. Those two levels stay
byte-identical to today's by construction.

**Verdict.**

- Today's render path already does most of it: one HWRT set for the chain,
  a separate store clip for each target, an end-of-tile program and a PDS
  data segment for 3 targets, three RGBA8 outputs within the four output
  registers, and the 3-target background clear.
- Four things are missing:
  1. The pitch of targets 1 and 2. It is derived from the width
     (`src/pvr/backend.rs:8918`), which is wrong for every NPOT level whose
     storage pitch is a larger power of two.
  2. A fragment program with three outputs.
  3. The draw that fills `targets[1..3]` for a mip render.
  4. The grouping of levels in `mip_chain_gpu`.
- All four are in `src/pvr/backend.rs`, plus one new shader, its list line
  and the regenerated `src/pvr/internal.rs`. Nothing changes in `driver/`, in
  `GlesDraw` or `GlesDrawTarget`, or in `tests/reference/pvr_internal.rs`.
- Terrain: 43 mip kicks a frame become 20, so 52 kicks a frame become 29.
- gl_test case 216: 40 kicks a frame become 21.

## (a) Does a render with three targets of different sizes work today?

The render this design needs, for source level l:

- slot 0 is level l+1;
- slot 1 is level l+2;
- slot 2 is level l+3;
- the frame is on level 1's grid, as every level frame is today;
- one full-screen quad over level l+1's extent.

| Part | Today's code | Works for three mip levels? |
|---|---|---|
| HWRT set and tile walk | The frame declares level 1's size, `d.target_w/h = hwrt.max(dst)` (`src/pvr/backend.rs:6151-6152`). That becomes the kick's size (`:8753-8754`), and the driver keeps one HWRT set per size (`hwrt_get`, `driver/rust/src/gpu/pvr/render.rs:703`; `HWRT_MEMBERS` = 4, `:85`). The ISP walks every tile of that grid: 475 tiles for 400x300 and 64 for 128x128 (`am62p-slow-terrain.md:191`). | **Yes.** Levels l+2 and l+3 are smaller than l+1, which is no larger than level 1, so all three lie inside the grid. The chain keeps its one HWRT set, so the pair recycling of 2026-10-16 does not return (`:6124-6131`). Each render still walks all the grid's tiles, as each level kick does today. |
| Store clip, slot 0 | `record_mip_level` sets `mip_clip` = the level's size (`:6148`). `frame_begin_with` moves it to `frame_clip` (`:5227-5229`). At flush, slot 0's maxclip is `frame_clip` (`:8903-8916`). | **Yes**, unchanged. |
| Store clip, slots 1 and 2 | Slot 1 and slot 2 each take their maxclip from their own `targets[slot].w/h` (`:8904-8905`, `:8911-8912`), in PBESTATE_REG_WORD1 maxclip_x/y (`pbe_reg_words`, `:918-928`). | **Yes.** A secondary target given its level's GL extent stores only that extent. |
| Pitch, slot 0 | `b.target_pitch = draw_pitch(d)` (`:5230`; `src/core/backend.rs:1266-1272`), which is `d.target_pitch` = the level's pitch (`:6153`). | **Yes.** |
| **Pitch, slots 1 and 2** | `let pitch = if slot != 0 { tw.wrapping_add(1) & !1 } else { b.target_pitch }` (`:8918`), the target's width rounded up to even. `GlesDrawTarget` has no pitch field (`src/core/backend.rs:813-825`; C mirror `src/backend.h:327`). | **No, for NPOT chains.** The storage pitch of level l is max(pw >> l, 1) for the power-of-two-rounded width pw (`mip_chain_layout`, `:6095-6111`). For the 800x600 chain (pw = 1024), widths and pitches are 200/256, 100/128, 50/64, 12/16 and 6/8 at levels 2, 3, 4, 6 and 7, so a secondary target would store its rows 56, 28, 14, 4 or 2 texels short of the next row. At level 9 (w 1, pitch 2, one row) the linestride is the same either way. Every level of a POT chain (256x256, 64x64) has pitch = w, so those chains would work as they are. **Missing.** |
| Targets handed to the frame | `frame_begin_with` sets `num_targets` (up to `PVR_BACKEND_MAX_RT`) and copies `d.targets[1..]` (`:5234-5239`). | **Yes.** |
| PBE state and source registers | For each target, `pbe_emit_words(addr, fmt, spos, j)` (`:8616-8678`, `:1014-1052`). An RGBA8 target takes one output register, so the three targets read registers 0, 1, 2 (`surf_out_dwords`, `:994-1000`), within the four (`:8638`, `ROGUE_CR_PIXEL_WIDTH_4REGISTERS` at `:8767`). | **Yes.** |
| End-of-tile program for 3 targets | `pvr_usc_eot3_words` (`driver/src/pvr_usc_eot_blob.h:72-76`, indexed by count at `:106-110`) is uploaded once per count (`driver/src/pvr_render.c:530-541`). Its DOUTU is handed over as `eot_doutu_src0_n[3]` (`pvr_render.c:483-490`; `driver/src/pvr_render.h:57`, `:71-74`; `src/core/osal_render.rs:20`, `:45-46`). The backend picks it by `nrt` (`src/pvr/backend.rs:8719-8725`). The PDS data always carries `PVR_BACKEND_MAX_RT` pairs (`:8728-8738`). | **Yes.** No driver change is needed. |
| Background clear of 3 targets | The level frame clears its background (`d.do_clear`, `:6158`). With 2 or 3 normalised 8-bit targets, `mrt_clear_dwords` answers 3 (`:2036-2046`), and the frame uses `bg_kick3_off` (`:8937-8941`) and fills all three clear registers (`:8780-8783`). | **Yes.** |
| Fragment program | `mipgen.frag` has one output, `o_color = texture(u_src, gl_FragCoord.xy * u_scale)` (`tools/shaders/internal/es/mipgen.frag:20-23`). It is uploaded as `mipgen_fs` (`src/pvr/backend.rs:1625`, `:3229`, `:3278`). The GC7000 also uses `mipgen.frag` (`tools/shaders/precompiled.list:192`). | **Missing**: a new program with three outputs (part (b)). It must be a new file, because `mipgen.frag` is shared with the GC7000. |
| The draw | `record_mip_level` fills `target_*` alone, never `targets[1..]` or `num_targets` (`:6149-6155`). Its block is two floats (`:6143`, `:6192-6193`; `FbLoad::mip_scale`, `:1903`). | **Missing**: a draw that sets three targets and a block of 12 dwords. |
| The grouping | `for l in 1..=last { record_mip_level(..) }` (`:6268-6278`). | **Missing**: level 1 alone, then groups of up to three. |
| Frame boundaries | Each mip draw has its own `target_gpu`, so `frame_ends_here` (`:5724`) closes the frame before it, as today. | **Yes.** |

Not missing, but never run on a board:

- One render whose emits have **different** maxclips and pitches. The
  3-target renders that have run on the board are gl_test 106 `mrt3`
  (`:2030-2035`, `:8776-8779`), with targets of one size.
- E1's tail patch is the first internal draw with two emits of different
  sizes (`pvr-mip-tail-e1.md:62-65`, `:768-770`), and it has run on the host
  only.

A fault there would show as a hang or a wrong probe in case 216, so case 216
runs first and alone, as in E1's procedure.

### The missing pitch: two ways

1. **A field `pitch` in `GlesDrawTarget`.** It is an ABI change:
   - the Rust struct (`src/core/backend.rs:813-829`) and its C mirror
     (`src/backend.h:327`);
   - 42 struct literals in 9 files (`grep -rc 'GlesDrawTarget {' tests src`:
     `src/pvr/backend_tests.rs` 20, `src/vivante/backend_tests.rs` 8,
     `src/v3d/backend_tests.rs` 4, `src/core/backend.rs` 3, `src/gl/draw.rs` 2,
     `tests/es3_pvr_modf.rs` 2, and one each in `src/pvr/backend.rs`,
     `src/vivante/mipmap.rs` and `src/v3d/state.rs`);
   - a pitch to fill in from the GL core's `resolve_targets` for each
     attachment.

   This is the case of CLAUDE.md's first failure, and it touches files of
   #325, #310 and #308.
2. **A pitch kept inside the backend, as `mip_clip` is.** Add a field
   `mip_pitch: [u32; PVR_RENDER_MAX_RT]` beside `mip_clip`
   (`src/pvr/backend.rs:1651`). The mip draw sets it, and `frame_begin_with`
   moves it into a `frame_pitch` and zeroes it, as `:5228-5229` does for the
   clip. `:8918` then becomes `if slot != 0 && b.frame_pitch[slot] != 0 {
   b.frame_pitch[slot] } else if slot != 0 { tw.wrapping_add(1) & !1 } else
   { .. }`. Only `src/pvr/backend.rs` changes, and no app draw is affected:
   the field is zero outside a mip frame.

**Way 2 is the design.** It is what E1's patch already does for its clip
(`pvr-mip-tail-e1.md:291`).

## (b) The fragment program: `mipgen3.frag`

Inputs:

- `u_src`, level l bound alone: one level, linear filters, CLAMP_TO_EDGE, as
  `record_mip_level` binds it (`src/pvr/backend.rs:6170-6187`).
- A 12-dword block: `u_l1`, `u_l2`, `u_l3` = (1/W, 1/H, W, H) for levels
  l+1, l+2 and l+3, each 1/W and 1/H computed in f32 exactly as `:6143` does
  (`1.0 / dst.w as f32`).
- When the render has two targets, `u_l3` is zero and output 2 is not
  emitted. The render {8} of a 256x256 chain has one target and stays a
  `record_mip_level` kick.

With `Q(v)` the 8-bit pack and `T(L, c)` the TPU's bilinear sample of level
L at c, pixel (x, y) (`gl_FragCoord.xy` = (x + 0.5, y + 0.5)) writes:

| Output | Level, extent | Taps of level l | What it computes |
|---|---|---|---|
| `o0` | l+1, W1 x H1 (the quad's viewport) | 1 | `texture(u_src, gl_FragCoord.xy * u_l1.xy)`: `mipgen.frag`'s statement, with the same sampler, the same coordinate bits and the same output pack, so `Q(T(L_l, c1))` is **byte-identical by construction**. This is the 2x box on an even step and the bilinear sample of the nearest four on an odd one (`mipgen.frag:7-12`). |
| `o1` | l+2, only if x < W2 and y < H2 | 4 | Today's level l+2 is `Q(T(L_{l+1}, c2))` with c2 = (x + 0.5, y + 0.5) * u_l2.xy. In the ALU: u = c2 * (W1, H1) - 0.5, i0 = floor(u), f = u - i0. The four corners i0 + {0,1}^2 are clamped to [0, W1-1] x [0, H1-1]. Each corner's value is a leaf: `Q(T(L_l, (i + 0.5) * u_l1.xy))`, computed as `o0` would compute it at that pixel, with (float(i) + 0.5) exact, so the coordinate bits are the level kick's. The result is `Q(mix(mix(t00, t10, f.x), mix(t01, t11, f.x), f.y))`. On an even step f = 0.5 and this is the 4x box of level l, rounded at each step as the iterated chain rounds. On an odd step it is the bilinear of today's per-level kick, with the TPU's arithmetic replaced by the ALU's. |
| `o2` | l+3, only if x < W3 and y < H3 | 16 | The same bilinear over four level-l+2 values. Each of those is `o1`'s computation at its clamped corner (4 leaves each), so the result is the 8x box of level l on even steps. The 16 leaves are the 4x4 block of level l+1 on an even step. On an odd step neighbours may share leaves, but the program does not deduplicate them. |

Rules the program must keep:

- **The leaves outside uniform control flow, or `textureLod`.** `o1` and
  `o2` sample inside a branch on gl_FragCoord, so their 20 taps are
  `textureLod(u_src, c, 0.0)`. With a one-level sampler whose min and mag
  filters are both linear, that selects the same filter as `texture()`
  (`pvr-mip-tail-e1.md:729-733`, E1's leaf). `o0` stays `texture()`
  outside any branch, word for word as `mipgen.frag` writes it.
- **The intermediate `Q` is the output pack's rounding.** Today each level
  goes to memory through our compiler's pack (`source_format` 8 per channel,
  `src/pvr/backend.rs:1037-1041`; `pck.u8888` with `rtz = 0`, round to
  nearest, `src/shaderc/online/powervr/assemble.rs:1189`, as
  `pvr-mip-tail-e1.md:628-630` cites it). The program's `Q` must round ties
  the same way. On an even step a tie happens whenever a + b + c + d = 2
  mod 4, so even steps are affected too. The program writes `Q` as one
  macro, `floor(v * 255.0 + 0.5)` (E1's choice, `pvr-mip-tail-e1.md:492`) or
  `roundEven(v * 255.0)`. Which one is decided by E1's board read-back
  (`pvr-mip-tail-e1.md:693-715`). If it cannot be read, the host test pins
  the macro and the board's dEQP run decides (part (e)).
- **Odd steps take E1's coordinate arithmetic.** `u = (p + 0.5) * u_lk.xy *
  (W, H) - 0.5`, then floor, the fraction and the clamp: E1's `DOWN` macro
  (`pvr-mip-tail-e1.md:480-487`). Its host evaluation read 0 texels
  differing against the iterated chain when the TPU is modelled as that
  arithmetic, and at most 1 LSB in 800x600 levels 6 to 8 under the `gl`
  and `w8` models (`pvr-mip-tail-e1.md:600-626`). The NPOT odd steps of
  terrain's 800x600 chain, from `am62p-pvr-mipmap-kicks.md:64-67` and the sizes
  `mip_chain_layout` gives:
  - level 4: 75 -> 37 in y;
  - level 5: 37 -> 18 in y;
  - level 6: 25 -> 12 in x;
  - level 7: 9 -> 4 in y;
  - level 9: 3 -> 1 in x.

  Every other step is even in both axes.
- **No loop, no array.** The 21 taps are straight-line code under two
  branches, unlike E1's loop with a per-pixel trip count and 219 temporaries
  (`pvr-mip-tail-e1.md:32-37`, `:106-108`). The register count is the
  generated record's. The host test reads it and fails above a bound (part
  (e)). `mipgen.frag` takes 26 temporaries (`pvr-mip-tail-e1.md:107-108`).
- **Three outputs in the record.** `fs.num_outputs` must read 3, or the
  frame logs "colour attachments but the fragment shader writes N output(s)"
  (`src/pvr/backend.rs:7490-7497`). The host test pins it.

Where the levels come from, by chain (`TPU` = byte-identical by
construction, `ALU` = the program's bilinear over TPU leaves):

| Chain (GL size, levels above 0) | Render 1 | Render 2 (from 1) | Render 3 (from 4) | Render 4 (from 7) |
|---|---|---|---|---|
| 800x600, 9: 400x300, 200x150, 100x75, 50x37, 25x18, 12x9, 6x4, 3x2, 1x1 | 1 TPU | 2 TPU, 3 ALU (even step), 4 ALU (odd in y) | 5 TPU, 6 ALU (odd in x), 7 ALU (odd in y) | 8 TPU, 9 ALU (odd in x) |
| 256x256, 8: 128 .. 1 | 1 TPU | 2 TPU, 3 ALU, 4 ALU | 5 TPU, 6 ALU, 7 ALU | 8 TPU (`record_mip_level`) |
| 64x64, 6 (dEQP-GLES2's generate cases are of this kind) | 1 TPU | 2 TPU, 3 ALU, 4 ALU | 5 TPU, 6 ALU | - |

Shading work of the 800x600 chain's render 2:

- 30,000 pixels of level 2 at 1 tap, 7,500 of level 3 at 4 taps and 1,850
  of level 4 at 16 taps: 89,600 TPU taps;
- today's three kicks for those levels sample 39,350 times.

It is the heaviest render of a chain, and its extra work is about
50,000 taps on a GPU that is busy 0.19 ms of a 1.1 ms kick
(`am62p-slow-terrain.md:139`, `:202-205`). Prediction: under 0.3 ms more
GPU time a chain. The case 216 `TA|3D` figure measures it (part (f)).

## (c) The code change: files, order, and who holds them

The order of the commit, all in one commit (the generated file moves with
its source, CLAUDE.md):

1. A new internal ES program for three levels (the program of part (b)).
2. `tools/shaders/precompiled.list`: one line for the new mipgen3 program,
   after `mipgen` (`:181`). It is not a `gc7000`
   line.
3. `src/pvr/backend.rs`:
   - `mipgen3_fs: OsalGpuMem` beside `mipgen_fs` (`:1625`), uploaded in
     `static_objects_init` (`:3229`), and added to the shutdown list
     (`:3473`) and the pool owners list (`:9389`);
   - `FbLoad::mip3_fs_sh` and `mip3_u: [f32; 12]` beside `mip_fs_sh` and
     `mip_scale` (`:1902-1903`, set at `:3278`). These are the same four
     places E1's patch touches (`pvr-mip-tail-e1.md:148-191`, `:373-380`);
   - `mip_pitch`, `frame_pitch` and the `:8918` change of part (a);
   - `record_mip_levels3(p, base, lv, l, m)`, a sibling of `record_mip_level`
     (`:6138-6202`). It sets slot 0 as today, `num_targets = m`,
     `targets[1..m]` with each level's address (`base + off`), GL extent
     (w, h) and `GLES_SURF_RGBA8888`, `mip_pitch[1..m]` with the levels'
     pitches, and the 12-dword block;
   - `mip_chain_gpu`'s loop (`:6268-6278`) draws level 1 by
     `record_mip_level`, then groups of min(3, n - l) levels by
     `record_mip_levels3`, or by `record_mip_level` for a group of one. The
     grouping applies only on the all-GPU arm (`last + 1 == n`). The path-B
     prefix (`mip_cpu_tail`, `:6234-6236`, `:6285-6294`) keeps one kick a
     level, so `MipChain::Prefix(n)` keeps its meaning.
4. `src/pvr/internal.rs`: regenerated by `cargo run -q -p yakogl-precompile
   --features gpu-powervr -- --internal -o src/pvr/internal.rs`, then
   checked with `--verify`. The library must build before the new row
   exists, so use E1's bootstrap order (`pvr-mip-tail-e1.md:115-125`). The
   gate row is `gen src/pvr/internal.rs == yakogl-precompile --internal`
   (`tools/check.sh:3105`).
5. `src/pvr/backend_tests.rs`: new rig tests, part (e). These tests pin one
   kick a level and change in the same commit
   (`pvr-mip-tail-e1.md:527-534`):
   - `a_64x64_chain_is_drawn_level_by_level_into_the_storage`;
   - `an_800x600_chain_is_drawn_as_the_power_of_two_chain_it_is_laid_out_in`;
   - `a_chain_asked_for_during_a_frame_into_level_0_follows_that_frames_kick`;
   - `asking_the_chain_back_waits_for_its_last_kick`;
   - `chains_the_gpu_cannot_make_are_left_to_the_cpu_by_name`;
   - their helper `level_draws` (`:5835`).
6. `tests/mipmap_offer_guard.rs`: the three
   `pvr::*_gets_its_chain_from_the_gpu` tests count one kick a level
   (`pvr-mip-tail-e1.md:535-536`).
7. A new host test: the level-content test of part (e).
8. If they are on main by then:
   - `tests/pvr_terrain_kicks.rs` (item pvr-terrain-kick-pin): 52 kicks a
     frame becomes 29;
   - `tests/pvr_mip_chain_pin.rs` (item mip-pin-pvr): the bytes of the ALU
     levels 3, 4, 6, 7 and 9 may move.

   Either is updated in the same commit, never silenced.

Not changed:

- `driver/**`: the EOT and PDS for 3 targets exist (part (a)).
- `GlesDraw` and `GlesDrawTarget`, so none of the 42 literals change.
- `src/gl/**`: the GL core still sees `MipChain::Whole`.
- `tests/reference/pvr_internal.rs`: `tools/glsl2usc.sh` writes only the
  `fbload` blocks into it (`tools/glsl2usc.sh:50-62`), and the mip program
  has no Mesa twin (`tests/pvr_mipgen_program.rs:18-20`). This also means
  the change needs no recorded pco_shc and glslang toolchain.

Who holds them while their plans run (plan #329's goal text):

| File | Held by |
|---|---|
| `src/pvr/backend.rs`, `src/pvr/backend_tests.rs`, `src/pvr/internal.rs` | **#325** (PowerVR ES 3.0 host work); `src/pvr/**` also **#301** (partial render) |
| `tests/pvr_terrain_kicks.rs`, `tests/pvr_mip_chain_pin.rs` | this plan's running items pvr-terrain-kick-pin and mip-pin-pvr |
| the new three-level program and its `tools/shaders/precompiled.list` line, `tests/mipmap_offer_guard.rs`, the new level-content test | no listed plan. E1's note counts `tools/shaders/**` with #325's set (`pvr-mip-tail-e1.md:12-14`), and the list line and `internal.rs` must move in one commit, so the change waits for #325 in any case |

What must come before it:

- #325 and #301 release `src/pvr`.
- E1's board session (item pvr-mip-tail-e1-board) answers whether the ALU
  bilinear equals the TPU's, and how ties round. Part (b)'s `Q` macro takes
  that answer.
- pvr-terrain-kick-pin and mip-pin-pvr land, so this change moves pinned
  numbers instead of meeting unpinned ones.

## (d) Kicks a frame, before and after

The formula: a chain of n levels above 0 takes 1 + ceil((n - 1) / 3)
renders. That is 4 for n = 8, 9 or 10, and 3 for n = 5, 6 or 7.

**glmark2 terrain** (five chains a frame, `terrain-mip-usage.md:18-23`,
`:133`; the host count `am62p-slow-terrain.md:96-118`, measured at
`4370107f`):

| Chain | Levels above 0 | Kicks now | Kicks after |
|---|---:|---:|---:|
| terrain target, first build, 800x600 | 9 | 9 | 4 |
| bloom H, 256x256 | 8 | 8 | 4 |
| bloom V, 256x256 | 8 | 8 | 4 |
| terrain target, second build, 800x600 | 9 | 9 | 4 |
| tilt-shift H, 800x600 | 9 | 9 | 4 |
| **mip kicks a frame** | | **43** | **20** |
| passes (8) and the window's dead clear (1) | | 9 | 9 |
| **kicks a frame** | | **52** | **29** |

The predicted `kicks.py` line after the change is `fb1+2 fb2+1 fb4+1 fb5+5
fb6+5 fb4+5 fb7+5 fb0+5`. Now it is `... fb5+10 fb6+9 fb4+9 fb7+10 fb0+10`
(`am62p-slow-terrain.md:102`).

The board's 52.7 kicks a frame (`ce3354ac`, 5802 kicks over 110 frames,
which also counts the setup) becomes about 29.7.

The setup's 512x512 specular chain (9 levels, built once) goes from 9 kicks
to 4.

For comparison, E1's tail route reaches 32 (`pvr-mip-tail-e1.md:553-559`).

**gl_test case 216** `mipchains` (four chains a frame, per
`driver/tools/pvrlab/gl_test.c:20033-20042`, `:20157-20160`; the record
`9af85cd53:tools/cts/RESULTS.md:300-305`, main `61ad38a1`):

| Chain | Levels above 0 | Kicks now | Kicks after |
|---|---:|---:|---:|
| A 800x600 (terrain) | 9 | 9 | 4 |
| B 256x256 (bloom) | 8 | 8 | 4 |
| A 800x600 again (the overlay) | 9 | 9 | 4 |
| C 800x600 (tilt-shift) | 9 | 9 | 4 |
| passes | | 5 | 5 |
| **kicks a frame** | | **40** (record: 40.00) | **21** |

Other scenes: refract's 1600x1200 chain (10 levels above 0) goes from 10
kicks to 4.

## (e) The ES 2.0 risk and the host test that pins it

**API answers: no risk.** `tests/es2_report_guard.rs` runs a stand-in whose
`generate_mipmap` is `None` (`tests/es2_report_guard.rs:132`), so it never
reaches this chain. Its 16 tests must still pass at the change's commit (the
gate's `--changed` rows include it).

**Texel answers on the board.**

- In scope: dEQP-GLES2 `functional.texture.mipmap.2d.generate.rgba8888_fastest`,
  `_nicest`, `_non_square_fastest` and `_non_square_nicest`
  (`tools/cts/gles2-mustpass.txt:14907-14910`).
  - Correction (am62p-deqp, from `tests/pvr_mip_formats.rs`): not 4 but
    20 of the 32 `generate.*` cases offer their chain to the GPU.
    rgb565, rgb888, rgba4444 and rgba5551 are stored as RGBA8 too, so
    those four formats and rgba8888 offer it, each with the fastest and
    nicest hints, square and `non_square`. Of these 20, only the 10
    square 64x64 chains take three levels a render. The 10 `non_square`
    32x64 chains are drawn a kick a level up to level 4 at either setting
    (their level 5 is 1x2: the PBE writes pixel pairs), and the GL core's
    CPU filter makes the rest.
  - The a8, l8 and la88 cases (12), and every cube case, stay with the GL
    core's CPU box.
  - Any other `texture.mipmap.2d.*` or `texture.filtering.*` case that calls
    `glGenerateMipmap` on an RGBA8 2D texture also changes, as soon as its
    chain has 3 or more levels above 0 (render 2 exists).
- The levels that can move are the ALU levels of part (b): 3, 4, 6 and 7 of
  a 64x64 or 256x256 chain, and 3, 4, 6, 7 and 9 of an 800x600 chain.
  - They move only where the TPU's filter differs from the ALU's, or where
    ties round differently than `Q`.
  - On POT chains every weight is exactly 1/2, and E1's host models read
    0 texels differing on them (`pvr-mip-tail-e1.md:624-626`). The one open
    point there is the tie rounding.
- ES 2.0 asks for no particular filter (`pvr-mip-fewer-kicks.md:110`), and
  dEQP compares with a threshold that allows a filter's rounding, so a 1-LSB
  move is expected to pass. A failure means the program is wrong by more
  than that.
- **Larger than E1's risk.** Levels 3 and 4 of an 800x600 chain are 100x75
  and 50x37. In E1 they stay TPU levels.
- **Terrain's picture is unaffected.** The per-frame chains are read at
  levels 0-2 only (`terrain-mip-usage.md:24-28`, `:144-148`), and those are
  TPU levels here. The 512x512 specular chain is read at every level
  (`:149`), so a 1-LSB move there would show only as a sub-tolerance change
  (column `am62p`, tolerance 8).

The host tests, in order of what they catch:

1. **The new level-content host test**, with the features `host-test`,
   `gpu-powervr` and `shaderc-online`. It is built on E1's appendix B
   (`pvr-mip-tail-e1.md:580-626`, `:837-`):
   - It compiles `mipgen3.frag` with the online front end, checks the
     block's offsets (`u_l1` 0, `u_l2` 4, `u_l3` 8), and checks that the
     record has 3 outputs and stays under a temporary bound.
   - It runs the module with the reference IR evaluator
     (`src/shaderc/online/eval.rs`, `run_in_with_textures`) at every pixel
     of level l+1, with a `TexelSource` that answers the leaves.
   - It compares levels l+1, l+2 and l+3 against today's chain (one kick a
     level, each the same TPU model's sample of the level above, packed by
     the same `Q`).
   - Sizes: the dEQP shapes, square and non-square POT chains (64x64,
     64x32, 32x64, 128x128), and terrain's 800x600 and 256x256, with
     random and smooth level-0 content.
   - Pins:
     - (i) levels 1, 2, 5 and 8 (each render's `o0`) byte-equal to today's
       in every TPU model;
     - (ii) every level byte-equal under the `alu` model;
     - (iii) under the `gl` and `w8` models, max |d| <= 1 and the count of
       differing texels per level printed and bounded;
     - (iv) a pixel outside a level's extent writes nothing (the PBE's clip
       does that on the board; the evaluator checks the branch).

   The figures (iii) bounds are the ones item mip-multilevel-error measures.
   `tools/hostharness/mip-multilevel/` is not on main at `0afc6847`, so its
   error figures come from that item, not from this note.
2. **`src/pvr/backend_tests.rs`** rig tests (the backend's recorded words,
   as E1's appendix A, `pvr-mip-tail-e1.md:565-578`):
   - 800x600: 4 kicks; render 2 has `num_rt` 3, emits at the addresses of
     levels 2, 3 and 4, and `pbe_reg_words(RGBA8888, w, h, pitch)` with
     pitches **256, 128, 64** (not 200, 100, 50: the `:8918` fix), maxclips
     200x150, 100x75 and 50x37, on level 1's 400x300 grid; render 4 has
     `num_rt` 2.
   - 256x256: 4 kicks, and render 4 is a `record_mip_level` kick.
   - 64x64: 3 kicks.
   - All three: the fragment program is `mipgen3_fs` on renders 2 and up,
     the block holds each level's `1/w, 1/h` exactly as `:6143` makes them,
     and every render of a chain declares one target size.
   - The path-B arm (`mip_cpu_tail` on) still records one kick a level.
   - An app draw after a mip render gets the derived pitch again
     (`frame_pitch` cleared).
3. **`tests/es2_report_guard.rs`** unchanged and green.
4. **`tests/pvr_mipgen_program.rs`** unchanged and green (`mipgen.frag` is
   unchanged).

## (f) The board record values that confirm it

From images built from origin/main commits, with `target:am62p` and
`target:am62p-console`.

- **Before**: the commit before the change; am62p-board-before's baseline
  serves if it is the same commit.
- **After**: the change's merge commit.
- **c**: the marginal cost of one queued render, from gl_test case 219
  `kickpair` (`two - one`, `pvr-mip-tail-e1.md:666`). The record's figure is
  about 1.15 ms (`pvr-mip-fewer-kicks.md:31-35`).

| Record value | Before (last record) | After, expected (prediction) |
|---|---|---|
| gl_test 216 `gl_test:   per frame: N kicks (M over 20 frames)` (`gl_test.c:20189-20193`) | 40.00 (`61ad38a1`) | **21.00** |
| gl_test 216 `gl_test: mipchains: 20 frames, X ms a frame` (`:20179`) | 46.15 | 46.15 - 19 x c: about **24 ms** at c = 1.15, or about 34 ms if a kick is 0.65 ms plus one 20 ms fence a frame (`am62p-slow-terrain.md:212-215`) |
| gl_test 216 `per frame: TA busy, 3D busy, TA\|3D` (`:20184-20187`) | TA\|3D 7.75 ms | about the same: fewer geometry phases, more taps in render 2 (part (b)) |
| gl_test 216 `mipchains: reposts N over 20 frames` (`:20196`) | read | not more |
| gl_test 216 four quadrant probes, `case 216 mipchains: PASS` | PASS | **PASS**. The probes see only quadrant centres (`gl_test.c:20052-20054`, `:20203-20214`), so they catch a hang or a broken store (a wrong pitch shears the level), not a 1-LSB move |
| glmark2 terrain ms a frame (`board-stage.sh am62p common` or `board.sh am62p gm`, per-scene list; `FPS:`) | 83.06 ms (`6a7021ec`, `9af85cd53:tools/cts/RESULTS.md:83`), or am62p-board-before's at the current main | 83.06 - 23 x c: about **57 ms** at c = 1.15 (`am62p-slow-terrain.md:254`: about -25 ms) |
| glmark2 refract ms a frame | 35.09 ms | lower by about 6 x c: about 28 ms |
| `glmark2-frame: [terrain]` gl and swap us | read | gl time falls with the kicks |
| `render: fence N (frame fence) not moved at 20 ms, re-posted ...` (M so far) | read | not more |
| GL errors, incomplete draws, `verdict=done`, resets | 0, 0, done, 0 | **the same** |
| pictures, column `am62p` of `tools/cts/glmark2-pictures.txt`, tolerance 8 | 28 match / 5 mismatch (animated probes), `6a7021ec` | **the same split**; terrain's mean `119 129 44` within tolerance |
| dEQP-GLES2 `functional.texture.mipmap.2d.*` per case (`board-stage.sh am62p deqp` or a case-list image) | read on the before commit | **the same pass and fail per case**; a new failure means an ALU level is off by more than dEQP's threshold |

**Candidate 2 is confirmed when** all of these hold:

- case 216 reads 21.00 kicks and PASS;
- its ms a frame falls by at least 19 x c - 2 ms (the 2 ms is slack for the
  heavier renders), so with c = 1.15, by at least 20 ms, to about 26 ms or
  less;
- terrain's frame falls by at least 23 x c - 3 ms;
- the dEQP set and the pictures are unchanged.

If the kicks fall and the milliseconds do not, the frame is not kick-bound:
it is the waits, as path B showed (`am62p-pvr-mipmap-kicks.md:201-210`).

**Measured 2026-11-27 on the Verdin AM62P** (A `02a2ed23`, E `074492c5`;
the table under "The board A/B" below):

- case 216 read 21.00 kicks and PASS, but 44.20 ms a frame on both arms;
- terrain 80.011 -> 74.189 ms with 51.01 -> 28.01 kicks a frame;
- refract 34.915 -> 36.426 ms;
- c = 0.35 ms;
- the same 27 / 6 picture split.

**Missed** on the case 216 milliseconds: the frame is not kick-bound.

A level-by-level read-back on the board, like E1's step 3
(`pvr-mip-tail-e1.md:703-715`), would turn "the same dEQP answers" into
"differing bytes N, max |d| M" per ALU level. It is a new gl_test case, not
part of this change.

## Implemented

Plan #329 item pvr-mip-three-levels, on main `558ac8db`: the commit
`pvr: three mip levels a render for the mipmap chain, behind a knob that is
off by default`. Host only: no board was used.

**The knob.** `pvr_backend_set_mip_three_levels(on: bool)`
(`src/pvr/backend.rs`), a switch beside `pvr_backend_set_pds_once`, not a
`PVR_BACKEND_OPT_*` (that would move `src/pvr/pvr_backend.h` and
`ffi_layout_check.c`). It is read at each chain and survives
`pvr_backend_init` and `pvr_backend_shutdown`. Its start value is the
constant `MIP_THREE_LEVELS_DEFAULT`, `false`.

With it off, nothing changes:

- `mip_chain_gpu` calls `record_mip_level` for every level, as before;
  that draw is now `record_mip_levels` with one level, which fills the same
  `GlesDraw` fields with the same values.
- `mipgen3_fs` is uploaded only at the first chain drawn with the knob on,
  so no allocation moves.
- `mip_pitch` and `frame_pitch` stay zero, so `flush` derives a secondary
  target's pitch as before.
- `tests/pvr_terrain_kicks.rs` and `tests/pvr_mip_chain_pin.rs` pass
  unchanged.

With it on, the four parts of the design are built:

1. **Pitch.** `Backend::mip_pitch` is set by the mip draw, moved into
   `frame_pitch` by `frame_begin_with`, and reset as `mip_clip` is. `flush`
   uses it for slots 1 and 2 (way 2 of part (a)).
2. **Program.** `tools/shaders/internal/es/mipgen3.frag`, the list line
   `internal powervr mipgen3`, and row 37 `PVR_INTERNAL_MIPGEN3` of the
   regenerated `src/pvr/internal.rs`. The row has 2114 dwords, 95
   temporaries, 3 outputs, a 12-dword block (`u_l1` 0, `u_l2` 4, `u_l3` 8),
   and gl_FragCoord.y's pair at 32..33. The generator is our compiler alone
   (`yakogl-precompile --internal`): it needs no PCO_SHC. Its `--verify`
   reads "47 lines". `tests/reference/pvr_internal.rs` did not move.
3. **Draw.** `record_mip_levels`: `num_targets` 2 or 3, `targets[1..]` at
   each level's address and GL extent, and the levels' pitches in
   `mip_pitch`.
4. **Grouping.** `mip_chain_gpu` draws level 1 alone, then groups of up to
   three levels. A group of one is a `record_mip_level` kick. The grouping
   applies only on the all-GPU arm, so path B's prefix keeps a kick a level.

`Q` is `floor(v * 255 + 0.5)`, E1's choice. The tie question of "Open"
below is still open.

**Host results** (`tests/pvr_mip_three_levels.rs`, features
`host-test,gpu-powervr,shaderc-online`):

The kick and store-word tests also run in the `report-es2` build. The
level-content test compiles `mipgen3.frag`, which is GLSL ES 3.00, in the
IR evaluator. A `report-es2` build refuses that source, so the test is left
out of that build (`mod levels`). The precompiled row it checks is the same
in both builds. The first try of this change (pull request #13922) did not
leave it out, and the test failed in that build.

- **Kicks.** Terrain's steady frame has **28** kicks: 20 mip renders and 8
  passes. Each chain takes 4 renders, which store 1, 3, 3 and 2 levels on
  800x600 and 1, 3, 3 and 1 on 256x256. Part (d)'s 52 -> 29 counted the
  window's dead clear kick, which `pvr-dead-clear-kick` removed. So the
  pairs are 51 -> 28 now: 51 - 43 + 20 = 28.
- **Store words.** Each level stored by a knob-on render has the PBE
  register words of the knob-off kick for that level, at 800x600 and
  256x256. This pins the pitch fix: level 2 of 800x600 has a row pitch of
  256, not 200.
- **Level contents.** The program runs in the reference IR evaluator. Its
  look-ups go to the ES 3.0.6 four-weight bilinear model (appendix B of
  `pvr-mip-tail-e1.md`), with smooth and random level 0 content.
  - Levels 1 and 2 are byte-identical to the knob-off chain at both sizes.
  - The 256x256 chain is identical at every level.
  - On 800x600, levels 3..9 differ by at most 1, in 125 of 7500 texels
    (level 3, smooth) or fewer. Even steps differ too there, because
    1/100 and 1/50 are not exact in f32, so the weights are near 1/2 but
    not exactly 1/2.
  - Levels 5 and 8 are **not** identical to the knob-off chain, unlike
    pin (i) of part (e) claims. Each is the TPU's sample of an ALU level (4
    or 7), so it inherits that level's 1-LSB moves.
  - The test pins every level from 3 on by its FNV-1a 64 hash. These are
    the model's bytes, not the board's.

**The board A/B** (`am62p-board-runbook.md`, arm 7, image E):

- **Arm A (off).** An image built from the origin/main commit that
  carries this change, as it is. The runbook's image A serves if it is the
  same commit.
- **Arm E (on).** The same commit plus a one-line commit that sets
  `MIP_THREE_LEVELS_DEFAULT` to `true`. That is the single changed
  variable, as image B's one-line re-ring commit is. Build both arms the
  same way (`tools/cts/pr-session.sh <name> --knob off --cases '216'
  --glmark2` from a tree at that commit, or `tools/board.sh am62p gm`). An
  app may instead call `pvr_backend_set_mip_three_levels(true)` before its
  first GL call.
- Run gl_test case 216 first and alone: a store fault would show there as
  a hang or a wrong probe.

**Record values that confirm it (the predictions, made before the board
run; the measured A and E values are in the table of "Measured on the
Verdin AM62P (2026-11-27)" below).** These are the lines
`am62p-slow-terrain.md` names for candidate 2 (`:262-265`) and part (f)
above.

| record line | A (off), predicted | E (on), predicted (not measured: see the measured table below) |
|---|---|---|
| gl_test 216 `per frame: N kicks` | 40.00 | **21.00** (4 + 4 + 4 + 4 + 5) |
| gl_test 216 `mipchains: 20 frames, X ms a frame` | A's, about 46.15 | at least 19c - 2 ms lower, with c from case 219 |
| gl_test 216 quadrant probes, `case 216 mipchains: PASS` | PASS | **PASS** |
| `glmark2-counters: ... [terrain] ... kicks K` | 51 a frame | **28** a frame (the host figure above) |
| terrain `FPS:` / `FrameTime` | A's | at least 23c - 3 ms below A's: about 57 ms at c = 1.15 |
| pictures (`verdict=`, column `am62p`, tolerance 8) | A's split | the same split |

If the kicks fall and the milliseconds do not, the frame is not
kick-bound (part (f)).

### Measured on the Verdin AM62P (2026-11-27): missed, the knob stays off

Plan #420 item am62p-gm. Measured on the Verdin AM62P (PowerVR
BXS-4-64), with one lease of `target:am62p` and `target:am62p-console`.

- **Arm A**: origin/main `02a2ed23` as it is (it holds `f740f881`).
- **Arm E**: `074492c5`, which is `02a2ed23` plus one commit,
  `pvr: arm e sets three mip levels a render on by default`. That commit
  changes only `const MIP_THREE_LEVELS_DEFAULT: bool = false;` to `true`.
  It was built with `--allow-local` and never pushed.

Both arms were built and run the same way:
`tools/cts/pr-session.sh three-a --knob off --cases '216' --glmark2`, and
`three-e ... --allow-local` for arm E. Case 216 ran alone first, then
glmark2. A second gl_test image per arm with `--cases '216 219'`
(`three-a-219`, `three-e-219`) measured c.

The board.sh records were in the session's build tree (untracked):

    build/pr/three-a-02a2ed23/run-gltest/20261127-1439-pr-three-a-gltest-b9766cf5
    build/pr/three-a-02a2ed23/run-glmark2/20261127-1443-pr-three-a-glmark2-1acac1c8
    build/pr/three-e-074492c5/run-gltest/20261127-1455-pr-three-e-gltest-c33d0b02
    build/pr/three-e-074492c5/run-glmark2/20261127-1459-pr-three-e-glmark2-fac00eed
    build/pr/three-a-219-02a2ed23/run-gltest/20261127-1511-pr-three-a-219-gltest-14b56292
    build/pr/three-e-219-074492c5/run-gltest/20261127-1515-pr-three-e-219-gltest-d4d458bd

Those directories went with the task's work tree and are **not kept**
(the paths are only a name for what was read). No console log was
committed. The verdict lines and every measured value below are quoted
from them, in this note.

`verdict=` lines (board.sh):

    A gltest (02a2ed23, Verdin AM62P):  rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=78s
    A glmark2 (02a2ed23, Verdin AM62P): rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f01e9,6184003f,00258320 back_after=418s unsupported=0
    E gltest (074492c5, Verdin AM62P):  rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=84s
    E glmark2 (074492c5, Verdin AM62P): rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f01e9,6184003f,00258320 back_after=416s unsupported=0
    A 216+219 (02a2ed23, Verdin AM62P): rc=0 verdict=done ... resets=0 back_after=78s
    E 216+219 (074492c5, Verdin AM62P): rc=0 verdict=done ... resets=0 back_after=81s

Both glmark2 records read score 489, 33 scenes ran, 0 failed, 0
unsupported, 0 GL errors and 0 draws that sampled an incomplete texture.

| record line | A `02a2ed23` (off) | E `074492c5` (on) | predicted for E |
|---|---|---|---|
| gl_test 216 `per frame: N kicks` | 40.00 (800 over 20 frames) | **21.00** (420 over 20) | 21.00 |
| gl_test 216 `mipchains: 20 frames, X ms a frame` | 44.20 (both runs) | **44.20** (both runs) | at least 19c - 2 = 4.65 ms lower |
| gl_test 216 `TA busy, 3D busy, TA\|3D, wall` us | 659, 7341, 7799, 44214 | 522, 8847, 9009, 44207 | TA\|3D about the same |
| gl_test 216 reposts over 20 frames | 0 | 0 | not more |
| `case 216 mipchains: PASS` | PASS | **PASS** | PASS |
| case 219 `kickpair` two / one ms a rep, c | 0.90 / 0.55, **c = 0.35** | 0.95 / 0.55, c = 0.40 | (1.15 was the prior) |
| terrain `FPS:` / `FrameTime` | 13 / 80.011 ms | 14 / **74.189** ms | at least 23c - 3 = 5.05 ms lower; about 57 ms at c = 1.15 |
| `glmark2-counters [terrain]` kicks / frames | 6427 / 126 = **51.01** | 3781 / 135 = **28.01** | 28 |
| `glmark2-counters [terrain]` waits, reposts | 6159, 126 (1 a frame) | 3497, 135 (1 a frame) | not more |
| `glmark2-frame [terrain]` gl, swap us | 78983, 906 | 73060, 1022 | gl falls with the kicks |
| re-post lines over terrain | 8, `site=frame set` | 8, `site=frame set` | not more |
| refract `FrameTime` | 34.915 ms | 36.426 ms (**+1.51**) | about 6c lower |
| `glmark2-counters [refract]` kicks a frame | 3744 / 288 = 13.00 | 1932 / 276 = 7.00 | 7 |
| `glmark2-frame [refract]` gl, swap us | 33976, 859 | 31284, 5046 | |
| pictures, column `am62p`, tolerance 8 | match 27, mismatch 6 | match 27, mismatch 6 | the same split |

`python3 -I tools/cts/mip3-ab-verdict.py <A> <E>`, with c from arm A's
case 219, prints:

    case216-kicks-pass: ok: E 21.00 kicks (want 21.00, off by +0.00), E case 216 PASS
    case216-ms: miss: fell 0.00 ms, want >= 19c - 2 = 4.65 ms (missed by 4.65 ms)
    terrain-ms: ok: terrain fell 5.82 ms (E 74.19), want >= 23c - 3 = 5.05 ms (met by 0.77 ms)
    pictures: ok: same split: match 27, mismatch 6
    kick-bound: no, ... case 216: kicks -19.00, ms -0.00 = 0.00 ms a kick (c 0.35); terrain: kicks -23.00, ms -5.82 = 0.25 ms a kick (c 0.35)
    mip3-ab: missed (case216-ms)

With the prior c = 1.15 (`--c 1.15`), terrain misses too: it fell 5.82 ms
where 23.45 ms was wanted (missed by 17.63 ms).

**Verdict: missed.** The kicks fell exactly as designed: 40 -> 21 in case
216, 51 -> 28 in terrain, 13 -> 7 in refract. The case 216 renders with
three targets of different pitches and maxclips stored without a hang, a
reset or a wrong probe. The milliseconds did not follow:

- Case 216's frame is 44.20 ms with 40 kicks and with 21. It is **not
  kick-bound**, in the sense of `am62p-pvr-mipmap-kicks.md`. The GPU is
  busy 7.8 ms (A) or 9.0 ms (E) of that frame, with no re-post. So about
  35 ms a frame go neither to the GPU nor to the kick count. That cost is
  new, and the 1.15 ms a queued kick of `61ad38a1` hid it.
- Terrain gained 5.82 ms (-7 %), 0.25 ms a kick removed. That is under c
  (0.35 ms, case 219 at this commit) and far from the 23 ms predicted at
  the old c.
- Refract lost 1.51 ms. Its GL time fell by 2.69 ms, but its swap wait
  rose by 4.19 ms: the frame waits for the GPU at the swap instead.
- The extra shading of the 3-target renders is visible: case 216's TA|3D
  rose 1.21 ms a frame for 4 chains. Part (b) predicted under 0.3 ms a
  chain.

So the knob stays **off**: `MIP_THREE_LEVELS_DEFAULT` is still `false`, and
the `mip3-flip` item has nothing to flip. That session did not read the
per-case dEQP-GLES2 `functional.texture.mipmap.2d.*` verdicts of the
two arms. They are in the next section.

**Pictures, read against `pvr-mip-three-levels-es2.md`.** The split is the
same: 27 match, 6 mismatch. The set of mismatching scenes moved:

- A's mismatches are desktop blur, the two buffer map scenes, jellyfish,
  terrain and refract.
- E's mismatches are the same, except that terrain now matches and
  conditionals `fragment-steps=0:vertex-steps=5` now mismatches, with
  probe tr `000000` against `fdfdfd`.

None of these moves is a mip move:

- Conditionals calls no `glGenerateMipmap`. In glmark2's source
  (`GLMARK2_SRC`), only scene-refract.cpp, texture.cpp and the
  scene-terrain directory do. It is a grid
  rotating with time, and `tools/cts/glmark2-pictures.txt` already names
  that probe "tr of conditionals vertex-steps=5 off 253 where an edge falls
  on another pixel".
- Terrain's and refract's probe c are animated-scene probes.
- Every scene's mean is within 2 of the other arm's. Terrain's mean is
  `119 129 44` on both. Refract's is `24 20 33` against `25 20 33`.

That is what the es2 note expects: TPU levels 1 and 2 unchanged, and the
ALU levels 1 to 3 LSB, inside tolerance 8.

### dEQP mipmap.2d and case 250 on the Verdin AM62P (2026-11-27)

Plan #420 item am62p-deqp. Measured on the Verdin AM62P (PowerVR
BXS-4-64), in one lease of `target:am62p` and `target:am62p-console`.

- **Arm A**: `472630df`, an origin/main commit as it is. It holds
  `f740f881` (the knob), `f54e70f2` (case 250) and `facb5b54`
  (mip3-deqp-diff.py).
- **Arm E**: `8b837abd`, which is `472630df` plus one commit,
  `pvr: arm e sets three mip levels a render on by default`. That commit
  changes only `const MIP_THREE_LEVELS_DEFAULT: bool = false;` to `true`.
  It recreates `76ef6dac`, which no longer exists. Both commits are the
  same change on the same parent. Arm E was built locally and never
  pushed.

How both arms were built and run:

- dEQP: one image with `CONFIG_DEQP_CASE`
  `dEQP-GLES2.functional.texture.mipmap.2d.*`. It was built by
  `tools/cts/am62p-deqp-images.sh` with a one-row table
  (`# image MIP2D:`), the form of `am62p-full-tree.txt`. It was run by
  `TREE_IMAGE_DIR=... tools/board.sh am62p tree` with
  `BOARD_BOOT=uboot-mmc`. The dEQP stage 1 was built for this session
  (`tools/cts/deps-env.sh --build --board am62p DEQP_WORK`).
- Case 250: `tools/cts/pr-session.sh mip250-a --knob off --cases '250'`,
  and `mip250-e ... --allow-local` for arm E. The results were read
  from the console log in each board.sh record.

The records stayed in the session's work trees, which are untracked
and **not kept**. No console log was committed. In each record name the
last eight hex digits are the image's sha256 prefix, not the commit:

    A dEQP:     records/am62p/deqp-mip2d-472630df/20261127-2010-MIP2D-1a000fc4/
    E dEQP:     records/am62p/deqp-mip2d-8b837abd/20261127-2014-MIP2D-6cad6599/
    A case 250: build/pr/mip250-a-472630df/run-gltest/20261127-2004-pr-mip250-a-gltest-a1179fe0/
    E case 250: build/pr/mip250-e-8b837abd/run-gltest/20261127-2000-pr-mip250-e-gltest-bdeb7361/

`verdict=` lines (board.sh):

    A dEQP (472630df, Verdin AM62P):     board.sh am62p MIP2D rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=84s
    E dEQP (8b837abd, Verdin AM62P):     board.sh am62p MIP2D rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=69s
    A case 250 (472630df, Verdin AM62P): board.sh am62p pr-mip250-a-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=77s
    E case 250 (8b837abd, Verdin AM62P): board.sh am62p pr-mip250-e-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=90s

**dEQP-GLES2 `functional.texture.mipmap.2d.*`, per case.** Both arms
read `deqp: done: 84 passed, 0 failed, 0 not supported, 0 warnings,
complete=1`, with 84 cases begun, 84 with a result and 0 GPU reset lines.
Every one of the 84 mipmap.2d cases is **Pass on A and Pass on E**. The
count of mipmap.2d cases whose verdict differs is **0**. All 84 cases, by
family (`{a,b}` is both forms):

| mipmap.2d family | cases, verdict A / E | differ |
|---|---|---|
| mipmap.2d.affine.* (12) | `{linear,nearest}_{linear,nearest}_{clamp,mirror,repeat}`: Pass / Pass | 0 |
| mipmap.2d.basic.* (24) | `{linear,nearest}_{linear,nearest}_{clamp,mirror,repeat}` and each `_non_square`: Pass / Pass | 0 |
| mipmap.2d.bias.* (4) | `{linear,nearest}_{linear,nearest}`: Pass / Pass | 0 |
| mipmap.2d.generate.* (32) | `{a8,l8,la88,rgb565,rgb888,rgba4444,rgba5551,rgba8888}` x `{,non_square_}{fastest,nicest}`: Pass / Pass | 0 |
| mipmap.2d.projected.* (12) | `{linear,nearest}_{linear,nearest}_{clamp,mirror,repeat}`: Pass / Pass | 0 |

`python3 -I tools/cts/mip3-deqp-diff.py <A dEQP record> <E dEQP record>`
ends with the line below and exits 0:

    mipmap.2d: 84 cases, 0 differ (new failures 0, new passes 0, other 0)

No case differed, so no basic, projected or bias case needed a rerun.
These verdicts are the ones the knob can change: the 10 square 64x64
`generate.*` chains of rgb565, rgb888, rgba4444, rgba5551 and rgba8888
(part (e)). They pass with three levels a render, so dEQP's threshold
sees no ALU level off. The `non_square` 32x64 chains are refused at
either setting, so dEQP does not exercise a non-square three-level
render.

**gl_test case 250 (`miplevels`), level by level.** On both arms checks
1 to 3 are ok (program linked, framebuffers `0x7`, no GL error), and the
case FAILs. 800x600 level 1 has max |d| 2 **on both arms**, so the
failure is not the knob's (below, and the Handoff). Each level line
reads `differ N, max |d| M, ties-even E, ties-up U`. The ALU levels of
arm E are marked with `*`:

| level | A `472630df` (off) | E `8b837abd` (on) |
|---|---|---|
| 800x600 L0 | 0, 0, 0, 0 | 0, 0, 0, 0 |
| 800x600 L1 | 125873, **2**, 29741, 30282 | 125873, **2**, 29741, 30282 |
| 800x600 L2 | 13741, 1, 7367, 7700 | 13741, 1, 7367, 7700 |
| 800x600 L3 | 1763, 1, 1858, 2077 | 694, 1, 735, 3200 * |
| 800x600 L4 | 294, 1, 71, 54 | 8, 1, 12, 110 * |
| 800x600 L5 | 45, 1, 15, 11 | 44, 1, 13, 16 |
| 800x600 L6 | 7, 1, 6, 8 | 0, 0, 0, 10 * |
| 800x600 L7 | 0, 0, 1, 2 | 0, 0, 0, 6 * |
| 800x600 L8 | 0, 0, 0, 2 | 0, 0, 0, 1 |
| 800x600 L9 | 0, 0, 0, 1 | 0, 0, 0, 2 * |
| 256x256 L0 | 0, 0, 0, 0 | 0, 0, 0, 0 |
| 256x256 L1 | 668, 1, 718, 7536 | 668, 1, 718, 7536 |
| 256x256 L2 | 144, 1, 144, 1853 | 144, 1, 144, 1853 |
| 256x256 L3 | 32, 1, 34, 529 | 0, 0, 0, 563 * |
| 256x256 L4 | 13, 1, 3, 118 | 0, 0, 0, 121 * |
| 256x256 L5 | 4, 1, 2, 29 | 4, 1, 2, 28 |
| 256x256 L6 | 0, 0, 0, 12 | 0, 0, 0, 12 * |
| 256x256 L7 | 0, 0, 0, 2 | 0, 0, 0, 2 * |
| 256x256 L8 | 0, 0, 0, 0 | 0, 0, 0, 0 |

The total lines:

    A: gl_test: miplevels 800x600: levels 10, differ 141723, max |d| 2, ties-even 39059, ties-up 40137
    A: gl_test: miplevels 256x256: levels 9, differ 861, max |d| 1, ties-even 901, ties-up 10079
    E: gl_test: miplevels 800x600: levels 10, differ 140360, max |d| 2, ties-even 37868, ties-up 41327
    E: gl_test: miplevels 256x256: levels 9, differ 816, max |d| 1, ties-even 864, ties-up 10115

Both arms print the same first texel at max |d| 2:
`miplevel 800x600 L1: first at (173, 9) got 0x63b9975c up 0x63b9975e
even 0x63b8965e`. Its red byte is 0x5c, where both rules give 0x5e.

How to read the table:

- **The TPU levels are the same on both arms.** 800x600 L1 and L2 and
  256x256 L1 and L2 are byte statistics for byte statistics equal. L2
  is render 2's `o0` on arm E and a level kick on arm A, so a
  three-target render stores its first level exactly as the level kick
  does.
- **The ALU levels of arm E are closer to the exact reference than arm
  A's TPU levels.** On 256x256 they read differ 0 and ties-even 0: every
  tie byte is the `floor(v * 255 + 0.5)` byte, and every other byte is
  exact. On 800x600, L3 drops from 1763 differing bytes to 694, L4 from
  294 to 8, and L6 from 7 to 0, all within one LSB.
- **The 800x600 level-1 failure is the TPU's.** 26 % of its bytes equal
  neither rule's byte, with ties split about evenly between E and U.
  The 256x256 level 1 has the same exact quarter weights and reads 668
  differing bytes. The likely cause is that the TPU's sub-texel position
  is not exact at 800 and 600, where 1/400 and 1/300 are not binary
  fractions. The case's header expected 0 differing bytes on the even
  steps (from a host model in doubles), and its FAIL bound, max |d| > 1,
  is tighter than this. That is a new defect, for both arms (Handoff).
  It is not a regression of the knob.

`tests/pvr_mip_ties.rs`'s `PINNED` hashes cannot be compared. Case 250
prints no hash, and its level 0 (xorshift32 noise drawn by a pass) is
not that file's `level0`.

None of this changes `am62p-slow-terrain.md` candidate 2's conclusion.
The knob stays off because the frame is not kick-bound. dEQP sees no
difference.

## Open

- How ties round in the pack, and whether the TPU's bilinear equals the
  ALU's on odd steps. E1's board session answers both, and part (b)'s `Q`
  macro takes the answer. **Still open after 2026-11-27.** The session's
  evidence cannot tell `floor(v * 255 + 0.5)` from round-to-even. Case 216's
  probes see only quadrant centres of one colour, and glmark2's means moved
  by at most 2. The answer needs gl_test case 250's level read-back and
  the dEQP mipmap cases, both item am62p-deqp's.
  **Answered in part by am62p-deqp, measured on the Verdin AM62P on
  2026-11-27** (case 250 at `472630df` / `8b837abd`, records above):
  - The pack does **not** round half to even. On 256x256, where every
    step weighs 1/4 exactly, the TPU levels put 7536 of the 8254 tie
    bytes that read as one of the two rules (L1), and 1853 of 1997 (L2),
    on the half-up byte: 91 % and 93 %, on both arms.
  - The rest read neither a clean half-up nor a half-even rule. The
    ties-even counts (718, 144) match the differ counts (668, 144), so
    on those ties the TPU's sum lands just under the tie and rounds
    down whatever the parity. That points to the TPU filter's precision,
    not to the pack's rule.
  - mipgen3.frag's `Q` (`floor(v * 255 + 0.5)`) is the right macro.
    Arm E's ALU levels on 256x256 read ties-up only, with 0 differing
    bytes, and the pack of an ALU output does not round a second time.
    Part (b) keeps `Q` as written.
  - The 800x600 chain cannot answer the tie question. Its level 1
    differs on 26 % of its bytes (max |d| 2) on both arms, so the tie
    split there (29741 E, 30282 U) measures the TPU's sample position,
    not the rounding.
  - The odd-step half: **the TPU's bilinear is not the ALU's**, but the
    two differ by 1 LSB at most. On 800x600's odd steps, arm A's TPU
    levels differ from the exact reference on 294 bytes (L4) and 7
    (L6). Arm E's ALU levels differ on 8 and 0.

  Still open: why the TPU misses the exact box at 800x600 level 1 (the
  Handoff names the defect). A per-texel tie answer on an NPOT chain
  waits for that.
- Whether a render whose emits have different pitches and maxclips stores
  correctly on the board. It is first run by E1's patch (two emits) or by
  this change (three). **Answered in part on 2026-11-27, on the Verdin
  AM62P at `074492c5`:**
  - Case 216's 800x600 chains ran 20 frames of 3-target renders. Those
    renders had pitches 256/128/64 and maxclips 200x150/100x75/50x37 on a
    400x300 grid.
  - They ran with no hang, 0 resets and 0 re-posts, and the four quadrant
    probes PASSed.
  - glmark2 terrain kept its picture mean (`119 129 44`).
  - Refract's mean moved by 1, and both glmark2 runs had 0 GL errors.

  A wrong pitch would shear a level and move those probes and means, so
  the store is right to that resolution. A per-texel answer needs case
  250's read-back.

  **Answered by am62p-deqp, for the chains it reads, measured on the
  Verdin AM62P on 2026-11-27** (`8b837abd`, records above): yes, those
  renders store correctly.
  - In arm E's case 250, every level that a three-target render stored
    reads back within 1 LSB of the exact reference at every texel. The
    800x600 chain's renders store L2 to L4 at pitches 256/128/64 and
    maxclips 200x150/100x75/50x37 on a 400x300 grid. Then L5 to L7, then
    L8 and L9. Render 2's pitches are padded past the widths (256 for
    200, 128 for 100, 64 for 50), and the odd sizes include 50x37,
    25x18, 12x9 and 3x2. The ALU levels differ on
    fewer bytes than arm A's level kicks. On 256x256 they differ on 0.
    A wrong pitch or maxclip would shear a level or cut it, which
    shows as max |d| far above 1. The worst on any arm-E level is 1,
    except 800x600 L1, which is the same on arm A and is not a
    three-target render.
  - dEQP: the 10 square 64x64 `generate.*` chains that take three levels
    a render all Pass on arm E, as on arm A (0 of 84 differ).
  - On the host, `tests/pvr_mip_mixed_pitch.rs` pins the same store
    words for NPOT, odd-width, one-texel-wide, one-texel-high and
    padded-pitch chains.

  Not covered on the board: a non-square three-level chain. dEQP's
  `non_square` 32x64 chains are refused at either setting, and the
  64x32 shape runs only on the host (`tests/pvr_mip_formats.rs`). That
  part is still open.
- Why case 216's frame is 44.20 ms with 40 kicks and with 21, while the
  GPU is busy only 7.8 to 9.0 ms of it (above). Until that is known, fewer
  kicks cannot pay.
- The combination with E1's tail, {1}, {2-4} and a tail kick for 5..9,
  would be 3 kicks a chain (15 mip kicks a frame, 52 -> 24). It is not
  designed here.
