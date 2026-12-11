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
`docs/es2-cts-failures.md`). The `README.md` dEQP-GLES2 table shows those
numbers for every board, with the commit and the record they come from.

**State.** Met (issue #870). The three boards ran the whole tree from one
main commit, `e9901869a` (2026-10-15/16), with 0 Fail, and the newer runs
of each board read 0 Fail. Those runs and their counts are listed in
`tools/cts/RESULTS.md` at 275bb1519 ("ES 2.0"), which names their records;
`python3 -I tools/cts/slices.py state --set gles2 --mustpass
tools/cts/gles2-mustpass.txt` prints the runs that are slices. The
NotSupported cases are the agreed set (`docs/es2-cts-failures.md`). The
AM62P runs its `multisample.*` cases on the 4x image, which was not run
again after `e9901869a`.

## 2. Benchmarks on the three boards

**Criterion.** On each board, booted from its own storage with no host:
glmark2-es2 at 800x600 runs all 33 scenes with no failed scene, no GL error
and no scene that runs out of GPU memory, every scene's picture has been
checked, and a frame rate is recorded for each scene. The `README.md` glmark2
table holds one score per board from one main commit under those conditions.
The demos (the Slint sample, `examples/slint/`) are kept working
on every board, but they are not tests or benchmarks: no criterion of this
roadmap is measured with them.

**State.** glmark2-es2 runs all 33 scenes on every board with no failed
scene and no GL error (`tools/cts/RESULTS.md` at 275bb1519, "Common set").
The scores and the frame time of each scene are in the runs' records
(`python3 -I tools/cts/slices.py state --set glmark2` for the runs that are
slices). A picture value is recorded for every scene on every board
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
- One main commit for the three scores again, with terrain and refract
  checked (#1196).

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

- The licence audit is clean with 0 findings (checklist line 7), and
  `undecided` is now a `--fail-on` class of the `tools   licence audit`
  row of `tools/check.sh`; the rehearsal's audit on the snapshot of
  `da11eb6b` exits 0 with it: 15250 files, 5867 with an SPDX line, 7830
  allowlisted, 0 in every fail-on class, findings 0
  (`docs/release/snapshot.md`, 2026-11-23).
- The redaction scan (line 8), `tools/release/redaction-scan.py`, was
  re-run on 2026-11-23 at `937161af5beb` (`eb83cbd5`), 15086 files.
  The public run exits 3 with "0 H/M finding(s), 3 class(es) not run, 115
  informational, 145 look-alike(s) dropped: NOT COMPLETE (private classes
  not run)" — exit 3 is not a pass; the scan's self-test prints
  "self-test passed" and `tests/redaction_scan.rs` passes 4. The private
  run, with a partial value set held in one process's memory only (never
  in a file, a log or a commit), exits 0 with 0 H/M findings: clean.
  Nothing needed rewording: the `lab-host` findings of the earlier private
  runs are gone from the tree (the X2 slow-scene notes no longer name the
  lab's machines, `49f3a112`). The rehearsal's scan on the snapshot commit
  of `da11eb6b` reads the same — public exit 3 with 0 H/M findings,
  private exit 0 with a partial set; a broader private set holding the
  public product and tool names read exit 1 with 165 H/M, all of them
  those public names, and whether any of them must leave the tree is the
  owner's call. Still open for line 8: the owner's run with
  `YAKOGL_REDACTION_PRIVATE_FILE` (the full value set) on the real
  snapshot commit, exit 0, and the history decisions D7/D8 (#1606 step 8).
- The website (line 9): `bash tools/website-check.sh` exits 0 at this tip:
  "website-check: ok (5 pages, 168 links and sources, 19 figures)".
  `website/data.js` is checked against `026bf85d` (2026-11-25, `1b1fdd44`):
  its dEQP tables and the Mali and Pi 5 lines, and the NanoPC-T6 status
  line of `status.html`, follow `tools/cts/RESULTS.md` (at 275bb1519),
  which the check verifies against at each figure's record commit. The glmark2 figures wait for #1196.
- The README glmark2 table from one commit (#1196): it still mixes the
  2026-10-20 run with the AM62P's `86d0b482` (2026-10-28).
- The `CONTRIBUTING.md` walk (line 3) and the README walkthrough (line 6):
  met. A fresh clone of `origin/main`, README and then CONTRIBUTING followed
  as written, ends in a `tools/check.sh --quick` with nothing failed and no
  gap; the record is `docs/release/readme-walkthrough.md`.
- A green full `tools/check.sh` on the snapshot (line 12; its re-run is
  #344's): line 12 was met at `c66bea9f` (2026-11-11, full gate 222 ok, 0
  failed, 0 gap(s), recorded in `4946e879`), which holds for that commit
  only. The nightly `rust_eh_personality` link failure is fixed
  (`fce3e6aa`, `2e949ed5`). Since `760aad3d` (2026-11-14, `cde1db8d`) the
  line is partial: the full run failed 9 rows on `tests/redaction_scan.rs`
  (fixture values of `tools/mp2_uboot_record_check.py`, fixed in
  `31608f8e`) and was cut by a full disk, so the gate is re-run on the
  snapshot.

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

- AM62P: the whole tree has run, row by row over several builds. Images of
  `texture.filtering.3d` hang the GPU (#1285).
- Raspberry Pi 4: the whole tree has run, every case with a result. Most
  NotSupported cases are allowed by ES 3.0 (ASTC, float render targets,
  indexed draw buffers, sRGB R8/RG8, samples above 4, no multisample default
  framebuffer, program binaries, separate depth and stencil, multiview); the
  others are real gaps (RC8, plan #339). The Fails are open (RC8, plan #339;
  RC14, plan #368; the families of plan #428 step 2). Next: plan #428's host
  fixes, then a board rerun of the changed images on the reTerminal (CM4,
  same BCM2711 / V3D 4.2) once plan #427's runner is on main.
- i.MX8MP: the campaign at `9bc82915` has run part of the tree, on the
  Verdin and the Armadillo-X2 (#24); its records name only the failing
  cases (`listed=notpass`). The recipe is `docs/es3/board-recipe-imx8mp.md`.

The per-cause inventory is `docs/es3-cts-failures.md`.

## 5. More boards

**Criterion.** A new board joins when it meets stages 1 and 2 as the first
three do: a GPU back end selected by one Cargo feature, a standalone boot
from its own storage (`docs/standalone-boot.md`), one whole dEQP-GLES2 tree
with 0 Fail, and the three benchmarks running, each recorded the same way.

**State.** No board has joined. A port to the FriendlyElec NanoPC-T6
(Rockchip RK3588, Arm Mali-G610) runs outside the five stages (issue #7,
`driver/docs/nanopc-t6-mali.md`). Its back end (`gpu-mali`) runs on the
board's own Linux through the panthor kernel driver. Its results are the
slices `tools/cts/log/*-t6-*` (`python3 -I tools/cts/slices.py state
--board t6`):

- dEQP-GLES2: the whole list has run; it does not yet read 0 Fail, and most
  of its non-Pass cases are refusals of the online compiler (issue #11251,
  `docs/es2-cts-failures.md` section M). Stage 5 needs 0 Fail.
- `gl_test` (`panthor-gltest --sweep`) and glmark2-es2 run; glmark2 has no
  score yet, most scenes being refused at `glCompileShader` (#33).
- Under Zephyr (by kexec from Armbian, a development result; U-Boot
  starting the image has not run): the bring-up steps Z1 to Z4 and
  `gl_test`'s regression set have run.

Raspberry Pi 5 (BCM2712 D0, V3D 7.1.10; issue #7): the bring-up under
Zephyr, booted by the Pi firmware's tryboot through `tools/board.sh pi5`
(`tools/cts/RESULTS.md` at 275bb1519, "V3D 7.1: Raspberry Pi 5 on Zephyr").
The start state, the V3D identity and the first clear (M1 to M4) have run on
the board (`tools/v3d/pi5/`). The first triangle (M5), `gl_test`,
dEQP-GLES2, the display and the benchmarks have not run on the board.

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
(`docs/notes/stm32mp257f-dk-glmark2.md`).

The other candidate boards (#321, #327, #332, #336, #341) are issues only;
the tree holds no board record for them.
