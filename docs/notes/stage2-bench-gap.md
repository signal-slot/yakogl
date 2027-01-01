<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Stage 2 (benchmarks): what is measured and what the criterion still needs

> Removed code: the derived tiled twin (`src/vivante/tiled_copy.rs`) and the
> knobs `gc_tiled_sample` (W10) and `gc_tiled_chain` (W11) are deleted
> (issue #24). Each uncompressed texture and single-sampled renderbuffer is
> one owned TILED resource, depth ones SUPER_TILED, with no linear copy
> ([`gc-tiled-storage.md`](gc-tiled-storage.md) section 6).
> What this note says of the deleted parts and their tests is history: its
> status lines are of their dates.

> `src/vivante/tiled_rt.rs`, the 32-bit tiled shadow, is deleted with its knob
> `gc_tiled_rt` (`gc_debug_set_tiled_rt`), its tile-status tables and its
> tests, and so is `src/vivante/ds_cache.rs`, the depth/stencil surfaces
> (issue #24). Colour textures and one-sample colour renderbuffers are owned
> TILED storage drawn in place, and every depth and stencil image is its GL
> object's own resource (`gc-tiled-storage.md` section 6). What this note says
> of the knob, its counts, its predictions and `ds_cache` is history.

Audit of 2026-10-15 at main `548860df`. Host only; nothing was run on a board.
Every number below is quoted from a committed record; the raw records
(`records/<board>/...`) are gitignored and were not read.

**Status at main `5ba988ee` (2026-10-18):** the audit text and tables below
are the 2026-10-15 state and are kept as written, except the Pi 4 Slint cells.
The state of each closing item is in "Work that closes stage 2" and in "Left"
at the end. Work that is running and not on main (the AM62P picture session,
the i.MX8MP page file in the tally, the GC mipmap and depth-resolve fixes, the
Pi 4 Slint bisect) counts as open.

**Status at main `445c5653` (2026-10-20):** the README glmark2 table holds
one score per board from this one commit: AM62P 461, Pi 4 193, i.MX8MP 42
(`381b0f09e:tools/cts/RESULTS.md`, "Common set"). `tools/cts/glmark2-pictures.txt`
has an `am62p`, a `pi4` and an `imx8mp` column of 33 scenes each, all from
this commit's runs, with no scene black. Items 1, 2, 3, 5 and 10 are done;
item 7 is done by value on all three boards and by eye on the AM62P
(at `bc43ea09`) and the Pi 4 (`d1e77916`,
`docs/notes/pi4-glmark2-pictures-by-eye.md`); the i.MX8MP's by-eye
verdicts are kept in `docs/notes/imx8mp-glmark2-pictures-by-eye.md` (measured on the Armadillo-X2; #17). What is left is in "Left" at the end.

**2026-10-19, the user's decision:** the demos are not tests or benchmarks.
The Slint sample stays and is kept working, but no stage 2 criterion is
measured with it, and the AGL cluster sample (`driver/samples/zephyr/cluster/`,
the UI of the external agl-slint-cluster repository) is removed: it drew the
same kind of cluster as the Slint sample. The common set is GM and GT. Items 4
(its Slint and cluster parts), 6, 8 and 9 below are withdrawn; the text about
SO, SV and CL is the record of the time.

## The criterion (ROADMAP.md, "2. Benchmarks on the three boards")

On each board, booted from its own storage with no host: glmark2-es2 at
800x600 runs all 33 scenes with no failed scene, no GL error and no scene out
of GPU memory, **every scene's picture has been checked**, and **a frame rate
is recorded for each scene**. The README glmark2 table holds one score per
board from one main commit under those conditions. (Until 2026-10-19 the
criterion also asked for the Slint sample and the AGL cluster demo with the
same picture on every board and a frame rate for each; see the status above.)

## Answer: are glmark2 pictures checked per scene today?

**No.** Nothing in the repository compares a glmark2 frame with anything.

- The glmark2 image (`driver/samples/zephyr/glmark2/src/main.cpp`,
  `platform.c`) holds no read-back, CRC or reference: it prints `FPS:` lines,
  `glmark2-frame:` / `glmark2-mem:` lines, and a GLMARK2 record of counts
  (score, scenes ran / failed / unsupported, GL errors raised, draws that
  sampled an incomplete texture).
- `tools/cts/common-tally.py` reads that record and the console. Its only
  per-scene judgement is `glmark2_scenes()` / `glmark2_cell()`
  (`tools/cts/common-tally.py:216-299`): a scene is amber when a line of
  `GLMARK2_BAD_LINES` (a GL error, an incomplete texture, a memory refusal;
  line 88) falls inside it, green otherwise. That is a **log-line check, not a
  picture check**: a scene that draws black with no error line is green.
- The only picture checks in the common set are the Slint and cluster
  **probes** (a `PROBES` record: five pixels and a crc16 of RGB565 samples,
  `slint probes pass ... crc16`). Nothing like it exists for glmark2.
- `README.md` and ROADMAP.md say so: "no picture of either [terrain, refract]
  has been checked yet". The Pi 4 session note lists "terrain not black" as
  "not shown by the record ... nobody looked at the panel"
  (the Pi 4 common-int board-session note, since retired, "The expected lines").
- The i.MX8MP has no console capture: its glmark2 evidence is the SNVS record
  (counts only), so not even the log-line check or an fps line exists
  (the i.MX8MP common-int board-session note, since retired, "glmark2 (GM)").

## Records the table rests on (newest per board)

| Board | Record | Commit | Notes |
|---|---|---|---|
| am62p | the retired AM62P common-int board-session note (2026-10-14; `records/am62p/common-cd738b1a`) | `cd738b1a` (+ docs commit `d5cb878`) | GM, SO, CL, GT ran; **SV returned 0 console bytes**. Per-scene fps present (console). Earlier GM: `dc740b98f:tools/cts/RESULTS.md` "AM62P: glmark2 (GM image) on `f2a13877`" (score 465, 33 scenes). Commit 504d4fae (256 MiB carve-out) has not been run on a board. |
| pi4 | the retired Pi 4 common-int board-session note (2026-10-14; `d64e995b`, the code of `79c73ea2`) | `79c73ea2` | all five rows done, resets 0. The note quotes fps for terrain, refract and shadow only; the other per-scene lines are in the gitignored console. |
| imx8mp | the retired i.MX8MP common-int board-session note (`b568940`) and `dc740b98f:tools/cts/RESULTS.md` "i.MX8MP: common set on main a63fcc5b" (2026-10-14) | `a63fcc5b` | no console: counts and probes only; score 43. |

## Board x benchmark table

Cell form `ran / fps`. "ran" is the record's verdict; for pi4 and imx8mp the
record counts only (33 ran, 0 failed), so a scene is "ran" but not named
individually. `fps` is the per-scene frame rate where a committed file gives
it, `none` otherwise.

Columns that are the same for every glmark2 row, stated once instead of 99
times:

- *Picture checked*: **no**, on all three boards and all 33 scenes (no code
  path; see the answer above). The only evidence is "no GL-error /
  incomplete-texture / memory-refusal line" (AM62P and Pi 4 consoles) or
  "failed 0" (i.MX8MP record).
- *Same picture on every board*: **not established** for any scene; no frame
  was compared across boards. Pictures known wrong earlier: terrain (black
  texture, all boards) and refract (AM62P, Pi 4); both fixed on the host,
  unverified on a board.
- *Rests on*: AM62P the retired AM62P board-session note (`cd738b1a`);
  Pi 4 the retired Pi 4 board-session note (`79c73ea2`); i.MX8MP
  the retired i.MX8MP board-session note and `dc740b98f:tools/cts/RESULTS.md`
  (`a63fcc5b`).

| # | scene (options) | am62p | pi4 | imx8mp |
|---|---|---|---|---|
| 1 | build use-vbo=false | ran / 102 | ran / none | ran / none |
| 2 | build use-vbo=true | ran / 879 | ran / none | ran / none |
| 3 | texture nearest | ran / 939 | ran / none | ran / none |
| 4 | texture linear | ran / 935 | ran / none | ran / none |
| 5 | texture mipmap | ran / 920 | ran / none | ran / none |
| 6 | shading gouraud | ran / 705 | ran / none | ran / none |
| 7 | shading blinn-phong-inf | ran / 606 | ran / none | ran / none |
| 8 | shading phong | ran / 485 | ran / none | ran / none |
| 9 | shading cel | ran / 414 | ran / none | ran / none |
| 10 | bump high-poly | ran / 329 | ran / none | ran / none |
| 11 | bump normals | ran / 845 | ran / none | ran / none |
| 12 | bump height | ran / 710 | ran / none | ran / none |
| 13 | effect2d kernel 0,1,0 | ran / 173 | ran / none | ran / none |
| 14 | effect2d kernel 1,1,1,1,1 | ran / 112 | ran / none | ran / none |
| 15 | pulsar | ran / 889 | ran / none | ran / none |
| 16 | desktop blur | ran / 47 | ran / none | ran / none |
| 17 | desktop shadow | ran / 145 | ran / none | ran / none |
| 18 | buffer map | ran / 62 | ran / none | ran / none |
| 19 | buffer subdata | ran / 62 | ran / none | ran / none |
| 20 | buffer interleave map | ran / 69 | ran / none | ran / none |
| 21 | ideas | ran / 180 | ran / none | ran / none |
| 22 | jellyfish | ran / 158 | ran / none | ran / none |
| 23 | terrain | ran, **out of GPU memory**, FB incomplete every frame / 1 | ran, no refusal / 3 | ran / none |
| 24 | shadow | ran, **out of GPU memory** / 3 | ran / 5 | ran / none |
| 25 | refract | ran, **1694 incomplete-framebuffer errors** / 85 | ran, no refusal / 2 | ran / none |
| 26 | conditionals frag 0 vtx 0 | ran / 951 | ran / none | ran / none |
| 27 | conditionals frag 5 vtx 0 | ran / 546 | ran / none | ran / none |
| 28 | conditionals frag 0 vtx 5 | ran / 952 | ran / none | ran / none |
| 29 | function low | ran / 788 | ran / none | ran / none |
| 30 | function medium | ran / 559 | ran / none | ran / none |
| 31 | loop fragment-loop=false | ran / 741 | ran / none | ran / none |
| 32 | loop fragment-uniform=false | ran / 741 | ran / none | ran / none |
| 33 | loop fragment-uniform=true | ran / 258 | ran / none | ran / none |
| | **score** | 465 (`cd738b1a`, also `f2a13877`) | 183 (`79c73ea2`) | 43 (`a63fcc5b`, `cd738b1a`) |
| | GL errors | 2573 raised | 0 | "15 or more" (counter saturates) |

The AM62P fps are the console lines of the `cd738b1a` run at the 64 MiB
carve-out (before 504d4fae).

### SO, SV, cluster

| Benchmark | am62p | pi4 | imx8mp |
|---|---|---|---|
| **SO** slint view off | ran; probes pass, crc16 c592; picture checked by the probes (5 pixels + crc16, tolerance 1 per channel); equal to imx8mp (`08420862 00210842 c5920883`), Pi 4 one RGB565 step off; fps **none**. `am62p-common-int.md`, `cd738b1a` | ran; probes pass, crc16 c592, the reference, at `c854e0ae` (`381b0f09e:tools/cts/RESULTS.md`, "Common set", Pi 4 row; SO `20261017-1049-SO-ecddbcab`); the fps is in that cell. The 312b / `0xe7113010` of `79c73ea2` is not reproduced (`docs/notes/slint-pi4-fingerprint.md`). Earlier run: `pi4-common-int.md`, `79c73ea2` | ran; probes pass, crc16 c592; fps none. `381b0f09e:tools/cts/RESULTS.md` "i.MX8MP: common set on main a63fcc5b" |
| **SV** slint view on | **no result**: 0 console bytes, `verdict=empty`, not repeated (the AM62P board layer has no scan-out view; the SV image is the SO image, so this row is the copy path again). `am62p-common-int.md`, `cd738b1a` | ran; probes pass, crc16 312b at `79c73ea2`, identical to SO (c592 again at `c854e0ae`, SV `20261017-1051-SV-225de061`); "the window is a view into the framebuffer (no copy)"; fps none. `pi4-common-int.md` | ran; probes pass, crc16 c592, identical to SO; fps none. `381b0f09e:tools/cts/RESULTS.md` (`a63fcc5b`) |
| **cluster** | ran; probes pass, crc16 110c; **1024x600**, rate and draw time in the console record. `am62p-common-int.md`, `cd738b1a` | ran; probes pass, crc16 7b93; **1920x720**, rate and draw time in the console record; fingerprint `0xfdf7d08f` equal to the 8abeaabb baseline. `pi4-common-int.md`, `79c73ea2` | ran; probes pass, crc16 b107; **fps none** (no console). `381b0f09e:tools/cts/RESULTS.md` (`a63fcc5b`) |

"Same picture on every board" for the cluster is not met by construction: the
panels differ (1024x600, 1920x720, 1280x800), the probes sample different
pixels, and the crc16 values (110c, 7b93, b107) are not comparable. The only
cross-board picture comparison is Slint SO: AM62P and i.MX8MP equal, Pi 4 one
step off at `79c73ea2` and equal again at `c854e0ae`. A frame rate is recorded for the cluster on two boards of three and
for Slint on none.

## Gap against the criterion

| Criterion part | am62p | pi4 | imx8mp |
|---|---|---|---|
| 33 scenes run, none failed | yes | yes | yes (counts) |
| no GL error, no scene out of GPU memory | **no** at 64 MiB (terrain, shadow, refract; 2573 errors); 504d4fae unmeasured | yes (0 errors) | yes (0 errors, `a8fdc9f0`) |
| every scene's picture checked | **no** | by eye, 33 of 33 right (`d1e77916`, `pi4-glmark2-pictures-by-eye.md`) | by value (column `imx8mp`); by eye: verdicts in `docs/notes/imx8mp-glmark2-pictures-by-eye.md`, measured on the Armadillo-X2 (#17) |
| same picture on every board | **no** | **no** | **no** |
| frame rate, glmark2 | per scene | score and 3 scenes | per scene (`a8fdc9f0`) |
| frame rate, Slint | none | none | none |
| frame rate, cluster | yes | yes | yes (`a8fdc9f0`) |
| SV ran | **no** (0 bytes) | yes | yes |
| README table from one main commit | scores come from three different commits (`f2a13877`, 2026-10-04, `cd738b1a`) | | |

## Work that closes stage 2

1. **Add a per-scene picture value to the glmark2 image.** Read each scene's
   last frame back (a set of probe pixels or a crc over the 800x600 window) in
   `driver/samples/zephyr/glmark2/src/main.cpp` and print it in the
   `glmark2-frame:` line, so the picture exists as data on every board.
   Status: done. `a47a8a37` (the `glmark2-picture:` line: 5 probe pixels,
   crc16, crc16q, grid mean, `black yes|no`) and `8e1f02fe` (the row is
   cleared before `glReadPixels`; the GM image builds for the three boards),
   in `driver/samples/zephyr/glmark2/src/main.cpp`; format in
   `driver/docs/glmark2.md`. Run on the i.MX8MP at main `a8fdc9f0`: 33
   scenes with a picture value (record `c94891d5`, `381b0f09e:tools/cts/RESULTS.md`).
   All three boards ran it at main `445c5653` (2026-10-20,
   `381b0f09e:tools/cts/RESULTS.md`): 33 scenes with a picture value on each board.
2. **Make `tools/cts/common-tally.py` judge pictures.** Beside
   `glmark2_scenes()` / `GLMARK2_BAD_LINES`, compare each scene's value with a
   committed per-scene reference table (a new file next to
   `tools/cts/common-tree.txt`, with a tolerance like the Slint probes) and
   turn a mismatch or an all-black scene into an amber or failed cell; extend
   `tools/cts/cts-selftest.sh` and the fixtures in `tools/cts/testdata/`
   (`glmark2-clean.txt`, `glmark2-terrain-0x502.txt`).
   Status: done. `79be44fa`: `tools/cts/common-tally.py` judges each scene
   against `tools/cts/glmark2-pictures.txt` (`match`, `mismatch`, `black`,
   `absent`, `no reference`; tolerance 8). The table has the `host` column
   (all `black yes`) and the three board columns `am62p`, `pi4` and `imx8mp`,
   33 scenes each, all from the runs of main `445c5653` (2026-10-20,
   `381b0f09e:tools/cts/RESULTS.md`). None is black or absent. The `am62p` column
   matches the earlier one, which was looked at on the panel at `bc43ea09`,
   in 29 of 33 scenes. At this commit the `pi4` and `imx8mp` columns were
   regression baselines. The `pi4` column has since been looked at by eye, 33
   of 33 right (`d1e77916`, `docs/notes/pi4-glmark2-pictures-by-eye.md`); the
   `imx8mp` column stays a regression baseline, and the by-eye verdicts for
   the i.MX8MP are kept in `docs/notes/imx8mp-glmark2-pictures-by-eye.md`, measured on the Armadillo-X2 (#17).
3. **Make the i.MX8MP's glmark2 evidence per scene.** It has no console: carry
   the per-scene picture values and fps in the SNVS record (`record.rs`,
   decoded by `tools/board.sh`) or give the board a console path. Without
   this, items 1-2 cannot cover the third board and no per-scene fps exists.
   Status: done. `imx8mp-gm-record` (kinds GM_PAGE and RATE) and the first
   full run at main `a8fdc9f0` (2026-10-18): 66 boots, 33 scenes with fps and
   a picture value each, recorded in `c94891d5` (`381b0f09e:tools/cts/RESULTS.md`,
   "i.MX8MP common set from main `a8fdc9f0`"). `common-tally.py imx8mp`
   reads the page file when it sits beside the tree's runs
   (`tally-imx8mp-pages`). The record of main `445c5653` is the current one.
4. **Record frame rates for Slint, for every Pi 4 scene and for the i.MX8MP
   cluster.** Print the per-scene fps table in `common-tally.py` output for
   the Pi 4, add a frame rate to the Slint sample's output
   (`examples/slint/`), and add the cluster's fps to the i.MX8MP
   record.
   Status: done. The per-scene ms/frame table and the A/B diff of two
   glmark2 runs in `tools/cts/common-tally.py` (`479ba0f9`; all 33 scenes and
   ms/frame from `FrameTime` in `2cd8748d`); the Slint sample's `slint-frame:`
   ms_per_frame console line every 120 frames (`b1c13ee3`,
   `examples/slint/`); the tally's SO and SV cells print Slint
   ms/frame and fps (`cc5b0dda`). The Pi 4 Slint ms/frame in SO and SV
   is in the record of `33a0f264` (`a8fdc9f0`); its older `slint: animation:`
   line gave copy and view fps at `c854e0ae`. The i.MX8MP cluster fps is in the record of `a8fdc9f0` (kind RATE,
   `c94891d5`). Not measured:
   Slint ms/frame on the AM62P (its RESULTS row is `1d54a4eb`, before the
   line) and on the i.MX8MP (no console). Withdrawn on 2026-10-19 for Slint
   and the cluster (demos, not benchmarks); the glmark2 part stands.
5. **Measure the AM62P at the 256 MiB carve-out** (504d4fae) with
   `tools/cts/cts-common.sh am62p build|run`: terrain and shadow must stop
   running out of memory, refract must lose its incomplete-framebuffer lines,
   the GL error count (2573) must fall to 0. This is plan #149 item
   `am62p-common-carveout`.
   Status: done. `504d4fae` (256 MiB carve-out). `docs/notes/am62p-render-pool-glmark2.md`:
   board `e3749a25`, 0 `render pool exhausted`, 0 incomplete
   framebuffers, 0 GL errors. `381b0f09e:tools/cts/RESULTS.md`, AM62P row at
   `1d54a4eb`: 289, 33 scenes, 0 failed, 0 GL errors. The board gave 462 at
   `e9f562d8` under the EGL double buffer (`381b0f09e:tools/cts/RESULTS.md`, AM62P
   notes).
6. **Repeat AM62P SV** until it returns a record (0 bytes at `cd738b1a`), or
   decide that SV is not a row on the AM62P because its board layer has no
   scan-out view (`tools/cts/common-tree.txt`: "the row is the copy path
   again").
   Status: done. The AM62P SV row returned a record at `1d54a4eb`
   (`381b0f09e:tools/cts/RESULTS.md`, "Common set": SV `20261016-1928-SV-904fa4f0`, all
   five rows done), so SV stays a row. Withdrawn on 2026-10-19: SV is no row
   of the common set any more.
7. **Check terrain and refract on a board.** Both are "fixed on the host" and
   no picture has been checked; item 1 supplies the check; run both on all
   three boards and put the result in `README.md`.
   Status: done by value on the three boards, by eye on the AM62P and, since
   `d1e77916`, the Pi 4 (terrain and refract included,
   `pi4-glmark2-pictures-by-eye.md`); the i.MX8MP's by-eye verdicts are in
   `docs/notes/imx8mp-glmark2-pictures-by-eye.md` (measured on the Armadillo-X2; #17). At
   main `445c5653` all three boards drew terrain and refract, and neither is
   black on any of them (`tools/cts/glmark2-pictures.txt`). Terrain's mean
   is 120 129 44 on the AM62P and the Pi 4. The AM62P's terrain and refract
   were looked at on the panel at `bc43ea09` (green hills, the bunny). The
   Pi 4 and i.MX8MP have no camera on their panels (the Pi 4 was checked from
   its frame dump). Frame times at
   `445c5653` are in the records for the AM62P and the Pi 4. The i.MX8MP
   runs both scenes slowly.
8. **Settle the Slint picture across boards.** Decide whether the Pi 4's
   p2 0862 / crc16 312b is the new reference (the Pi 4 session note says the
   reference fingerprint then needs updating) or a regression (candidates
   npot, femtovg-pin; unbisected), then compare the same pixels on all three
   boards.
   Status: open. `f007eeea`, `docs/notes/slint-pi4-fingerprint.md`: the
   reference stays (c592, `0xfaa46995`); the Pi 4 gave it at `c854e0ae`. The
   312b came back at `499b946e` and at `33a0f264` (`a8fdc9f0`,
   `381b0f09e:tools/cts/RESULTS.md`, Pi 4 row and its notes; #1284),
   so it is a regression, not a one-off. No commit is named for the move;
   the bisect over `c854e0ae..499b946e` is not run (first suspect
   `c6f17516`, the note). Withdrawn from stage 2 on 2026-10-19: the Slint
   sample is a demo; its Pi 4 picture stays a known defect of the demo
   (#1284).
9. **Define "same picture" for the cluster.** The panels differ in size:
   either render at a common size or compare per-panel probes against a
   resolution-independent reference; implement in `common-tally.py` and the
   cluster sample's PROBES (`driver/samples/zephyr/cluster/`).
   Status: done in code; run on two boards, open on the AM62P. Design
   `794f3fc3` (a design note, no longer in the tree); probes at
   panel-independent positions `7a891e22` (`driver/samples/zephyr/cluster/`);
   `3db3e7cb` judges the PROBES record points against
   a picture reference list (not kept in the tree) in `tools/cts/common-tally.py`. Picture
   match on the i.MX8MP (crc16 0406, `a8fdc9f0`, `c94891d5`) and on the Pi 4
   (crc16 cc47, `33a0f264`, `a8fdc9f0`; `381b0f09e:tools/cts/RESULTS.md`). The AM62P
   row is `1d54a4eb`, before the new probes: not run with them. Withdrawn on
   2026-10-19: the cluster sample, its probes and `cluster-picture.txt` are
   removed.
10. **One main commit for the README glmark2 table.** After 1-9, run the
    common rows (GM, GT) on all three boards at the same main commit
    (`tools/cts/cts-common.sh <board> build|run`) and update the `README.md`
    glmark2 table from those records.
    Status: done. On 2026-10-20 the GM and GT rows ran on all three boards
    from main `445c5653` (`tools/cts/board-stage.sh <board> common`, plus the
    i.MX8MP's per-scene record, `tools/board.sh imx8mp gm ... pictures`).
    The README table reads AM62P 461, Pi 4 193 and i.MX8MP 42, all at
    `445c5653`. Each board's row in `381b0f09e:tools/cts/RESULTS.md` cites that
    commit.

## Left

Withdrawn on 2026-10-19 (owner): items 4 (its Slint and cluster parts), 6, 8 and 9. The Slint sample is a demo, not a test or benchmark, and the AGL cluster sample was removed; neither is a row of the common set.

What is left is tracked in GitHub issues, not here:

Items 1, 2, 3, 5 and 10 are done at main `445c5653`. Item 7 is done by value.

- Pictures by eye: the Pi 4's 33 pictures are checked, all right (`d1e77916`,
  `docs/notes/pi4-glmark2-pictures-by-eye.md`). The `imx8mp` column of
  `tools/cts/glmark2-pictures.txt` is a regression baseline; the by-eye verdicts
  for the i.MX8MP are kept in `docs/notes/imx8mp-glmark2-pictures-by-eye.md`, measured on the
  Armadillo-X2 (same SoC and GPU; #17). Its
  `[texture] texture-filter=mipmap` picture changed at `0d21ab47`, and which
  picture is right is not known (`381b0f09e:tools/cts/RESULTS.md`, i.MX8MP notes).
- Speed: terrain, shadow and refract on the AM62P (CPU GL-call time; slices
  under `tools/cts/log/`). Terrain on the Pi 4 is no longer slow: a Pi 4 slice (`pi4-slow-terrain.md`, "Current state"; #1209).
  Terrain, shadow and refract on the i.MX8MP (GC7000UL) are measured on the
  Armadillo-X2 (same SoC and GPU, not the stage-2 board; development
  measurements, not stage-2 results; words and slice paths only here, #1204,
  #1106, #15). The measured causes differ per scene:
  - Terrain is held by the CPU waiting on GPU kicks (host pins in
    `tests/gc_chain_open_kick.rs`; the knob `gc_chain_open_kick`, default off,
    keeps the mipmap chain in the open kick). The X2 A/B of that knob is
    `tools/cts/log/2026-12-24-x2-glmark2-d540dd94-abchain/`: with
    `gc_chain_open_kick` on, terrain's kick waits leave the frame's GL calls
    and move to the swap. The frame is then held by GPU time, which is about
    the same in both arms, and the pictures match. Shadow and refract do not
    change beyond noise there (refract's GL-call time also moves to the swap).
  - Shadow and refract are held by the display at one screen buffer, not by
    the depth resolve or by fragment work
    (`tools/cts/log/2026-12-21-x2-glmark2-722a5b08-ab-ts/`: `gc_tiled_rt` on
    differs from off by a negligible amount, the pictures match).
  - At 3 screen buffers with W12a on, refract and shadow gain and terrain does
    not; terrain's knob-on picture is wrong
    (`ls -d tools/cts/log/*-x2-glmark2-*-abw12a`, currently
    `tools/cts/log/2026-12-23-x2-glmark2-ed0102cf-abw12a/`).
  - The state before:
    `tools/cts/log/2026-12-13-x2-glmark2-72972ba4/`.

  Landed on main behind knobs, all default off: `gc_chain_open_kick` (C5), and
  at the time `gc_tiled_rt` (W1 to W5, W7 to W9, and W12a's tiled depth).
  `gc_tiled_rt` is deleted since, as are W10's and W11's knobs: owned storage
  replaced them, and W6 (`gc_tiled_rt` on by default) no longer applies. Host counts per
  scene: `gc-slow-host-counts.md`; per-scene notes: `gc-slow-terrain.md`,
  `gc-slow-shadow-refract.md`, `x2-glmark2-slow-scenes.md`.
- AM62P display: a camera look at the panel for torn frames in a light
  scene, the line-buffer read-ahead question, and whether to wire
  `am62p_dss_wait_vsync` as `wait_vblank` (`docs/notes/am62p-flip-latch.md`).

## Armadillo-X2 sessions

- The 2026-11-24 and 2026-11-25 attempts at terrain, shadow and refract
  stopped because the podman container `slint-launcher` was running. Later X2
  sessions produced slices: `tools/cts/log/2026-12-13-x2-glmark2-72972ba4/`
  (before), `tools/cts/log/2026-12-21-x2-glmark2-722a5b08-ab-ts/`,
  `tools/cts/log/2026-12-23-x2-glmark2-ed0102cf-abw12a/` and
  `tools/cts/log/2026-12-24-x2-glmark2-d540dd94-abchain/`. The Speed bullet
  above says what each shows.
- The X2 is the same SoC (i.MX8MP) and GPU (GC7000UL) as the Verdin iMX8MP but
  not the stage-2 board. Its slices are development measurements, not stage-2
  results.
