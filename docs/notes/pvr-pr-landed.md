<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# The partial render, parts 1 and 4: what has landed

Host-only reading, no code, 2026-10-30 (plan #148 item pr-landed-note, issue
#3), first made at the integration tip e9e1600a so that the audit of parts 1
and 4 (pr-parts14-audit, whose report is not in the tree) had a durable
result. Read again against the code and the records on 2027-01-01. The design
is "Design: the firmware's partial render" in docs/notes/pvr-render-pool.md,
whose status paragraph is the current status; this note is not a replacement
of it. Paths are relative to the repository root; `render.rs` is
driver/rust/src/gpu/pvr/render.rs, `ccb.rs` and `freelist.rs` are beside it.

## Summary

- **Implemented**, behind `CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER` (default
  n, driver/zephyr/Kconfig): parts 1 and 4 and the frame side:
  src/pvr/spm.rs, the PR EOT data slot, the `frag_pr` block, the load shaders
  under tools/pco_shc, src/pvr/pr_zs.rs, the 3D_PR built from `frag_pr`, and
  the back end filling it (`pr_fill`, src/pvr/backend.rs). `pds_pr_bgnd` goes
  into the 3D and the 3D_PR where
  `CONFIG_YAKOGL_DRV_GPU_PVR_PR_BGND_PLACEMENT` says (render.rs
  `pr_bgnd_dw`); the default is D.
- **A colour frame without partial-render state gets no 3D_PR** (see "What a
  knob-on run can reach today").
- **Measured on the board**: see the end of this note.

Every behaviour below exists only with the knob
(`CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER`, off by default:
driver/src/pvr_render.c `pvr_render_partial_render`). `rr_sync_cfg` copies it
to `YdPvrRenderCfg.partial_render`.

## What each landed part does

"Offers a partial render" below is `submit`'s `pr_cmd`: the knob is on and the
kick has a filled `frag_pr` or stores no colour (`stores_colour`).

### Part 1: the PR commands, the fence words, the timeline

| behaviour | where |
|---|---|
| The geometry UFO block is one word longer than its 16 slots: the **geometry timeline** word at `gufo_off + 4 * GEOM_UFO_SLOTS` (allocated for both knob states; only used with the knob). Only the geometry CCB writes it | render.rs `ctx_init` (allocation), `submit` (`timeline_fa`) |
| The timeline starts 0 with the slots (below every seq, so the first kick's PR fence waits) | render.rs `ctx_init` |
| Geometry command of a kick that offers a partial render: `dk[13]` = timeline address, `dk[14]` = `seq - 1` (wrapping). Otherwise: `dk[13]` = the kick's own slot address, `dk[14]` = 0, as with the knob off | render.rs `submit` |
| With the knob every kick's geometry CCB gains a second UPDATE, timeline = seq, after the slot UPDATE, because later kicks' PR fences count on it. The ring reservation grows by 2 x 16 bytes | render.rs `submit` |
| Fragment CCB of a kick that offers a partial render: `FENCE_PR {timeline, seq}`, `3D_PR`, `UPDATE {FUFO_PR_DONE, seq}`, then `FENCE` (kick's slot), `3D`, `UPDATE` (fragment UFO); the reservation doubles. Any other kick queues the last three only | render.rs `submit` |
| The `3D_PR` body is 80 dwords, 320 bytes. With a zero `frag_pr` (a kick that stores no colour) it is a byte copy of the 3D command (`dk`). With a filled one it is `dk_pr`, which takes the PBE words (the whole array) and the EOT PDS data address (dword 15) from `frag_pr`, and ISP_ZLSCTL (dwords 24-25) from `frag_pr.isp_zlsctl` when that is not zero. The 3D and the 3D_PR then both carry the scratch flag (dword 76) and the background words at the placement's dwords | render.rs `submit`, `pr_bgnd_dw` |
| The UPDATE behind the 3D_PR writes `seq` to `FUFO_PR_DONE`, the word after the fragment fence word, which no fence tests. It runs once per kick that queued a 3D_PR, after the geometry, whether or not a partial render did. It must not write the timeline: by then later kicks' geometries may have finished, and writing the timeline took it back below what a later FENCE_PR needs, so that kick waited for ever (tools/cts/log/2026-12-30-am62p-gltest-bbe61da5-pr-regress/) | render.rs `submit`, `FUFO_PR_DONE`; tests `a_geometry_ahead_of_two_queued_fragments_keeps_its_fence_pr_met`, `no_order_of_the_two_queues_moves_the_timeline_back` |
| The stall dump names FENCE_PR in the pending client-CCB listing | render.rs `dump_cccb_pending` |
| The firmware's partial-render count (UPDATE_STATS element 1, `FWCCB_STATS_PARTIAL_RENDERS`) goes into the counters gl_test prints | ccb.rs `update_stats`, render.rs `fl_counters` |
| Command-type pins | `CCB_CMD_TYPE_3D_PR`, `CCB_CMD_TYPE_FENCE_PR` (fwif.rs; driver/tools/offsetof/ddk_abi_pins.h) |

### Part 4: the HWRT side

| behaviour | where |
|---|---|
| Two dword arrays per HWRT slot, `RTA_MAX_RTS` (3) dwords each, allocated once, offsets kept in the slot (`rta_valid_off`, `rta_partial_off`); `MAX_RT` (4 colour attachments) is a different constant | render.rs `hwrt_get` |
| On every build of a slot the valid render-target array is rewritten 0, 1, 2 and the partial-render count array is zeroed; between builds the counts are the firmware's | render.rs `hwrt_get`; tests `with_the_knob_a_rebuilt_hwrt_slot_zeroes_its_partial_render_counts`, `without_the_knob_a_rebuilt_hwrt_slot_leaves_the_rta_words_alone` |
| The HWRT data's `sRTACtl` words: `sValidRenderTargets` (+16), `sRTANumPartialRenders` (+20), `ui32MaxRTs` (+24) = `RTA_MAX_RTS`; `ui32RTACtlFlags` (+28) and the counters stay 0 | render.rs `hwrt_get`; offsets `RTA_CTL_*` in fwif.rs |
| `HWRTDATA_PARTIAL_RENDERED` (0x8) is never set by the host | render.rs `hwrt_get` (comment) |
| `reset_hwrts` clears `HWRTDATA_HAS_LAST_TA \| HWRTDATA_PARTIAL_RENDERED` along with setting the state to HWR, for every HWRT data that uses the reconstructed list, and leaves `sRTACtl` and both arrays alone | freelist.rs `reset_hwrts` |
| Pins: `sRTACtl`, `RGXFWIF_RTA_CTL`'s size and four member offsets, `HWRTDATA_PARTIAL_RENDERED`, `RTDATA_STATE_PARTIALRENDERFINISHED` | ddk_abi_pins.h |

### The gl_test cases

- Case 175 `refusehang` (driver/tools/pvrlab/gl_test.c `case_refusehang`): one
  kick in flight, frames of growing quad count into 1024x1024 until a frame
  asks for a grow, built with `FL_PROBE_NO_RESERVE` so the grow is refused at
  A = 0. Knob off: the 10 s stop (cause 4), then the counters and FAIL. Pass
  with the knob needs "partial renders" >= 1.
- Case 217 `forcedpr` (gl_test.c `case_forcedpr`): overlapping rectangles in a
  1024x1024 target with a 16-bit depth buffer, depth LESS, run with the free
  lists capped at 512 pages. A sweep of growing layer counts until the first
  step that runs out of parameter memory, then colour and depth read back
  against a computed image (driver/tools/pvrlab/README.md). Not in the default
  list; run by number.

- Case 268 `prordinary` (gl_test.c `case_prordinary`): ordinary frames, read
  back with the scratch block filled; none runs out of parameter memory.
- Case 271 `prvariants` (gl_test.c `case_prvariants`): forced partial renders
  over other targets, one arm per letter (driver/tools/pvrlab/README.md).

## Design "Host tests, landing with each part": covered and open

Test names are in render.rs's test module (the rig is `rig(partial_render)`)
unless noted.

| design bullet | covered by | state |
|---|---|---|
| render.rs: with the knob the fragment CCB holds FENCE_PR {timeline, seq}, 3D_PR (its size), UPDATE, FENCE, 3D, UPDATE; the geometry PR fence words are {timeline, seq - 1} | `with_the_knob_the_pr_trio_comes_first_on_both_ccbs` | covered for kicks that store no colour (also asserts the geometry timeline UPDATE, the UPDATE behind the 3D_PR writing `FUFO_PR_DONE`, the 3D_PR size 320 and the copy equality). The order of the two queues: `a_geometry_ahead_of_two_queued_fragments_keeps_its_fence_pr_met`, `no_order_of_the_two_queues_moves_the_timeline_back` |
| Not in the design: a colour kick with a zero `frag_pr` | `a_colour_kick_without_pr_state_queues_the_knob_off_commands_and_the_timeline_update`, `a_filled_kick_after_one_without_pr_state_finds_the_timeline_at_its_value`, `the_cause_4_stop_names_a_kick_without_pr_state`, `a_kick_without_pr_state_is_said_at_most_once_at_submit` | covered on the host |
| render.rs: without the knob the bytes are today's | `without_the_knob_the_commands_are_todays` and `the_knob_changes_only_the_pr_commands_and_the_geometry_fence_words` | covered, in the test rig; the km records: see open item 7 |
| Part 4: the RTA arrays and sRTACtl words in `hwrt_get` | `with_the_knob_the_hwrt_data_carries_the_partial_render_accounting`; knob off: `without_the_knob_the_partial_render_words_stay_zero` | covered |
| Part 4: `reset_hwrts` clears PARTIAL_RENDERED | freelist.rs `reconstruction_resets_every_hwrt_that_uses_the_list` (asserts flags 0x1 after, and an unrelated HWRT left alone) | covered |
| Pins | driver/tools/offsetof against the DDK headers (ddk_abi_pins.h), run by the gate's offsetof rows | covered for the lines listed above |
| backend.rs: PR PBE words, PR EOT data address, `pds_pr_bgnd` only with the knob | src/pvr/backend_tests.rs: `pr_knob_off_frag_pr_zero_and_words_unchanged`, `pr_pds_pr_bgnd_only_with_the_option`, `pr_frag_pr_for_800x600_rgba8`, `pr_frag_pr_for_the_2dw_and_msaa4_loads`, `pr_resources_are_owned_and_given_back`; the kick side in render.rs: `g1_a_zeroed_frag_pr_leaves_the_3d_words_as_todays_and_a_colour_kick_queues_no_3d_pr`, `g3_with_the_knob_a_filled_frag_pr_builds_the_3d_pr_from_it`, `g4_the_pr_pbe_array_replaces_every_slot_of_a_four_target_frame`, `g2_the_frag_pr_block_is_the_last_field_and_fixed_width` | covered |
| SPM scratch size per RT size (256x256, 800x600, 1600x1200, 4x MSAA) | src/pvr/spm.rs: `scratch_size_per_render_size`, `scratch_size_holds_the_pr_store` | covered |
| Background-load shader table entry decoded by our USC decoder | src/pvr/backend_tests.rs `spm_load_blob_matches_its_generator`, `spm_load_variant_blobs_match_their_generator`: the blobs, entry offsets, temps and constants against the generator's metadata (tools/pco_shc/) | covered for the blobs on the host; the board runs of all three shaders are at the end of this note |
| Depth/stencil words of the partial render | src/pvr/pr_zs.rs: `pr_zlsctl_swapped_stores_on`, `pr_zlsctl_unswapped_equal`, `pr_zlsctl_keeps_zonlyrender_and_loads`, `pr_zs_words_copy_of_3d` | the builder is covered; `pr_fill` carries its `isp_zlsctl` in `frag_pr` and the driver's 3D_PR writes it when non-zero (tests/pvr_pr_swapzs.rs `option_on_swapped_frame_pr_block_stores_and_loads_depth`, render.rs `g5_a_non_zero_frag_pr_isp_zlsctl_is_the_3d_pr_zlsctl`); the Z/S bases stay the 3D's |
| The grow counters and the HWRT clear | freelist.rs: `a_refused_grow_counts_exactly_the_verdict_counters_and_asks_again`, `a_refused_grow_survives_with_room_and_stops_only_at_the_maximum`, `reset_hwrts_clears_the_partial_render_flags_and_leaves_the_rest`, `without_the_knob_partial_rendered_is_never_set` | covered |

The ring-wrap behaviour of the larger reservation has no PR-specific test; it
is the existing `ring_reserve` (render.rs) with a larger `need`.

## What is open on parts 1 and 4

Status of each item of the 2026-10-30 list. A closed item names what closes
it; an open item names where the gap sits.

1. **The 3D_PR is no longer always a byte copy: closed.** `PvrRenderKick`
   has the `frag_pr` block (src/core/osal_render.rs, driver/src/pvr_render.h,
   render.rs with its offset asserts, test
   `g2_the_frag_pr_block_is_the_last_field_and_fixed_width`). With the knob
   and a filled block the 3D_PR takes the PR PBE words (the whole array) and
   the PR EOT PDS data address from it, and the 3D and 3D_PR carry the
   scratch flag (test
   `g3_with_the_knob_a_filled_frag_pr_builds_the_3d_pr_from_it`). The
   backend fills the block: SPM colour scratch, PR PBE, PR EOT data,
   `pds_pr_bgnd` with the load shader's entry, and `isp_zlsctl` (backend.rs
   `pr_fill`, `pr_load_init`, `pr_eot_data_write`, `pr_bgnd_words`; tests
   `pr_frag_pr_for_800x600_rgba8`, `pr_pds_pr_bgnd_only_with_the_option`).
   `submit` writes `pds_pr_bgnd` into the 3D and the 3D_PR where `pr_bgnd_dw`
   places it (nowhere at placement 0). The 3D_PR's Z/S bases are the 3D's
   (docs/notes/pvr-pr-zs.md). A colour kick with a zero block queues no 3D_PR.
2. **The geometry PR-fence offsets are still not pinned: open.**
   `submit` sets `dk[13]`/`dk[14]` by count; its comment there says the DDK
   CMDTA struct is not in the vendored headers, and ddk_abi_pins.h has no
   `partial_render_ta_3d_fence` line.
3. **The part 4 pins: closed.** `asPRBuffer` and `RGXFWIF_PRBUFFER_*`,
   `aui32FreeListHWRSnapshot`, the `sRTACtl` members,
   `HWRTDATA_PARTIAL_RENDERED` and `RTDATA_STATE_PARTIALRENDERFINISHED` are
   pinned in ddk_abi_pins.h; tools/cts/pr-pin-audit.py lists each
   partial-render constant and whether it is pinned.
4. **The count array is re-zeroed when a slot is rebuilt: closed.**
   `hwrt_get` zeroes it on every build (`34fc4920c`; test
   `with_the_knob_a_rebuilt_hwrt_slot_zeroes_its_partial_render_counts`).
5. **`reset_hwrts` and the RTA words: closed, no reset needed.** It leaves
   the counts and `ui32RTACtlFlags` alone, as the DDK's
   `RGXProcessRequestFreelistsReconstruction` does; the doc comment of
   `reset_hwrts` gives the reading (`cf5d6cd12`; tests
   `reset_hwrts_leaves_the_rta_words_and_arrays_with_the_knob`,
   `without_the_knob_reset_hwrts_moves_only_state_and_flags`). What the
   firmware leaves in the counts after a recovery has not been dumped on a
   board.
6. **The fence arithmetic after the timeline fix: closed.** The FENCE_PR
   passes when the timeline is at `seq` or above, the geometry command's own
   PR fence holds when the timeline equals `seq - 1`, and the FENCE on the
   geometry slot is an equality test (render.rs `submit`, `ctx_init`; the
   tests' model `run_geometry` / `run_fragment`). Measured on the board,
   one kick in flight included:
   tools/cts/log/2026-12-31-am62p-gltest-e125f7e4-pr-regress/.
7. **A golden for the knob-off words: closed.** The `render` and
   `render-verbose` scenarios of tools/pvr/km run with the knob off, and
   their records are compared with those of the C from before the partial
   render, up to the differences tools/pvr/km/README.md lists, none of them
   a partial-render word. `render-pr` and `render-pr-zs` pin the knob-on
   words (tools/pvr/km/records.sha256). The test rig compares the two knob
   states as well (`without_the_knob_the_commands_are_todays`,
   `the_knob_changes_only_the_pr_commands_and_the_geometry_fence_words`,
   `g1_a_zeroed_frag_pr_leaves_the_3d_words_as_todays_and_a_colour_kick_queues_no_3d_pr`,
   `pr_knob_off_frag_pr_zero_and_words_unchanged`).
8. **The stall dump: closed.** With the knob on, the cause-4 stop and the
   fence timeout print the partial-render section of pr_diag.rs
   (`pr_stall_dump`, `pr_diag::fmt_pr_stall`: assert buffer, HWRT data, the
   last 3D command's words, buffer addresses). The cause-4 stop, and the
   first fence timeout, also print the full stall dump with the pending
   client-CCB commands (`stall_dump`). The partial-render section has no
   3D_PR command. The first completed kick that had a partial
   render logs both commands' words and the firmware trace (`pr_dump_poll`).
   The firmware's debug trace groups are unmasked with the knob (fwinit.rs
   `FWINIT_PARTIAL_RENDER`).
9. **The RTA array length: open.** It is `RTA_MAX_RTS` = 3: it counts render
   targets of a render-target array, not colour attachments. A null
   `ValidRenderTargets` is the firmware's invalid setup (rgx_fwif_sf.h:569);
   with the knob on it is non-null. That 3 is the length the firmware expects
   for one render target is not established; docs/notes/pvr-pr-hwrt.md reads
   it as consistent and harmless.

Closed: 1 and 3 to 8. Open: 2 and 9.

## What a knob-on run can reach today

With `CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER=y`:

- Every kick's geometry CCB carries the timeline UPDATE; the FENCE_PR / 3D_PR
  / UPDATE trio and the geometry command's PR fence words only come with a
  kick that offers a partial render (render.rs `submit`). The firmware's debug
  trace groups are unmasked.
- The back end takes the default of `PVR_BACKEND_OPT_PARTIAL_RENDER` from the
  driver's knob by itself: `pvr_backend_init` asks
  `OSAL_QUERY_PVR_PARTIAL_RENDER` (src/osal/osal_internal.h) and logs
  `pvr_backend: partial render on (the driver's knob)`. An explicit
  `pvr_backend_set_option`, before or after, wins (src/pvr/pvr_backend.h). The
  gl_test and glmark2 samples set nothing.
- With the option on, `flush_frame` (src/pvr/backend.rs) asks `pr_fill` for
  state when all of these hold:
  - one colour attachment (a 4x sample store beside it does not count);
  - no tile buffer, not a mipmap level the GPU makes (`frame_clip`), and a
    draw-buffer list that starts at draw buffer 0;
  - a pixel size and sample count that `spm_load_for` (src/pvr/spm.rs) has a
    load shader for: one output dword at one sample or 4x, or two at one
    sample. The size is the surface format's (`surf_out_dwords`), so a lone
    two-dword integer target (RG32UI/I, RGBA16UI/I) gets state, as RGBA16F
    does. Four-dword targets (RGBA32UI/I, RGBA32F) get none (tests
    `two_dword_integer_targets_get_the_2dw_load`,
    `four_dword_integer_targets_get_no_block`, `rgba32f_gets_no_block`,
    tests/pvr_pr_eligibility.rs).
- `pr_fill` needs a colour scratch (`pr_scratch_for`). There are
  `PR_SCRATCH_SLOTS` of them, one per size, sample count and load shader. A
  further combination takes over the least recently used slot whose last kick
  has completed (tests `pr_scratch_reuses_the_least_recently_used_slot`,
  `pr_scratch_with_an_unfinished_kick_is_not_reused`, src/pvr/backend_tests.rs).
  With every slot in flight, or when the memory cannot be had, the kick gets no
  state and the back end says `no SPM scratch` once.
- Where all that succeeds, the kick's `frag_pr` is filled and the 3D_PR is
  `dk_pr`: the PR PBE words (the SPM scratch as the render target), the PR EOT
  PDS data and, with a depth/stencil buffer, a non-zero `isp_zlsctl`, with the
  scratch flag in the 3D and the 3D_PR. A partial render stores the tiles to
  the colour scratch.
- The stored tiles are loaded back by `pds_pr_bgnd`, which `submit` writes
  into both commands at the placement's dwords (render.rs `pr_bgnd_dw`;
  default D: `pds_bgnd` at 64..=69, `pds_pr_bgnd` at 70..=75).
- **A kick with a zero `frag_pr`** (the back end's option off, a frame it does
  not cover, no scratch) depends on whether its 3D stores colour:
  - a colour frame queues no 3D_PR: no FENCE_PR, no UPDATE behind it, and the
    geometry command's fence words are those of the knob off. Only the
    geometry timeline UPDATE remains. `submit` says "has no partial-render
    state ... no 3D_PR queued" once a boot, and the stop that ends such a kick,
    the early one below or the 10 s one, names it
    (`say_stopped_without_3d_pr`). The intent is that running out of parameter
    memory stops by name, where a copy of the 3D as 3D_PR could lose colour
    with no message;
  - a depth-only frame is unchanged: it keeps the trio, with a byte copy of
    the 3D as its 3D_PR.

  Measured with two colour attachments and the free lists capped
  (tools/cts/log/2027-01-01-am62p-gltest-bbe9c628-pr-paths/, `270-f-on.log`):
  the firmware reports out of memory, goes to its SPM state "PR blocked" and
  stays there, with no partial render, no assert and no GPU recovery. The
  driver of that commit ended it with the cause-4 stop and named the kick; it
  now stops it at once (below).
- At a free list at its maximum the knob changes the stop (`ccb.rs`
  `at_maximum_awaits_pr` in place of `at_maximum`): the driver says "awaiting
  the firmware's partial render" and waits, bounded by the render service's
  stop for a fence that does not move for `STOP_WAIT_MS` (10 s, cause 4). A
  partial-render notice clears the wait (`partial_render_arrived`).
- The exception is a kick that queued no 3D_PR and certainly has no way on.
  It stops at once with cause 2, without the "awaiting" line, and the stop
  names it. This needs all of the following:
  - when it was posted: every earlier kick had completed, the FWCCB held
    nothing unread, every growing list was at its maximum, and the firmware
    held no ready pages of one and no grow under way (render.rs
    `no_way_on_at_maximum`);
  - after the notice: it is still the oldest in flight with its geometry
    unfinished (`stuck_without_3d_pr`), and the batch of FWCCB commands has no
    grow request and no partial-render notice after the notice (`ccb.rs`
    `fwccb_service_with`).

  Any other kick without a 3D_PR waits as above. This early stop prints no
  stall dump and no firmware trace.
  Measured on the board with the same arm
  (tools/cts/log/2027-01-01-am62p-gltest-a7be37c6-pr-nostate/).
- With the knob off a full list stops with cause 2, as before.
- With the knob off nothing changes: no new command, no new word, the HWRT
  RTA words zero, `frag_pr` zero.

## What has run on the board

All on the AM62P; each directory's README.md has the numbers.

- Parts 1 and 4 only, before the frame side:
  tools/cts/log/2026-10-31-pr-neg175/, tools/cts/log/2026-10-31-pr-negative/,
  tools/cts/log/2026-11-02-pr-217probe/.
- Images with the frame side's code but `frag_pr` zero (the back end's option
  was not set): tools/cts/log/2026-11-pr-regress/,
  tools/cts/log/2026-11-pr-217/.
- `frag_pr` filled:
  - tools/cts/log/2026-12-29-am62p-gltest-951d4314-pr-217/: the firmware
    accepts the 3D_PR and a partial render runs, but case 217's picture is
    wrong at placements 0, A and B;
  - tools/cts/log/2026-12-30-am62p-gltest-08ae0984-pr-217/: right at
    placements C and D;
  - tools/cts/log/2026-12-30-am62p-gltest-7b443bde-pr-final217/: D as the
    default, cases 268 (ordinary frames), 217 and 175 pass;
  - tools/cts/log/2026-12-30-am62p-gltest-bbe61da5-pr-regress/: the regression
    set is unchanged with the knob; with one kick in flight the run stopped on
    the timeline going backwards;
  - tools/cts/log/2026-12-31-am62p-gltest-e125f7e4-pr-regress/: after that
    fix, one kick in flight completes, the cases pass and the regression set
    is unchanged.

The images above predate the change that queues no 3D_PR for a colour kick
with a zero `frag_pr`. Newer images, knob on unless said:

- tools/cts/log/2026-12-31-am62p-gltest-57c4e13e-pr-variants/, free lists
  capped: forced partial renders give right pixels at 800x600 (arm a), into
  RGBA16F with the two-dword load shader (arm b), at 4x MSAA with its load
  shader (arm c), and more than once in one kick (arm d); case 217 passes.
- tools/cts/log/2027-01-01-am62p-gltest-bbe9c628-pr-paths/: a forced partial
  render into RGBA16UI gives right pixels (arm e); a frame with two colour
  attachments stops by name (arm f, above); cases 175, 217 and 268 pass, and
  case 217 with the knob off stops with cause 2.
- tools/cts/log/2027-01-01-am62p-gltest-bbe9c628-pr-regress/: the regression
  set has the same outcomes with the knob off and on, and glmark2's common set
  completes with one kick in flight. No leg ran out of parameter memory, so this says nothing
  about a partial render. That record's knob-on logs name a mipmap level the
  GPU makes as a frame without state; such a frame completed, and none ran out
  of memory.
- tools/cts/log/2027-01-01-am62p-gltest-936bf8a2-pr-reuse/: a forced partial
  render from a reused scratch slot gives right pixels (arm g, leg `270-g-on`).
  The slot's constants buffer and DMA data were rewritten in place; its scratch
  memory was replaced, the earlier size's being too small. Case 217 passes.
- tools/cts/log/2027-01-01-am62p-gltest-a7be37c6-pr-nostate/: after the
  early-stop change, the frame with two colour attachments stops by name right
  after its out-of-memory notice; cases 175 and 217 pass through a partial
  render; glmark2's common set completes with one kick in flight, with no stop.
  No kick of the glmark2 leg lacked state or ran out of memory, so that leg
  does not test the early stop's decision.
- tools/cts/log/2027-01-01-am62p-gltest-484e27be-pr-depth/, free lists capped:
  - a depth-only frame (1024x1024, 16-bit depth texture, one sample) that ran
    out of parameter memory reads back the right depth after a partial render
    (arm h, leg `270-h-on`). The logged 3D and 3D_PR words are equal and there
    is no colour scratch;
  - a forced partial render from a reused scratch slot that kept its memory
    gives right pixels (arm i, leg `270-i-on`). That the memory was kept rests
    on the back end holding the same amount before and after the kick, and on
    the reuse rule; no address of the sweep's kick was read;
  - case 217 passes.
- tools/cts/log/2027-01-02-am62p-gltest-42982242-pr-regress/: the regression
  set again, knob off and on and one kick in flight, after the early-stop
  change. Every leg ends as in the `bbe9c628` regression record, with no stop,
  no partial render and no GPU recovery. Since `1a17843cc` the AM62P makes
  glGenerateMipmap's levels on the transfer queue by default, so those levels
  are no render kicks, and no knob-on log names a kick without state. The set
  therefore does not reach the early stop's decision; the evidence for the
  early stop is
  tools/cts/log/2027-01-01-am62p-gltest-a7be37c6-pr-nostate/ (`270-f-on.log`).

What these runs do not show, from their READMEs and the code:

- A partial render from a reused slot that kept its scratch memory: run only
  for RGBA8 at one sample, not with kicks in flight, and not for RGBA16F, a
  wide integer format or 4x. The address of the sweep's scratch was not read.
- Samples kept apart within a pixel at 4x (arm c's rectangles lie on whole
  pixels), and 4x at 1024x1024.
- The depth read back after a partial render anywhere but case 217 and arm h.
- A four-dword target, or a mipmap level, running out of parameter memory.
- A kick without a 3D_PR that still waits 10 s (for one: submitted behind an
  unfinished kick, or whose list reached its maximum during it). Only host
  tests cover these.
- A depth-only frame running out of parameter memory: run only at one size
  with a 16-bit depth texture, one sample and one partial render in the frame,
  not with separate depth and stencil buffers, a packed depth/stencil texture
  or 4x.

The knob stays off by default.
