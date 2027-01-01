<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# PowerVR partial render: the HWRT/RTA facts for open items 4, 5 and 9 (`pr-hwrt-note`)

Status: host reading. Written 2026-11-21 for plan #301 (issue #3), item
pr-hwrt-note, when the tip was a85e3112; line numbers are as they were there.
Items 4 and 5 were read again against the code on 2027-01-01 and are closed;
they name functions, not lines. Nothing in items 4 and 5 is measured on the
board. The three questions are items 4, 5 and 9 of
`docs/notes/pvr-pr-landed.md`, "What is open on parts 1 and 4". Marks:
**read** (a header or source line), **inferred** (a conclusion from it),
**unread** (a source this note could not read).

## What could and could not be read

- DDK headers, **read** (`third_party/ti-img-rogue-ddk-25.2`): the layout and
  field comments of `RGXFWIF_RTA_CTL`, `RGXFWIF_HWRTDATA`, the HWRT flags and
  states. The vendored tree holds headers only: no firmware or DDK host code
  that fills or reads the RTA words. A grep of the whole tree for `RTACtl`,
  `RTANum`, `MaxRTs`, `ui32RTACtlFlags` finds the struct
  (include/rogue/rgx_fwif_shared.h:1218-1230) and one trace string
  (include/rgx_fwif_sf.h:569). No `RTACtlFlags` bit is defined anywhere.
- Upstream Linux `drivers/gpu/drm/imagination/pvr_hwrt.c` at tag v6.12,
  **read** (facts only, cited as UP:line; nothing copied):
  `hwrt_data_init_fw_structure` UP:356-430, `pvr_hwrt_dataset_create`
  UP:456-501.
- Upstream `pvr_free_list.c` at v6.12, **read** (facts only):
  `pvr_free_list_reconstruct` UP-FL:560-605 rebuilds the page list, sets the
  firmware's stack top and zeroes the two allocated counts (:585-588), then
  for each HWRT data of the list sets state `HWR` and clears
  `HWRTDATA_HAS_LAST_GEOM` (our `HAS_LAST_TA`) in the flags (:590-600).
  **No RTA word is touched.** (Matches the 7.3-rc5 record in
  docs/notes/pvr-render-pool.md:1158-1177.)

## What upstream's `pvr_hwrt.c` does with `sRTACtl`, read

At creation, per HWRT data (UP:385-409): `render_target_index` 0,
`active_render_targets` 0, both array addresses 0, `max_rts` = the
dataset's `layers` (UP:50, :391). Only when `layers > 1` does it create two
firmware objects of `layers` dwords (`srtc_obj`, named the Shadow Render
Target Cache, UP:35-36, :394-401, and `raa_obj`, the Renders Accumulation
Array, UP:37-38, :402-408) and put their addresses into
`valid_render_targets_fw_addr` and `rta_num_partial_renders_fw_addr`. The
objects are created with no initialiser (NULL, UP:394-395, :402-403); that
they are zero is the allocator's property, **unread** here. `ui32RTACtlFlags`
is never written (the struct is copied from a zero-initialised dataset,
UP:353, :464). Nothing in `pvr_hwrt.c` touches the RTA words after creation.
Upstream's HWRT data is built once per dataset, never rebuilt.

## The structure, read

`RGXFWIF_RTA_CTL` is 32 bytes (rgx_fwif_shared.h:1218-1235, static_assert
:1232-1235), at offset 112 of `RGXFWIF_HWRTDATA` (member at :1277; pinned as
`HWRTDATA_RTA_CTL` = 112, fwif.rs:320):

| offset | member | header comment (rgx_fwif_shared.h) | writer |
|---|---|---|---|
| 0 | `ui32RenderTargetIndex` | "Render number" (:1219) | firmware (**inferred**) |
| 4 | `ui32CurrentRenderTarget` | "index in RTA" (:1220) | firmware |
| 8 | `ui32ActiveRenderTargets` | "total active RTs" (:1221) | firmware |
| 12 | `ui32CumulActiveRenderTargets` | "total active RTs from the first TA kick, for OOM" (:1222-1223) | firmware |
| 16 | `sValidRenderTargets` | "Array of valid RT indices" (:1225) | host |
| 20 | `sRTANumPartialRenders` | "Array of number of occurred partial renders per render target" (:1226-1227) | firmware counts, host allocates |
| 24 | `ui32MaxRTs` | "Number of render targets in the array" (:1228) | host |
| 28 | `ui32RTACtlFlags` | "Compatibility and other flags" (:1229) | unspecified |

What we build (driver/rust/src/gpu/pvr/render.rs): two arrays of
`RTA_MAX_RTS` dwords per HWRT slot, allocated once (`rta_valid_off`,
`rta_partial_off`); `hwrt_get` rewrites the valid array 0, 1, 2 and zeroes the
count array on every build of a slot, and writes the two addresses and
`ui32MaxRTs`, all with the knob only. Nothing writes offsets 0-12 or
`ui32RTACtlFlags`: they hold what the HWRT data holds. `fw_alloc` does not
zero; `hwrt_get` zeroes the HWRT data itself only when `hwrt_reinit` is set, so
without it a recycled slot keeps every word the firmware left there.

## Item 4: the count array is re-zeroed when a slot is rebuilt

**Closed: landed.** `hwrt_get` (driver/rust/src/gpu/pvr/render.rs), in its
knob-only block, writes zero over the slot's `rta_partial_off` array on every
build and flushes it (a newly allocated array is zeroed at the allocation).
Tests `with_the_knob_a_rebuilt_hwrt_slot_zeroes_its_partial_render_counts` and
`without_the_knob_a_rebuilt_hwrt_slot_leaves_the_rta_words_alone`.

A build happens when a slot is first used or taken over for another size or
sample count. `hwrt_get` returns a slot of the same size and sample count
without building, so between those frames the counts are the firmware's. The
array is its tally of "occurred partial renders per render target"
(rgx_fwif_shared.h:1226-1227). Whether the firmware zeroes it when a render
completes is **unread** and not dumped on a board.

## Item 5: `reset_hwrts` leaves the RTA counts and `ui32RTACtlFlags` alone

**Closed: no reset, on purpose.** `reset_hwrts`
(driver/rust/src/gpu/pvr/freelist.rs) sets each HWRT data that uses the list to
state `HWR` and clears `HWRTDATA_HAS_LAST_TA | HWRTDATA_PARTIAL_RENDERED`. It
writes no `sRTACtl` word and neither array, knob on or off. Its doc comment
records the DDK's `RGXProcessRequestFreelistsReconstruction` doing the same
(state and the has-last-geometry flag only), and upstream's
`pvr_free_list_reconstruct` touches no RTA word either (above). Tests
`reset_hwrts_leaves_the_rta_words_and_arrays_with_the_knob` and
`without_the_knob_reset_hwrts_moves_only_state_and_flags`.

A render that was partial-rendering at a reset can so leave counts behind.
Whether the firmware resets them on leaving `HWR` is **unread**; the host
cannot tell without a dump. No bit of `ui32RTACtlFlags` is defined in the
vendored tree and the host never writes it; only the stall dump reads it
(pr_diag.rs).

## Item 9: `RTA_MAX_RTS` = 3

**Verdict: harmless (internally consistent). Whether 3 is the number the
firmware wants for a non-layered render is unknown until a board run.**

Evidence:
- `ui32MaxRTs` is the "Number of render targets in the array"
  (rgx_fwif_shared.h:1228); the array is the render-target array, meaning
  layers, not colour attachments (the sibling members count "Render number",
  "index in RTA", "total active RTs", :1219-1223). render.rs:65-71 says the
  same and keeps 3 while `MAX_RT` is 4 (:61); docs/notes/mrt4-v3d-pvr.md:286-287
  agrees.
- Consistency holds: both arrays are `4 * RTA_MAX_RTS` bytes (render.rs:989),
  the valid array holds 0, 1, 2 (:1000-1002), `ui32MaxRTs` is the same 3
  (:1025). A firmware loop bounded by `ui32MaxRTs` stays inside both arrays.
  The valid array is non-null, the one condition the DDK names as an error
  (rgx_fwif_sf.h:569).
- What the headers do not give: a default or bound for a non-array render.
  The host sets no layer count; `ui32ActiveRenderTargets` is whatever the
  allocation holds (0 on a fresh slot). A loop over the active count reads
  nothing; a loop over `ui32MaxRTs` reads three indices and three counts,
  all in the arrays. Neither loop is readable here (**inferred**).
- Upstream's `ui32MaxRTs` is the dataset's layer count (UP:50, :391), so 1
  for a non-layered render, and for `layers <= 1` upstream leaves both
  array addresses null (UP:389-390, arrays only for `layers > 1`,
  UP:393-409). Upstream never runs a partial render, so the firmware's
  null-array complaint (rgx_fwif_sf.h:569, a partial-render-path check,
  **inferred** from its place among the trace strings) never fires for it.
  Our 3 is a deviation from upstream's 1 in value, forced in the arrays by
  the partial render's need for non-null ones; the value of `ui32MaxRTs`
  itself is ours to choose and 1 is the one upstream's layout implies for a
  one-layer render (**inferred**).

Implied change: none now; keep 3. If the board dump shows
`ui32ActiveRenderTargets` or `ui32CurrentRenderTarget` non-zero on a
non-layered render, or the firmware trace names an RTA problem after a
refused grow, the change is `RTA_MAX_RTS` = 1: one constant (render.rs:71),
knob-on only because the arrays are written only under the knob, and the
test at render.rs:4102 names the count.

## What the board could still show

For items 4 and 5: the count array on one HWRT slot after a partial render,
after the next frame on the same slot, and after a context reset with a
reconstruction. The stall dump (pr_diag.rs) prints the eight `sRTACtl` words
raw but not the count array (`HWRTDATA_RTA_CTL + RTA_CTL_NUM_PARTIAL_RENDERS`
holds its address). Neither upstream file writes an RTA word after creation,
so upstream gives no answer to what the firmware does with the counts.

For item 9: the `rta_ctl=` words in the stall dumps of
tools/cts/log/2026-12-30-am62p-gltest-bbe61da5-pr-regress/ (`shadow-on.log`)
and tools/cts/log/2027-01-01-am62p-gltest-bbe9c628-pr-paths/ (`270-f-on.log`),
both of a non-layered render, have `ui32ActiveRenderTargets` non-zero and
`ui32CurrentRenderTarget` zero. Item 9 above named a non-zero value as a
reason to look at `RTA_MAX_RTS` again; whether one active target says anything
about the array length is not established.

## Summary

| item | verdict | what the code does |
|---|---|---|
| 4 counts re-zeroed on rebuild | closed | `hwrt_get` zeroes the count array on every build of a slot, knob on |
| 5 `reset_hwrts` and the RTA words | closed, no reset | `reset_hwrts` clears state and flags only |
| 9 `RTA_MAX_RTS` = 3 | open: consistent, the right number not established | unchanged |
