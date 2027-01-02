<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Roadmap

YakoGL's work runs in five stages, in this order. Each stage has a
criterion that can be checked from the repository, and a stage is done when
its criterion is met and the record is committed. The state written under
each stage says where the stage stands and points to its records; it quotes
no result figure. The board results are the slices under `tools/cts/log/`,
and `python3 -I tools/cts/slices.py state` prints them (`--board`, `--set`,
`--mustpass`; `families` groups the not-pass cases by cause). Other sources
are `docs/es2-cts-failures.md`, `docs/es3-cts-failures.md`,
`docs/release/checklist.md` and `CHANGELOG.md`. Known defects are tracked as
GitHub Issues.

The order is a priority, not a schedule. Board time and review go to the
lowest-numbered stage that is not done. Stage 4 runs on the host in parallel
with stages 1 to 3 and takes a board only when the earlier stages do not need
it. Stage 5 starts after stage 3.

The three boards of stages 1 and 2:

| Board | SoC | GPU |
| --- | --- | --- |
| Toradex Verdin AM62P | TI AM62P | Imagination PowerVR BXS-4-64 |
| Toradex Verdin iMX8M Plus | NXP i.MX 8M Plus | Vivante GC7000UL |
| Raspberry Pi 4 | Broadcom BCM2711 | Broadcom V3D 4.2 |

## 1. OpenGL ES 2.0: zero dEQP-GLES2 failures

**Criterion.** On each of the three boards, one run of the whole dEQP-GLES2
mustpass list (17,165 cases, `tools/cts/gles2-mustpass.txt`), built from one
main commit and run on the GPU, reads 0 Fail, 0 crashes and 0 cases without a
result. NotSupported is only the agreed set (34 cases, the same on every
board: `clip_control`, `compressedtexsubimage2d`, multisample at the 1x
config, `multisampled_render_to_texture.readpixels`; section C of
`docs/es2-cts-failures.md`). The records are the slices under
`tools/cts/log/`; no document copies their numbers.

**State.** Met (issue #870). The three boards ran the whole tree from one
main commit with 0 Fail, and the newer runs of each board read 0 Fail. The
records are the slices `tools/cts/log/*-<board>-gles2-*`; `python3 -I
tools/cts/slices.py state --board am62p` (likewise `--board imx8mp`,
`--board pi4`) and `python3 -I tools/cts/slices.py state --set gles2
--mustpass tools/cts/gles2-mustpass.txt` print the current result of each
board. The i.MX8MP runs after 2026-11-16 were measured on the Armadillo-X2
(`--board x2`). The NotSupported cases are the agreed set
(`docs/es2-cts-failures.md`). The AM62P runs its `multisample.*` cases on
the 4x image, whose latest run is in its slice.

## 2. Benchmarks on the three boards

**Criterion.** On each board, booted from its own storage with no host:
glmark2-es2 at 800x600 runs all 33 scenes with no failed scene, no GL error
and no scene that runs out of GPU memory, every scene's picture has been
checked, and a frame rate is recorded for each scene. The criterion is met by
glmark2 slices under `tools/cts/log/`, one per board, all from one main commit
and under those conditions; records are the slices under `tools/cts/log/`;
`python3 -I tools/cts/slices.py state --board <b>` prints each board's state.
No document copies a score.
The demos (the Slint sample, `examples/slint/`) are kept working
on every board, but they are not tests or benchmarks: no criterion of this
roadmap is measured with them.

**State.** glmark2-es2 runs all 33 scenes on every board with no failed
scene and no GL error. The scores and the frame time of each scene are in
the runs' records, the slices `tools/cts/log/*-<board>-glmark2-*`
(`python3 -I tools/cts/slices.py state --set glmark2`, or `--board
am62p`, `--board imx8mp` (measured on the Armadillo-X2 since 2026-11-16),
`--board pi4`). A picture value is recorded for every scene on every board
(`tools/cts/glmark2-pictures.txt`), and no scene is black.

Left for the criterion:

- Pictures by eye: the AM62P's were looked at on its panel (at `bc43ea09`;
  the animated scenes aside, they match the current run). The Pi 4's were
  looked at by eye from the image's own frame dump and all are right
  (`docs/notes/pi4-glmark2-pictures-by-eye.md`, recorded in `d1e77916`; the
  origin/main commit of each scene is in the note's table). The i.MX8MP's
  `imx8mp` column of `tools/cts/glmark2-pictures.txt` is a regression baseline;
  its by-eye verdicts are kept in `docs/notes/imx8mp-glmark2-pictures-by-eye.md`, measured on
  the Armadillo-X2 (#17), and are still coming in.
- One main commit for the three glmark2 records again, with terrain and
  refract checked (#1196). The records are slices only; no document copies
  their scores.

Slow scenes, which the criterion does not judge: on the AM62P terrain,
shadow and refract are slow, mostly GL-call time on the CPU (#1199, #1006,
#1198); the Pi 4 terrain is no longer a slow scene (#1209,
`docs/notes/pi4-slow-terrain.md`); on the i.MX8MP terrain, shadow and
refract are slow (shadow and refract: #15), and the other scenes wait for
the panel's VSYNC every frame (`docs/notes/imx8mp-frame-floor.md`). The gap
list is `docs/notes/stage2-bench-gap.md`.

## 3. Public release

**Criterion.** The repository is public and every line of
`docs/release/checklist.md` is met: a current `CHANGELOG.md`, `README.md`
Status tables equal to the latest records, `CONTRIBUTING.md` and
`SECURITY.md` that a new reader can follow, a licence and SPDX audit with no
open finding, a redaction audit of the tree and its history with no finding,
the website consistent with the status sources, this roadmap, and a green
`tools/check.sh` on the tree to publish. A first version is tagged with its
own `CHANGELOG.md` section.

**State.** Not public yet (read 2026-11-23, main `83c4a779`). On 2026-10-21
the owner decided how (issue #1606): a new public repository whose history
starts with one fresh commit of the cleaned tree, and the order of the work.
Stage 1, which this stage follows, is met. `CHANGELOG.md` has its `0.1.0`
section (dated 2026-10-27, commit `625f82ce`); no version is tagged.
`CONTRIBUTING.md`, `SECURITY.md`, `DESIGN.md`, this roadmap and the release
building guide are in the tree. A rehearsal of the snapshot commit ran on
2026-11-23 on the real commit `da11eb6b` (`docs/release/snapshot.md`,
`45d5b03e`): the tool ran twice and printed the same snapshot hash
(deterministic), the output is one root commit with no remote, nothing was
pushed, and the accidental `before` gitlink that had blocked the tool is
out of the tree (`da11eb6b`). The state of each checklist line is in
`docs/release/checklist.md`. Still open:

- The licence audit is clean (checklist line 7); `undecided` is a
  `--fail-on` class of the `tools   licence audit` row. Its rehearsal on the
  snapshot commit is in `docs/release/snapshot.md`.
- The redaction scan (line 8), `tools/release/redaction-scan.py`: the public
  run exits 3 ("private classes not run"), which is not a pass; the private
  run with a partial value set exits 0. Still open for line 8: the owner's
  private run with `YAKOGL_REDACTION_PRIVATE_FILE` (the full value set) on
  the real snapshot commit, exit 0, and the history decisions D7/D8
  (#1606 step 8).
- The website (line 9) shows board lines that say what each board is and
  point to its record, the slices under `tools/cts/log/` and `python3 -I
  tools/cts/slices.py state --board <board>`, with no figures; the website
  pull requests of plan #496 do this. `bash tools/website-check.sh` checks
  its links, metadata and pages.
- The glmark2 records from one commit (#1196): the slices of the three
  boards come from different runs. This is slice-only work; no README or
  website table copies the scores.
- The `CONTRIBUTING.md` walk (line 3) and the README walkthrough (line 6):
  met. A fresh clone of `origin/main`, README and then CONTRIBUTING followed
  as written, ends in a `tools/check.sh --quick` with nothing failed and no
  gap; the record is `docs/release/readme-walkthrough.md`.
- A green full `tools/check.sh` on the snapshot (line 12; its re-run is
  #344's): not met for the snapshot yet. An earlier full run was green, which
  holds for that commit only; the gate is re-run on the snapshot commit.
  Then the public repository and the first tag (#1606 step 8).

## 4. OpenGL ES 3.0

**Criterion.** On each of the three boards, one run of the whole dEQP-GLES3
mustpass list (42,810 cases, `tools/cts/gles3-mustpass.txt`) from one main
commit reads 0 Fail and 0 cases without a result, while the stage-1 ES 2.0
result is unchanged. A product image keeps reporting ES 2.0 by default; ES
3.0 is what an image that turns that off gets.

**State.** Host work runs ahead of the boards: transform feedback, uniform
blocks, sized internal formats, occlusion queries, `glBlitFramebuffer`,
sRGB, buffer mapping and pixel buffers are built and tested on the host for
the three GPUs, and the compiler's GLSL ES 3.00 coverage is measured over
the dEQP-GLES3 shader corpus (`docs/es3-cts-failures.md`, "Feature state").
On the boards (the slices `tools/cts/log/*-<board>-gles3-*`; `python3 -I
tools/cts/slices.py state --set gles3 --mustpass tools/cts/gles3-mustpass.txt`
prints the current result of each board, `slices.py families` the not-pass
cases by cause with `tools/cts/<board>-gles3-families.txt`):

- AM62P: the whole tree has run from one main commit, every image to its end
  with no reset and no watchdog end, the `texture.filtering.3d` images
  included (the newest slices `tools/cts/log/*-am62p-gles3-*`). The PowerVR
  samples 3D textures natively (`docs/notes/pvr-3d-native.md`). The stage
  still needs whole trees for all its boards from one main commit.
- Raspberry Pi 4: the whole tree has run, every case with a result. Most
  NotSupported cases are allowed by ES 3.0 (ASTC, float render targets,
  indexed draw buffers, sRGB R8/RG8, samples above 4, no multisample default
  framebuffer, program binaries, separate depth and stencil, multiview); the
  others are real gaps (RC8, plan #339). The Fails are open (RC8, plan #339;
  RC14, plan #368; the families of plan #428 step 2). Next: plan #428's host
  fixes, then a board rerun of the changed images on the reTerminal (CM4,
  same BCM2711 / V3D 4.2) once plan #427's runner is on main.
- i.MX8MP: the whole tree has run on the Armadillo-X2 (the same SoC and GPU),
  and every row has a record (#24). The current result (`python3 -I
  tools/cts/slices.py state --board imx8mp,x2 --set gles3`; its not-pass cases
  by cause are in `tools/cts/x2-gles3-families/`) is pieced together from
  more than one commit, so the criterion's one run from one main commit is
  still open. Next: one whole tree from one newer main commit. The recipe is
  `docs/es3/board-recipe-imx8mp.md`.

The per-cause inventory is `docs/es3-cts-failures.md`.

## 5. More boards

**Criterion.** A new board joins when it meets stages 1 and 2 as the first
three do: a GPU back end selected by one Cargo feature, a standalone boot
from its own storage (`docs/standalone-boot.md`), one whole dEQP-GLES2 tree
with 0 Fail, and the three benchmarks running, each recorded the same way.

**State.** No board has joined. A port to the FriendlyElec NanoPC-T6
(Rockchip RK3588, Arm Mali-G610) runs outside the five stages (issue #7,
`driver/docs/nanopc-t6-mali.md`). Its back end (`gpu-mali`) runs on the
board's own Linux through the panthor kernel driver. The records are the
slices `tools/cts/log/<date>-t6-<set>-<sha8>/` (`python3 -I
tools/cts/slices.py state --board t6`). The sets `gles2-tree`, `glmark2` and
`sweep` have been run from one and the same main commit. Those runs are under
the board's own Linux on an off-screen surface, so they do not meet stage 2's
"booted from its own storage with no host":

- dEQP-GLES2 (`gles2-tree`): the whole list has run, with no failing case and
  no case without a result.
- glmark2-es2 (`glmark2`): every default scene has run and its picture has
  been looked at by eye; none is wrong or unsure
  (`docs/notes/nanopc-t6-glmark2-pictures-by-eye.md`).
- `gl_test` (`sweep`, `panthor-gltest --sweep`): no case is refused, fails or
  faults; the cases that do not pass are skipped or have no case.
- Under Zephyr (by kexec from Armbian, a development result): the bring-up
  steps Z1 to Z4 and `gl_test`'s regression set have run
  (`driver/docs/nanopc-t6-mali.md`; `tools/cts/log/*-t6-gltest-*`).
- Standalone boot: U-Boot has not yet started the image by itself. It waits
  for the owner's decision on the route
  (`docs/notes/nanopc-t6-standalone-boot.md`) and for the board's console
  adapter to be repaired (issue #11874).

Raspberry Pi 5 (BCM2712 D0, V3D 7.1.10, back end feature `gpu-v3d71`;
issue #7): the bring-up under Zephyr, booted by the Pi firmware's tryboot
through `tools/board.sh pi5`. The whole dEQP-GLES2 mustpass tree has run on
the board from one `origin/main` commit, as `pi5 gles2` slices under
`tools/cts/log/` (the pattern `<date>-pi5-gles2-<sha8>-<image>`; read them
with `python3 -I tools/cts/slices.py state --board pi5`), and every not-pass
case is named by a family rule under `tools/cts/pi5-gles2-families/`, the
expected refusals being in `tools/cts/pi5-family-refusals.txt`. The tree is
the image list `tools/cts/pi5-full-tree.txt`, built by
`tools/cts/pi5-deqp-images.sh` and run by `tools/cts/board-stage.sh pi5
deqp`. glmark2 (GM) and `gl_test` (GT) have run through
`tools/cts/board-stage.sh pi5 common`, and their non-passes are named by
cause in section 7 of `docs/notes/rpi5-deqp-glmark2.md`, which this
paragraph points at rather than repeats. The probe
`tools/probes/rpi_5/rpi5_gl_scanout/` showed one V3D 7.1 frame on our own
HVS plane (design and verdict in `docs/notes/rpi5-gl-scanout.md`). The first
clear and triangle are under `tools/v3d/pi5/`. The standalone boot partition
is built from the repository (`tools/rpi5`, the Pi 5 section of
`docs/standalone-boot.md`). Item 14 of section 7 of the note (the
criterion: the whole dEQP-GLES2 tree must have 0 Fail) holds: `python3 -I tools/cts/slices.py families
--board pi5 --set gles2 --rules tools/cts/pi5-gles2-families` leaves no
not-pass case unclassified. Stage 5 is still not met for the Pi 5. What
remains: the gate row P12 M5 (the Pi 5 gate rows are in
`docs/notes/rpi5-gate-rows.md`; M5 waits on plan #384's V3D 7.1 tests, issue
#25445), a standalone boot from the board's own storage to a booted image
(needs an attended session and a spare FAT partition; its state and next step
are in `docs/standalone-boot.md`), and the glmark2 scenes that do not pass
yet (fixes belong to plan #384).

STM32MP257F-DK (STM32MP257F, 2x Cortex-A35, Vivante GCNANOULTRA31_VIP2;
issues #7 and #1281): the bring-up under Zephyr, our image started by the
board's own U-Boot off the microSD as a one-shot through
`tools/board-stm32mp2.sh`. The return trial, the GPU power and identity,
`gc_fence`, `gc_clear`, `gc_triangle` and `gl_test` case 1 have run on the
board; their records and what each printed are in
`docs/notes/stm32mp257f-dk-bringup.md` ("Board verdicts"). The later
steps have their own notes and records: P9 (`gl_test` and dEQP-GLES2, the
slices `tools/cts/log/2026-11-mp2-*-p9/`, `docs/notes/stm32mp257f-dk-p9.md`),
P10 (`docs/notes/stm32mp257f-dk-p10.md`) and glmark2
(`docs/notes/stm32mp257f-dk-glmark2.md`). What holds now: its GPU back end is
the Vivante one, selected by the one Cargo feature `vivante-st` (pinned by
`tests/vivante_st_profile.rs`); a standalone boot from the board's own microSD
has run in its counted form, our image starting for a set number of boots
through ST's unchanged `bootcmd` and the board then returning to OpenSTLinux by
itself (`tools/cts/log/*-mp2-standalone-*`; design
`docs/notes/stm32mp257f-dk-standalone.md`, commands in the STM32MP257F-DK
section of `docs/standalone-boot.md`); glmark2-es2 has run the whole scene list
at 800x600 from that standalone boot, each scene's picture looked at on the HDMI
output (`tools/cts/log/*-mp2-glmark2-*`;
`docs/notes/stm32mp257f-dk-glmark2.md`); and whole dEQP-GLES2 trees are
recorded, the latest with the present default lane-z lowerings
(`tools/cts/log/*-mp2-gles2-*`; `docs/notes/stm32mp257f-dk-lane-z.md` 6.14).
What is open: the standalone default `forever`, the product form, which needs a
person at the board and has not been run; and the formal claim under stage 5.
The slices are the record:
`python3 -I tools/cts/slices.py state --board mp2` prints the current results.

NXP i.MX 8M Nano EVK (8MNANOD4-EVK, `imx8mn`; i.MX8MNano Quad, 4x
Cortex-A53, 2 GiB DDR4, Vivante GC7000UL revision 0x6203 customer 0x4 as read
on the board; issue #7): what the board is and how it was read are in
`docs/notes/pre-study-imx8mn-evk.md`, its differences from the i.MX 8M Plus
in `docs/notes/imx8mn-soc-vs-imx8mp.md`. Its GPU back end is the existing
Vivante one, selected by the one Cargo feature `vivante-imx8mn` (profile
`GC7000UL_IMX8MN`, pinned by `tests/vivante_imx8mn_profile.rs`). The
hardware differs from the i.MX8MP's GC7000UL in the ids and four feature bits
the back end does not read; each difference and its evidence are in
`docs/notes/imx8mn-gc-differences.md`, which also records the lane and line
behaviours as measured on the board. The runner is
`tools/board.sh imx8mn` (serial console only; `tools/board/imx8mn.sh`), the
standalone boot is the i.MX 8M Nano section of `docs/standalone-boot.md`,
and the display path is in `docs/notes/imx8mn-display-path.md`. Since
2026-12-28 the first U-Boot that the board's SPL loads starts another image,
a Zephyr program, when no key is sent
(`tools/cts/log/2026-12-28-imx8mn-display-b5b51ed7/`). The board's added
target, which is the owner's: the final product's picture is 800x800 on
Waveshare's round 3.4-inch HDMI panel, through the board's one MIPI-DSI to
ADV7535 HDMI output. The criterion above stays as it is for this board; the
800x800 picture is added to it. What holds now: the board's facts are recorded and the farm's
access is complete from the farm; the GPU back end is selected by one Cargo
feature; a standalone boot from the board's own eMMC has drawn with the GPU:
U-Boot's boot scan took `/boot.scr`, which started our image, and the image
powered the GPU, drew the 800x800 offscreen picture of `gl_test`, read it back
and passed the comparison with its reference
(`tools/cts/log/2027-01-02-imx8mn-standalone-1a2199fc/`). On today's boot
chain that start needs a typed command: `run linux_bootcmd` at the full
U-Boot's prompt, which that run reached with keys sent after a power cycle;
with nothing typed, the board starts the Jog Display, the other image above,
and does not reach `/boot.scr` (`docs/standalone-boot.md`). Our image
powers the GPU, and the comparison of the 800x800 offscreen
read-back in `gl_test` with its reference is recorded
(`tools/cts/log/2026-12-26-imx8mn-gltest-6fcd71dc/`); from a cold start the board sends the mode of
the Waveshare panel's own EDID, 800x800, and the panel shows our picture,
drawn by the CPU in this slice, seen by the farm's camera and not compared
pixel by pixel (`tools/cts/log/2026-12-29-imx8mn-display-06f8cfba/`); a picture
drawn by the GPU, the cluster of `examples/slint`, is shown there too through
`board_show()`, in the panel's own mode from cold starts: by eye on the camera
it is upright, not mirrored, moving, whole inside the round panel, with red and
blue not swapped and no torn picture seen, while small text and exact colours
were not judged and it is not compared pixel by pixel
(`tools/cts/log/2027-01-01-imx8mn-display-bbe9c628-gpu/`); whole dEQP-GLES2
trees are recorded (`python3 -I tools/cts/slices.py state --board imx8mn --set
gles2` prints the newest result), and the newest, run with the vertex-window
words of NXP's driver, has no Fail
(`tools/cts/log/2027-01-02-imx8mn-gles2-34313e2d/`); the family rules in
`tools/cts/imx8mn-gles2-families/` name the not-pass cases. The glmark2-es2
scene list has run on the board at 800x600 without a failed scene
(`tools/cts/log/2027-01-02-imx8mn-glmark2-2b648f9d/`), the image read from the
board's own eMMC and started at U-Boot's prompt. The GPU hang that glmark2's
`[loop]` scenes had on this board (issue #36745) ended with those
vertex-window words, now the default on this GPU
(`docs/notes/gc-vs-output-unk008a0.md`). Every scene's picture was looked at
by eye and judged right before the words became the default
(`tools/cts/log/2026-12-31-imx8mn-glmark2-b4639cc2-pictures/`). With the words,
the image's read-back lines were compared with the `imx8mn` column of
`tools/cts/glmark2-pictures.txt`, which holds the lines of earlier pictures
judged right, and the animated scenes that disagreed were looked at again
(`tools/cts/log/2027-01-02-imx8mn-glmark2-2b648f9d-framedump/`). What is open:
a glmark2 run from the eMMC with no command typed, which has no slice; and
the NanoKVM region compare of the 800x800 picture inside 1920x1080, which has no result yet: the board's HDMI output was last recorded
on the Waveshare panel, not on the NanoKVM, and no run forced to 1920x1080 has a slice
(`docs/notes/imx8mn-display-800x800.md`). Its
findings so far (the panel's timing, the path's mode limits, what the HDMI
path accepted on the board) are there, the GPU facts in
`docs/notes/pre-study-imx8mn-evk.md` and `docs/notes/imx8mn-gc-differences.md`.
The slices are the record, not this text: `python3 -I tools/cts/slices.py
state --board imx8mn`. Stage 5 is not claimed for this board until its
standalone boot, one whole dEQP-GLES2 tree with 0 Fail, glmark2-es2 as stage
2's criterion asks and the 800x800 picture each have their slice.

The other candidate boards (#321, #327, #332, #336, #341) are issues only;
the tree holds no board record for them.
