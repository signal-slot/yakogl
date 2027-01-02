<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# The PowerVR kernel side in Rust: the host check

docs/source-form.md step 7 moved the PowerVR kernel side to Rust
(`driver/rust/src/gpu/pvr`: `mem`, `mmu`, `ccb`, `freelist`, `fwinit`,
`render`; driver/docs/pvr-kernel-rust.md has the inventory). This directory
proves, before any board, that the Rust does what the C it replaced did.

| file | what |
|---|---|
| `rec.h` | the recording platform: a 64 MiB carveout at 0xC0000000 in host memory, a register file, and the record both sides write (cleans `F`, invalidates `I`, barriers `B`, waits `D`, register writes `W` and reads `R`, log lines `L<level>`, results `=`, and at the end every non-zero word of the carveout `M`) |
| `scenario.h` | the scenarios, over a table of functions each side fills: `mem` (the allocators, the page tables), `ccb` (130 KCCB posts, the FWCCB service: grows from a pool and from a reserve, refusals, reconstructions, a context reset, an unknown command; the freelist audit), `fwinit` (the FWIF structures, the boot wait: started on the third tick, then a timeout with its trace and assert dump), `render` (a firmware model takes the kicks: renders of several sizes and sample counts, separate and combined kicks, the member-in-flight and UFO-ring waits, a dropped kick and the re-post, the MMUCACHE probes, a hardware recovery, two stalls with their dumps, HWRT recycles with and without the cleanup, a refused cleanup, the client CCBs round the ring); `render-pr` (Rust only: the same start with the partial-render knob on, see below), `render-pr-zs` (Rust only: one knob-on kick with a filled frag_pr that includes `isp_zlsctl`) |
| `record_c.sh`, `record_c.c` | cut the C out of origin/main 674ea1cf (`pvr_fw_boot.c`: allocators, MMU, FWIF globals, CCB, freelists, FWIF setup, boot wait, accessors; `pvr_render.c` whole) and run the scenarios on it; `record_c_verbose` is the same with `PVR_RENDER_VERBOSE` |
| `km_check.c` | the same scenarios on the Rust (`libyakogl_drivers.a` for the host, feature `pvr`), `km_check render-pr` (no C counterpart), and `km_check pins`, the Rust layout numbers as `PIN(value, expression)` lines |
| `pins_check.c` | compiles those lines into `_Static_assert`s against the vendored DDK headers (driver/tools/offsetof's way), compares the alignment-check table with `RGXFW_ALIGN_CHECKS_INIT_KM` and the MH tag names with `rgxmhdefs_km.h` |
| `rec_normalize.py` | sorts each run of consecutive `R`/`I` lines (see below) |
| `records.sha256` | the hashes the records must have (the records are not committed: about 2 MB of text); `render-pr.norm` and `render-pr-zs.norm` are the Rust's own records, not the C's |
| `fwinit-step7.diff` | the object table of the FWIF structures before and after the switch to the DDK sizes |
| `hostshim/` | the Zephyr headers the cut-out C includes |

`tools/check.sh` (row "pvr km_check") builds the Rust side, runs the pins and
every scenario, and requires the hashes. To see a difference instead of a
hash mismatch, rebuild the C records (`tools/pvr/km/record_c.sh <dir>`) and diff
them against `build/pvr-check/km/`. `record_c.sh` reads the C with
`git show 674ea1cf:...`, so it needs that commit in the object store. It is
not an ancestor of main: main's history starts at the release commit
`afb16335`, and 674ea1cf is reachable only from the pre-release history. The
gate needs only the hashes, not the commit.

## What "identical" means here

- `mem`: the Rust record is the C record, byte for byte (11,749 lines:
  every page-table entry, every allocation, every clean and barrier in
  order, the doorbell writes and readbacks, every log line).
- `ccb`: the same, byte for byte, up to four deliberate differences
  (26,313 lines; the C's are 26,261). After list 1 grew by 1024 pages from the
  shared grow pool, the C's reconstruction listed `backing + j` for every
  page. That gave the PM PFNs 0xc1430..0xc182f: 4 pages nobody owns, then
  1020 pages of list 2's backing (list 2 starts at 0xc1434). The C's
  freelist audit caught it: "= fl audit 1024", then "1026". The Rust
  reconstruction lists each grow's own pages (`freelist::page_phys`, the
  table `fl_grow_pfn`): the 1024 entries at 0x1432000..0x1432ffc are the
  pool's PFNs 0xc0830..0xc0c2f. Its audit accepts a grow's pages, so it
  reports only the scenario's two injected bad entries in list 3 ("=
  fl audit 0", then "2"); the C's log showed list 1's first four and hid
  them. The rest of the record is the C's, up to a second deliberate
  difference: the reconstruction writes the firmware structure from the
  host's counts, as the DDK's `RGXReconstructFreeList` does (issue
  #29907; before, it followed Linux drm/imagination's
  `pvr_free_list_reconstruct` and wrote only the stack top, from the
  firmware's count). It invalidates each list's firmware structure before
  reading the firmware's counts for its log line (28 more `I` lines, e.g.
  `I 0xa7630 64`). List 1's stack top (`0xa7640`) ends at 0xbff and its
  current pages (`0xa764c`) at 0xc00, the host's 3072 (the C wrote these
  two the same way), and its current base (`0xa7638`) moves to the
  array's start (entry 0, where the firmware's was entry 1024). Lists 4
  and 5, which the scenario grew, move the same way: current 768 and 48
  where the firmware said 512 and 16, with their stack tops and bases (9
  words of the final dump in all). Each reconstruction then
  says what it did (18 lines, e.g. "freelist id=1 reconstructed: 3072
  pages listed from entry 0, current 3072 from entry 0, ready 0, stack top
  3071 (the firmware had current 2048 ready 0 pending 0); 0 HWRT datas
  reset to HWR").
  The third: the render service's stops apply without the grow knob too
  (docs/notes/pvr-render-pool.md, the common set's round 2).
  The scenario asks list 6, at its maximum of 16 pages with no room for a
  grow, to grow 22 times. Each "no grow (reserve 8, pool 1024/1024, 16/16
  pages)" is now followed by "render: stopped: the parameter manager out
  of memory with its freelist at the maximum (list 6, 0 KiB); ..." (22
  lines). The scenario waits for no fence, so nothing else moves.
  The fourth (issue #29907): a reconstruction lists the pages from the
  stack base the build used, `max - listed` aligned down to 16 bytes, where
  the C started at `max - listed` itself. Only list 3 (26 pages, max 32)
  has a base that is not a multiple of four entries: its pages now sit at
  0x1c52010..0x1c52074 (entries 4..29), where they sat at
  0x1c52018..0x1c5207c (entries 6..31). Its first two stack entries held
  zero (25 words of the final dump move).
- `fwinit`: at the former allocation sizes (`PVR_LEGACY_SIZE_*`: the CCB
  controls at 24 bytes, the trace buffer at 864, the GPU utilisation at 10280)
  and the former object base (0xa1000) the Rust record is the C record, byte
  for byte (11,311 lines). The driver builds them at the DDK's sizes from the
  DDK's host main heap (0xc0000); that record is `fwinit-step7`, and its
  difference from the former is `fwinit-step7.diff`: the objects start
  0x1f000 higher, the CCB controls are 8 bytes smaller, the trace buffer 424,
  the GPU utilisation 24; the fault page is 4 KiB aligned, so what follows it
  keeps its distance from the base and the heap ends at 0xd8d28 (was
  0xb9d28).
- `render`, `render-verbose`: identical once each run of consecutive register
  reads and invalidates is sorted (33,256 and 21,363 lines). The render
  service's diagnostic log lines read registers and invalidate buffers inside
  their argument lists; C leaves the order of argument evaluation unspecified
  (the host compiler evaluates right to left) and Rust evaluates left to
  right. Every write, barrier, clean, wait, log line and result keeps its
  order. One deliberate addition to `render`: when the FWCCB batch that
  holds the scenario's grow request is first read, two invalidates (the
  fragment UFO and the geometry UFO ring); after the batch, the line "render:
  at grow request 1 (sampled when the batch was first read): last submitted
  34, last fragment done 33; 1 kicks in flight: 0 with TA done and 3D
  pending, 1 with TA pending" (`render::InFlight`). A deliberate difference
  in `render` (#42, `render::HWRT_MEMBERS`): a size whose pair is all in
  flight takes a second pair while one is free, where the C waited for the
  member two kicks back. In section C (eighteen 1024x600 kicks back to back)
  kicks 3 and 4 build a second 1024x600 pair (its HWRT data and common, the
  MMU cache invalidate of the new buffers: 2 more `render: HWRT 1024x600`
  builds, 28 against 26) instead of waiting; the member waits then start
  from kick 5, for the kick four back: 1013 waits of 1000 us against the
  C's 1018. In section I the second pair holds a slot, so the recycles start
  one size sooner (8 against 7). 33,377 lines. Nothing else moves.
- `render-pr` (Rust only, 15,822 lines; hashed after `rec_normalize.py`
  like `render`): the render scenario's start with the partial-render knob
  on (`km_api.render_pr`, which sets `cfg.partial_render` as render.rs's
  host tests do in `rig()`; `record_c.c` leaves it NULL). The C of
  674ea1cf has no partial render, so there is nothing to compare against:
  the hash pins today's Rust, and a change to the partial-render words
  moves it. Four 1024x600 kicks, each followed by its client CCB commands
  (`= geom ccb ...`, `= frag ccb ...`): (A) a zero `frag_pr` on a kick that
  stores colour: the knob-off commands (the geometry command's fence words
  {the kick's UFO slot, 0}; FENCE, 3D and UPDATE, no 3D_PR) and the second
  geometry UPDATE, on the timeline, with the driver's once-per-boot line
  "render: kick 1 has no partial-render state ..."; (B) a filled `frag_pr`
  (the values of render.rs's test `kick`: PBE pairs 0xB0..0xB7, EOT data
  0xC0): the geometry command's PR fence {timeline, seq - 1}, the fragment
  FENCE_PR on the timeline, 3D_PR and UPDATE (on the word after the fragment
  fence, `render::FUFO_PR_DONE`, never on the timeline) before the frame's
  FENCE, 3D and UPDATE; both fragment commands
  carry the SPM scratch flag (flags 0x00080180) and the 3D_PR differs in
  11 dwords (dw15 the PR EOT data, dw30..44 of the PR PBE words dw30..45), each listed
  against the 3D's, and the driver's once-per-boot line "render: frag_pr
  filled (placement 0)"; (C) the same kick with the firmware model stopped: the
  stall dump (FENCE_PR unmet; with the knob on it ends in the pr_diag
  section, `pr_diag::fmt_pr_stall`: the FW assert and HWRT lines, the 80
  words of the 3D command and the HWRT buffer addresses), a refused grow of list 3, the dump again, then
  released; (D) a zero block again, as (A). Before (A) and (D) are posted,
  four invalidates each: nothing is in flight and every list is at its
  maximum, so the driver reads the fragment fence, the FWCCB's offsets and
  the two growing lists (`render::no_way_on_at_maximum`). The firmware model
  passes FENCE_PR without testing it (it only knows FENCE and UPDATE); it
  does not run a partial render. `km_check render-pr` reproduces the record;
  there is no C record to diff it against.
- `render-pr-zs` (Rust only; hashed after `rec_normalize.py`): the same start
  with the knob on and one 1024x600 kick whose `frag_pr` is filled with
  fixed values: SPM scratch at `SC_GENERAL + 0xB000` (1,920,000 bytes), PR
  PBE pairs 0xE0..0xE7, EOT data 0xC8 (44 bytes) and `isp_zlsctl`
  0x0000000200000034; `pds_pr_bgnd` stays zero (km_check sets no
  placement, so it is 0 and the words go into neither command), and the kick logs "render:
  frag_pr filled (placement 0)" once. Both commands carry the SPM scratch flag (0x00080180) and the
  3D_PR differs from the 3D in 13 dwords: dw15 0xc8 (the PR EOT data),
  dw24/25 0x34/0x2 (ISP_ZLSCTL), dw30..44 the PBE words 0xE0..0xE7. Where
  `render-pr` pins the 3D_PR with a zero `isp_zlsctl`, this one pins the
  ZLSCTL words. `km_check render-pr-zs` reproduces the record.
- `ui32ExtJobRef`, a deliberate difference in all four render records
  (`render`, `render-verbose`, `render-pr`, `render-pr-zs`): every client
  CCB command of a kick carries the kick's seq at header byte 8
  (`render::ring_put`, `fwif::CCB_CMD_HEADER_EXT_JOB_REF`), where the C
  left 0, so the firmware's HWPerf packets name the kick
  (docs/notes/pvr-hwperf.md). The records gain only the `M` lines of
  those words (529, 20, 36 and 9 of them: 33,906, 21,383, 15,912 and
  14,467 lines); nothing else moves.
- The geometry slots' throttle, a deliberate difference in the same four
  records (issue #29208, `render::submit`): every kick reads the completed
  fence before it takes a slot, one 4-byte invalidate of the fragment UFO. The
  C read it only from the seventeenth kick of a boot on, when the slots had
  come round once; the counter wraps, so a small number no longer says that
  few kicks were made. Each of the first sixteen kicks of a record gains that
  one `I` line; nothing else moves.

## Not covered

- The render pool's free path from a recycled HWRT that grows (`free_bo`):
  the scenarios keep every target at most 1024 wide, where the buffers never
  grow. The callback is one line (pvr_render.c `rr_free_bo`).
- The firmware model is ours: it follows the protocol (the kick sets the
  client CCB write offset, UPDATE writes, FENCE compares), not the firmware's
  timing. The board runs are the proof against the real firmware.
