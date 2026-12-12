<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: the lane-z f20-immediate cause is refuted; the fault is per boot

The STM32MP257F-DK (Vivante GCNANOULTRA31_VIP2) fails dEQP-GLES2 and five
gl_test cases that the i.MX8MP passes. P9 proposed that an f20 float immediate
is read wrong in lane z; the fix for that (a constant-file placement) landed
and a board A/B run shows it changes nothing: the excess is the same under
every literal placement and differs from one boot to the next. This note
records the hypothesis, the evidence against it, a correction to P9's reading
of gl_test case 6, and what still fails, with one issue draft per cause. It
holds causes and evidence only; the run records are the slice directories.

## 1. The hypothesis and what landed for it

`stm32mp257f-dk-p9.md` ("Cause of the DK-only failures") proposed: an f20
immediate in an instruction source (`build::Src::imm_f32`) is read with bits
8-10 set in lane z by about half the threads (0.5 reads 0.9375, 1.0 reads
1.875, 8.0 reads 15.0), which reproduces gl_test case 189 to the byte. In
response (plan #375):

- `ChipProfile::reads_lane_z_literals` (`src/vivante/profile.rs`): true on the
  i.MX8MP row, false on the ST row; when false the compiler puts a float
  literal in the constant file (`const_file_src`) instead of an immediate.
  The i.MX8MP's compile is byte-equal to before (lane-z-gate).
- the test knob `vivante::knobs_lane_z` (`gc_debug_set_lane_z_literals`, modes
  0 profile, 1 immediates, 2 constant file, 3 constant file plus the wide-mask
  integer immediates; lane-z-knob and lane-z-int-knob), so that one DK image
  runs the same case under each placement (CONFIG_GL_TEST_MP2_LANE_Z_AB).

The gate stays: it is correct for the hypothesis as stated and costs one
constant-file dword per distinct literal (section 4). It is no longer
expected to fix anything.

## 2. Refutation

Board session `board-confirm` (the DK, images built from origin/main
`1258e7c7`, judged on the serial console). Records, under the gitignored
`records/stm32mp257f-dk/`:

| record | what ran |
| --- | --- |
| `20261211-1402-gltest_lanez5-1258e7c7` | gl_test 6, 11, 47, 182, 189 on the fix |
| `20261211-1409-gltest_lanez_ab-` | case 189, A/B of the three literal arms |
| `20261211-1411-gltest_set-` | the gl_test set |
| `20261211-1423-deqp_binop-` | dEQP binop shards |
| `20261211-1427-deqp_operator_rest-` | dEQP operator shards |
| `20261211-1431-deqp_filtering2d-` | `texture.filtering.2d` |
| `20261211-1434-deqp_conv_wide-` | dEQP conversion shards, wide masks |
| `20261211-1436-gltest_lanez_ab2-` | second A/B boot |

The redacted slices are the directories `tools/cts/log/*-mp2-*` and
`tools/cts/log/*-stm32mp257f-dk-*` that `dk-lane-z-slice` added for these
records (the consoles are external, judged; a full Linux boot tail is in some
of them). Read each slice's own README for its name; this note quotes none of
its counts.

**Within a boot, the literal arm does not matter.** With the lane-z A/B image,
the three arms (profile, immediate, constant file) of case 189 gave identical
pixels in every boot.

**Between boots, the excess differs.** gl_test 189, blue channel (byte order
`0xAABBGGRR`):

| check | want | boot level L (low) | boot level H (high) |
| --- | --- | --- | --- |
| 2 (`M * vec3(0.5)`) | `0xff303050` blue 0x30 | `0xff3f3050` blue 0x3f | `0xff5a3050` blue 0x5a |
| 3 (`(u_b*1.0)*u_q*8.0`) | `0xff402040` blue 0x40 | `0xff542040` blue 0x54 | `0xff782040` blue 0x78 |
| 1 | pass | pass | pass |

The blue excess is a ratio of the wanted value: 0x3f/0x30 = 0x54/0x40 =
1.3125 on L boots, 0x5a/0x30 = 0x78/0x40 = 1.875 on H boots. P9's ratio 1.875
is the H level; the L level is a second one. Red, green and alpha are right.
Check 1 of 189 passes on every boot. Cases 6 and 11 pass only on L boots. A
separate per-boot excess in alpha shows in cases 47, 141 and 182 (the
state-B alpha excess P9 saw in 47 and 182; it too depends on the boot).

What follows: the fault is not a property of the instruction encoding of a
literal. A constant-file operand, an immediate and a product of uniforms all
come back with extra bits in the lane-z f20 field, scaled by a level that is
fixed within a boot. The compile is not the cause: the DK's compile of dEQP's
TextureRenderer fragment shader is byte-identical to the i.MX8MP's and has
no literal (`tests/vivante_st_texture_renderer.rs`), and still every colour
`texture.*` case that goes through the `u_colorScale` product fails (A8
passes because its blue is 0; groups that only `texld` pass). The integer
A/B (mode 3) shows no signal either.

The boot-state study's reading: lane-z results (constants and products) come
back with `| 0x700` (H) or about `| 0x280` (L) in their f20 bits. Its four
hypotheses, ranked:

- H1: an operating point left by OP-TEE or the SCP (SCMI performance level
  and voltage) that differs between boots;
- H2: the real GPU clock differs from the level that is read;
- H3: GPU-internal state a warm reset does not clear;
- H4: leftover shader-core SRAM content.

`tools/probes/stm32mp257f_dk/mp2_bootstate` reads all four in one boot
(SCMI power/performance/voltage/clock state before the GPU power-on, the
register window after RCC release, `yd_gc_reset` and `yd_gc_hw_init`, a real
clock count, and a bare-against-scaled texel pair as a direct level reading).
Its board session is `bootstate-session`; an in-boot level sweep needs a GPU
re-init entry (`bootstate-sweep`).

## 3. A correction to P9 on gl_test case 6

P9 reads case 6's fragment shader as a folded multiply. The study of
`study-alpha` shows it has a lane-z immediate in src2: the instruction is
`mov t3.__zw ... 1.0:f20`. So case 6 is exposed to the immediate in the way
189 is, not through a folded constant; with the constant-file gate the same
`mov` reads the constant file, and the case still follows the boot level
(passes on L boots only). P9 is not edited.

## 4. Cost of the gate

The constant-file placement spends one constant-file dword per distinct float
literal of a program, where the i.MX8MP row spends none. Shaders of the
corpus that got a few more dwords still link: the sweep-a and sweep-b
sessions (records `20261211-1753-deqp-sweep-b-cff840fa/` and sweep-a's record
beside it, slices as above) report no new link refusal and no refused draw
that is not in P9's list. If a slice shows a `refused` line, that is a
regression of the gate, not of the boot level.

## 4a. Per-boot state

Source: the `bootstate-session` handoff (the DK, `mp2_bootstate` over at
least six boots, image base `686abdc82` plus a one-line local diagnostic
patch, reverted and not committed). **Gap in this note:** the handoff the
author of this section had states findings in words only. It carries no
per-boot rows (boot kind, reset reason, level read, real clock, lane-z
level, alpha) and no record directory names, and the records are host-only
under `records/stm32mp257f-dk/` (gitignored). The table below is the shape
to fill from the session record's own console logs with
`tools/cts/mp2-bootstate-table.py` (`bootstate-table`); no row is invented
here. Read the session record's directory name from the host, and name it in
this section, before closing issue 5.1.

| boot | kind | reset reason | level read | real clock | lane-z level | alpha |
| --- | --- | --- | --- | --- | --- | --- |
| (fill from the session record) | | | | | | |

What the handoff does say:

- **Boot kinds.** Only SYSRST warm boots were available. The power-cycled
  class needs `stlink-nrst`, which only the machine `nuc` can reach, so no
  NRST boot ran. Boots with galcore unloaded stand in as a third variant for
  the missing cold boots; they are not the same thing.
- **Image.** The exact origin/main image crashes before any level reading
  because the probe reads the register window `0x200..0x7fc` blind. The
  session ran a one-line local patch. Until that probe defect is fixed (issue
  5.6 below) the session cannot be run from an origin/main build.
- **Reading the level.** Use the frame counts of the probe (`texel-scaled
  ... frame exact/low/high`, `half`, `mods`). The `texel pair` line reads only
  the unaffected centre pixel and says nothing about the level.
- **Independent check.** glmark2 `conditionals` fs0 vs0 reads the level from
  a picture: z/w 0.602 becomes 1.128 with holes on an H boot and 0.790 without
  holes on an L boot (see `stm32mp257f-dk-glmark2.md`). Both glmark2 DK boots
  seen were H. A glmark2 run is a separate boot from the probe's, so it
  cannot be compared with the probe's level of the same boot.
- **Hypotheses.** From the handoff alone no row of H1-H4 is shown supported
  or refuted: the deciding test is whether the gain changes between GPU
  power-ons within one boot (`bootstate-sweep`). If it does, H1/H2 (operating
  point, real clock) move into the lead because a re-init re-reads them; if
  it does not, H3/H4 (state a power-on keeps) are left.

## 5. Remaining failures

Every draft below is one cause. None is a pass/fail table: the numbers are in
the slices. The sweep comparison with P9 (`tools/cts/mp2-p9-diff.py`) is
dominated by each boot's level (both sweep-b boot probes were L, so no H
boot was swept by it); until the level is read per shard, new and fixed
cannot be attributed to a cause.

### 5.1 Per-boot lane-z excess (blue)

**Title:** `DK (GC8000): lane-z results carry a per-boot excess (x1.3125 or x1.875 of blue), independent of literal placement`

**Body:** On the STM32MP257F-DK, gl_test case 189 checks 2 and 3 read blue
`0x3f`/`0x54` on some boots and `0x5a`/`0x78` on others (want `0x30`/`0x40`):
x1.3125 or x1.875. Check 1 passes on every boot; cases 6 and 11 pass only on
the low boots. The three literal arms (profile, immediate, constant file) of
the lane-z knob give the same pixels within a boot, so the f20-immediate
hypothesis of `stm32mp257f-dk-p9.md` is refuted; records
`20261211-1402-gltest_lanez5-1258e7c7`, `-1409-gltest_lanez_ab-`,
`-1436-gltest_lanez_ab2-`. The TextureRenderer shader compiles
byte-identically to the i.MX8MP's, so the compile is not the cause.
Hypotheses (boot-state study): H1 operating point left by OP-TEE/SCP, H2 real
clock differs from the level read, H3 GPU state a warm reset keeps, H4
shader-core SRAM left over. Next: `mp2_bootstate` over at least six boots,
power-cycled and warm (`bootstate-session`); then an in-boot level sweep
(`bootstate-sweep`). Do not remove the constant-file gate before the cause is
known.

Update from `bootstate-session`: the probe's own `texel pair` line is not a
level reading; use the frame counts. The session ran on warm SYSRST boots
only (see section 4a).

### 5.2 Per-boot alpha excess

**Title:** `DK (GC8000): gl_test 47, 141 and 182 read an alpha excess that changes between boots`

**Body:** The state-B alpha of gl_test 47 and 182 and the alpha of 141 come
back above the wanted value on some boots (record
`20261211-1402-gltest_lanez5-1258e7c7` against the other boots of
`-1409-`/`-1436-`). The excess moves with the boot like the blue excess of
189 does. Not shown to share a cause with 5.1: alpha is lane w, and a
lane-z mechanism does not explain it unless the level scales all lanes.
Read alpha with `mp2_bootstate`'s texel pair to decide.

### 5.3 texture.filtering.2d

**Title:** `DK (GC8000): every dEQP-GLES2 texture.filtering.2d case with a colour scale fails`

**Body:** The TextureRenderer shader (texld, mul by `u_colorScale`, add
`u_colorBias`) has the same code words on the DK as on the i.MX8MP and no
literal (`tests/vivante_st_texture_renderer.rs`), so the failure is not the
compile. A8 passes because its blue is 0, and groups that sample bare
(texld alone) pass, so the fault is the product with `u_colorScale.z`, which
is lane z. Records `20261211-1431-deqp_filtering2d-`. Probably 5.1; the
bare-against-scaled texel pair of `mp2_bootstate` reads the level directly.
`texture.size`, `.mipmap`, `.format`, `.wrap` and `fbo.render.color.mix_*`
fail the same way.

### 5.4 Operator Pass-to-Fail churn: div vec3/vec4

**Title:** `DK (GC8000): dEQP operator div vec3/vec4 cases that passed in P9 fail`

**Body:** A group of `shaders.operator` division cases passed in P9 and fail
after the constant-file gate. The `div-gate-study` item asks whether the gate
changes their code; until its result is read this is open: either the gate
moves a literal in the divide sequence into the constant file (a compile
difference, fixable on the host, and the gate may need to leave the divide
literal in place) or the case reads the per-boot level (5.1) and flipped with
the boot. Compare the compiled words of the case under knob modes 1 and 2 on
the host, then run it on both boot levels.

### 5.5 Other shard clusters from the sweep

**Title:** `DK (GC8000): dEQP-GLES2 shader clusters (shards 75, 82, 85, 96) and texture shards 119-121 fail with the boot level unrecorded`

**Body:** The cleanest check is a boot-level probe between shards (a
gl_test case 189 run or `mp2_bootstate`) so each shard carries the level it
ran at; sweep-b's cause-hunting list is shards 119-121 and the shader
clusters 75, 82, 85 and 96. Integer immediates (`imm_s20`, `imm_u20`) show
no signal (mode 3), so they are not a candidate until 5.1 is understood.

### 5.6 mp2_bootstate reads the register window blind

**Title:** `mp2_bootstate (DK): the probe reads 0x200..0x7fc of the GPU window blind and crashes the exact origin/main image`

**Body:** `tools/probes/stm32mp257f_dk/mp2_bootstate` reads the GPU register
window offsets `0x200..0x7fc` without checking they are mapped or
readable, and the image built from origin/main crashes before any level
reading. `bootstate-session` ran a one-line local patch instead. Fix the
read (skip or guard that range), then rerun the session from an origin/main
build including NRST boots (`stlink-nrst` is reachable only from `nuc`).

## 6. Stale wording

Searched `docs/`, `README.md` and `ROADMAP.md` for "pending Q11": no file
this item touches holds it, and no other file says it either. The note
`docs/notes/pre-study-stm32mp257f-dk.md` still describes the ST row's line
width range and the `state.rs` clamp as "a follow-up, not this row" (its Q11
row); that is `q11-linewidth`'s to reword, and was left alone here.

## 7. Evidence in the tree

- `tools/cts/log/*-mp2-*`, `tools/cts/log/*-stm32mp257f-dk-*`: the
  `dk-lane-z-slice` slices (gl_test, targeted shards, sweep halves).
- `tests/vivante_st_texture_renderer.rs`, `tests/vivante_st_int_literals.rs`,
  `tests/vivante_st_profile.rs`, `tests/vivante_lane_z_knob.rs`: what the host
  pins for the gate and the knob.
- `tools/probes/stm32mp257f_dk/mp2_bootstate`: the boot-state probe.
