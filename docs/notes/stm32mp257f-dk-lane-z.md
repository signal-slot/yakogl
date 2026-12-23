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

Those eight records have no slice directory of their own: no slice in
`tools/cts/log/` was added for them. The confirming runs on later origin/main
images are the slices named in section 9. Read each slice's own README for its
name; this note quotes none of its counts.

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
Its board session is `bootstate-session` (section 5); an in-boot level sweep
needs a GPU re-init entry (`bootstate-sweep`).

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

## 5. Per-boot state

Board session `bootstate-session` (2026-12-12): the DK booted
`mp2_bootstate` over and over through `tools/board-stm32mp2.sh run` in the
console-file mode, with verdicts read from the serial console. Records, under
the gitignored `records/stm32mp257f-dk/` (host-local, not committed, no slice
in the tree):

| record | what it holds |
| --- | --- |
| `20261212-0810-bootstate-686abdc8-1` | boot 1: the probe built from origin/main as it stands, aborting at GPU+0x200 |
| `20261212-0810-bootstate-686abdc8-2` .. `-10` | boots 2-10: the probe with its register window cut to 0x000..0x1fc (one line of `bootstate_mp2.c`, `WINDOW_WORDS (0x800u / 4u)` to `(0x200u / 4u)`, a diagnostic build that was not committed) |
| `20261212-0810-bootstate-686abdc8-session` | the whole console, the runner's outputs, the one-line patch, the images' hashes, the register diff, and `uartfeed.py`, the console feeder |

Columns: the boot kind; the reset reason that TF-A prints
(`NOTICE:  Reset reason: ...`); the level read, which is the SCMI performance
level of the GPU domain that the probe found and set; the real clock, which is
the probe's count of the GPU clock; the lane-z level from the scaled texel
frame (`texel-scaled ... frame`, `half`, `mods`: blue 0xa8 is low, x1.3125,
and 0xf0 is high, x1.875); alpha; and GPU register 0x00c, the only register in
0x000..0x1fc that differs between boots (0x078 and 0x07c are counters).

| boot | boot kind | reset reason | level read | real clock (MHz) | lane-z level | alpha | reg 0x00c |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | warm (Linux `reboot`), origin/main image | SYSRST, warm | not reached | not reached | not reached | not reached | not reached |
| 2 | warm | SYSRST, warm | 800 MHz found and set | 1599.548 | high | not read | 0xdd |
| 3 | warm | SYSRST, warm | 800 MHz found and set | 1599.541 | low | not read | 0xa5 |
| 4 | warm | SYSRST, warm | 800 MHz found and set | 1599.604 | low | not read | 0xf5 |
| 5 | warm, galcore unloaded first | SYSRST, warm | 800 MHz found and set | 1599.846 | high | not read | 0xad |
| 6 | warm | SYSRST, warm | 800 MHz found and set | 1600.127 | high | not read | 0xad |
| 7 | warm | SYSRST, warm | 800 MHz found and set | 1599.506 | high | not read | 0xd5 |
| 8 | warm | SYSRST, warm | 800 MHz found and set | 1600.134 | high | not read | 0xa1 |
| 9 | warm, galcore unloaded first | SYSRST, warm | 800 MHz found and set | 1600.131 | low | not read | 0xa5 |
| 10 | warm, galcore unloaded first | SYSRST, warm | 800 MHz found and set | 1600.120 | high | not read | 0xad |

Notes on the table:

- "galcore unloaded first": before the reboot the session stopped
  `weston-graphical-session` and unloaded `galcore`, so Linux's GPU power
  domain was off. It stands in for the cold boots the session could not do.
- No boot was power-cycled or NRST-reset. The reset tool (`stlink-nrst`)
  runs only on the machine the ST-LINK is plugged into, and the task machine
  that held the lease could not reach it (6.6).
- The verdict line of each completed boot has the form `bootstate: verdict
  level=<high|low> found=800000000 set=800000000 clk=<MHz> vgpu=n/a
  pd_before=off regs=<hash>`. The firmware names no GPU voltage domain
  (`vgpu=n/a`), and the GPU domain was off before the probe's power-on on
  every boot (`pd_before=off`). Every SCMI line and every `gc_power` and
  `gc diag` line is byte-identical across boots 2-10.
- Alpha was not read: the probe classifies blue only, and no frame showed a
  value outside the exact, low and high classes. The alpha excess (6.2) is
  still unmeasured per boot.
- The `texel pair` line does not read the level. It reads only the centre
  pixel (32,32), which lies in the unaffected half, and it was exact on every
  boot. The level comes from the scaled frame. The bare frame was exact on
  every boot.
- Low and high boots fault on the same pixels: one fixed half, chosen by
  column pair (even pairs mostly exact, odd pairs mostly faulty, the same in
  every row). Only the size of the error changes.
- glmark2's `conditionals` reading and terrain frame time were not taken. A
  runner run is its own boot, so a glmark2 run cannot share a boot with a
  probe run.

What the readings say about the four hypotheses of section 2:

- **H1 (an operating point left by OP-TEE or the SCP): refuted.** The
  firmware state is the same on high and low boots: the performance level
  found and set, the clocks, the power-domain state.
- **H2 (the real clock differs from the level read): refuted.** The counted
  clock is the same within a few hundredths of a percent on every boot and
  does not follow the level.
- **H3 (GPU state a warm reset keeps): not supported for 0x000..0x1fc.**
  0x00c is the only register that differs, and it does not separate the
  levels (0xa5 shows on low boots 3 and 9, 0xad on high boots 5, 6 and 10).
  It holds the same value at all three read points, so the GPU's soft reset
  does not clear it. 0x200..0x7fc are unread because of the abort (6.5), and
  without cold boots a state that survives only a warm reset cannot be told
  apart (6.6).
- **H4 (leftover shader-core SRAM): not supported.** The GPU domain was off
  before every power-on. Unloading galcore before the reboot gave high and
  low boots alike. The fault sits on fixed pixels and only its gain changes.

The cause the readings point to: each GPU power-on lands in one of two gains,
x1.3125 or x1.875, which apply to one fixed half of the pixels, most likely
one of the two shader cores. Nothing that the firmware exposes, and nothing in
registers 0x000..0x1fc, predicts which gain a boot gets. galcore renders
correctly on the same chip, so the leading suspect is GPU state set at
power-on that yakogl's init does not program (per-core or shader-core
configuration). The deciding test is `bootstate-sweep`: power the GPU down
and up several times within one boot and read the level each time. If the
level changes within a boot, the cause is power-on state that yakogl's init
leaves unprogrammed. If it does not, the cause is set once per boot, before
yakogl runs.

Reading the level (`level-unsplit-probe`, `level-unsplit-deqp`): since the ST
row splits fragment mul/mad z and w by default (6.8), the level draw of the
probe and of the deqp image's `CONFIG_DEQP_MP2_LANE_Z_LEVEL` would no longer
show the lane-z gain. Both now compile that one draw with the split off, so
they read the boot's level on main as the bootstate session did. The case
shaders are not changed.

## 6. Remaining failures

What is left under the ST row's defaults (both z/w splits are the ST row's
defaults on main now, 6.8 and 6.9; the constant-file literals and the 1..16
line width are in too). The inputs are the f2538b20 whole sweep
(`tools/cts/log/2026-12-22-mp2-gles2-f2538b20-shards000-022` ..
`-shards115-137`, `2026-12-22-mp2-gltest-f2538b20`) and the f1a37b23
targeted slices (`2026-12-23-mp2-gltest-f1a37b23`,
`2026-12-23-mp2-gles2-f1a37b23-shards062-086-116-117`). The note counts
nothing: the cases are in each slice's `cases.tsv`, and the figures are in
the slices and the diff lines of section 9. Neither of those two runs has the
vertex split (`326b51bdf`; the fragment split `87ac0838c` is in both). Later
slices of the same day, `2026-12-23-mp2-gles2-7d917455-*` (sweep) and
`2026-12-23-mp2-gltest-f9385cb3` (gl_test, 50 cases), have both splits; they
are named where they decide a question and are not the base of the lists.

The causes below are the likely ones, read from the case names, the stage and
whether a case fails on every boot or follows the boot. None is confirmed by
a board experiment aimed at it. Each has an issue draft in this section
(Cause 3's is in the report of the change that added this section, and gets
a pointer here).

| cause | what fails | per boot? | draft |
| --- | --- | --- | --- |
| 1 (refines 6.1) | vertex-stage mul/mad results in lanes z and w: the `*_vertex` cases of `smoothstep`, `mod`, `log`, `refract`, `faceforward`, `sequence.side_effects`, `unary_operator.*_increment_*`/`*_decrement_*` (vec2..vec4), `matrix.mul.dynamic_*_vec4_mat4_vertex`, `indexing.vector_subscript` vertex, `loops.while_dynamic_iterations.basic_*_float_vertex`; gl_test 47 and 182 | yes: a case fails in one boot and passes in the next (6.1, 6.2) | 6.1, 6.2 |
| 2 (refines 6.7) | fragment-stage vec3/vec4 results that the fragment split does not cover: `matrix.mul` `*_vec4_mat4_fragment` and `dynamic_highp_vec3_mat3_fragment`, `indexing.vector_subscript` vec3/vec4 `*_direct_read_fragment`, `faceforward.*_vec3_fragment`, `refract.*_vec3_float_fragment` | no: the same cases fail in the f2538b20 sweep and again in the 7d917455 sweep | 6.7 |
| 3 (general compiler regression) | fragment results that are folded constants or scalars of vec3/vec4 inputs: `constant_expressions.builtin_functions.geometric` `distance`, `dot`, `length` (vec3, vec4) and `random.exponential.fragment.66` | no | one line below; the full draft is in the report |

Cause 3 pointer: these cases have no ALU lane-z product to carry a gain and
fail on every boot of both sweeps, so they are a compiler fault of the ST
path and not 6.1; the full issue draft is in the report of this change.

Closed, with no dEQP case left at f2538b20:

- **Class A of 6.7 (alpha and coordinate group).** No `texture.mipmap`,
  `texture.specification` or other `texture.*` case is `Fail` in the
  f2538b20 sweep. The `texture.mipmap.cube.generate` cases, a8
  included, read `QualityWarning`, not `Fail`.
- **The integer-immediate group** (`imm_s20`, `imm_u20`): see 6.4. No issue.
- **6.3** (div vec3 Pass-to-Fail): every `div` case of the sweep and of the
  f1a37b23 slice passes.

Symptoms that section 2 or the studies trace to an existing cause are named
in that cause's draft and get no draft of their own: `texture.filtering.2d`
and the other TextureRenderer groups (`tex-filter-study`) are in 6.1; every
`texture.filtering.2d` case passes in the f1a37b23 slice.

### 6.1 Per-power-on lane-z gain (blue)

**Title:** `DK (GC8000): lane-z results carry a gain (x1.3125 or x1.875) chosen per GPU power-on on one fixed half of the pixels`

**Body:** On the STM32MP257F-DK, lane-z results (constants and ALU products)
come back with extra bits in their f20 field (about `| 0x280` at low,
`| 0x700` at high). gl_test 189 checks 2 and 3 read blue `0x3f`/`0x54` on low
boots and `0x5a`/`0x78` on high boots, where `0x30`/`0x40` is wanted. Check 1
passes on every boot. Cases 6 and 11 pass on low boots only. The same cause
fails every colour `texture.*` case that goes through `u_colorScale.z`
(`texture.filtering.2d`, `.size`, `.mipmap`, `.format`, `.wrap`) and
`fbo.render.color.mix_*`. The TextureRenderer shader has no literal and
compiles byte-identically to the i.MX8MP's
(`tests/vivante_st_texture_renderer.rs`). A8 passes because its blue is 0,
and groups that only `texld` pass.

The literal placement is not the cause: the three arms of the lane-z knob give
the same pixels within a boot (records `20261211-1402-gltest_lanez5-1258e7c7`,
`20261211-1409-gltest_lanez_ab-`, `20261211-1436-gltest_lanez_ab2-`).

`mp2_bootstate` over warm boots (records
`records/stm32mp257f-dk/20261212-0810-bootstate-686abdc8-2` .. `-10` and
`-session`) shows the following:
- The SCMI state, the performance level (800 MHz found and set), the counted
  clock and every `gc_power`/`gc diag` line are the same on high and low
  boots. H1 and H2 are refuted.
- Register 0x00c, the only one in 0x000..0x1fc that varies, does not follow
  the level (H3 not supported there).
- Unloading galcore before the reboot changes nothing (H4 not supported).
- Low and high boots fault on the same pixels (one half, by column pair).
  Only the gain differs, which points to one shader core.

Next:
- `bootstate-sweep`: re-power the GPU inside one boot and read the level
  each time.
- Compare yakogl's GPU init with galcore's (shader-core and per-core
  configuration), with registers from 0x200 read safely (6.5).

Cause 1 of this section's list is this draft's vertex half: the cases that
fail on one boot and pass on the next at the same commit are vertex-stage
ones (the f1a37b23 slice against the f2538b20 sweep), and the vertex split
(6.9) is the change aimed at them.

Do not remove the constant-file gate before the cause is known. See
`docs/notes/stm32mp257f-dk-lane-z.md` sections 2 and 5.

### 6.2 Per-boot alpha excess (lane w of the vertex mul/mad fault)

**Title:** `DK (GC8000): vertex mul/mad lane w reads high on some boots, a state of its own beside the lane-z gain (gl_test 47, 141 and 182)`

**Body:** The alpha excess of gl_test 47 and 182 (and 141's alpha) is lane w
of the same vertex-stage mul/mad fault that puts the gain in lane z (Cause 1,
6.1). It is not a blend or render-state cause: the checks that read it are
vertex outputs (the instanced attribute of 47, the vertex half of 182), and
the fragment checks of 182 pass. Lane w has its own per-boot on/off state:
the f1a37b23 slice reads alpha exact in boot 1 and too high in boot 2 on the
same pixels while blue is the same wrong value in both
(`2026-12-23-mp2-gltest-f1a37b23/README.md`, the table of readings), so the
alpha excess does not follow the blue level. The records of
`20261211-1402-gltest_lanez5-1258e7c7` against `20261211-1409-gltest_lanez_ab-`
and `20261211-1436-gltest_lanez_ab2-` show the same on and off. The vertex
split (6.9) takes lanes z and w out of the mul/mad results together, so it
removes both.

What this predicts for a tip that has the vertex split: 47 passes (both
lanes are out of its vertex outputs) and 182 still fails its checks 2 and 4
(the vertex checks). The f1a37b23 slice cannot test that: its image predates
`326b51bdf`, so it has no vertex split, and 47 and 182 fail in both boots,
as they do at f2538b20. What the slice does bear out is the premise: lane w
alone moves between boots and the failing checks are the vertex ones. The
prediction itself is borne out by `2026-12-23-mp2-gltest-f9385cb3`, an image
with both splits: 47 passes in both runs and 182 fails in both, in its
vertex checks only, with the vertex lanes still varying between the two
runs. So a part of 182's vertex fault survives the vertex split (lane w
or z written by something other than a mul or mad, or a lane that the split
leaves in place; not yet read).

Next: read case 182's two vertex checks per instruction with the split on
(a vertex program dump of the case, then the one instruction that still
writes z or w); run the alpha mipmap family and case 182 beside the level
probe in one boot (`2026-12-23-mp2-gles2-762bddf0-alphaboots` is the
dEQP side).

### 6.3 dEQP div vec3 Pass-to-Fail (closed at f2538b20)

The group of `shaders.operator` division cases that passed in P9 and failed
in the later sweeps passes at f2538b20 (every `div` case of the sweep) and at
f1a37b23 (every `div` case of shards 62..86). No issue is needed. The study
that preceded this (`div-gate-study`) had ruled out the constant-file gate
and named commit `965d678b9` (plan #421, the fragment colour output off `t1`
for vec3, clamp and radians-shaped shaders) as the one compiler change left
between P9 and those sweeps; with the cases passing, it is not a cause of a
failure that remains.

### 6.4 Other shard clusters from the sweep

**Title:** `DK (GC8000): dEQP-GLES2 shader clusters (shards 75, 82, 85, 96) and texture shards 119-121: the boot level is read for 62..86, 116 and 117 only`

**Body:** The sweep-b list for finding causes is shards 119-121 and the shader
clusters 75, 82, 85 and 96. The sweep-b runs did not record the boot level, so
a failure there could not be told apart from 6.1. The targeted slice
`2026-12-23-mp2-gles2-f1a37b23-shards062-086-116-117` (section 9) records it:
its image prints the lane-z level of its boot (level draw compiled with the
z/w split off, `CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT`), and `times.tsv` has
one `level` value per shard, so each of those shards can be sorted by its own
boot. That closes the "level unrecorded" part for shards 62..86 (which hold
75, 82 and 85) and 116 and 117. Left: shards 96 and 119-121 are outside that
slice, and no sweep slice has the column. gl_test's five-case slice records no
level (its image has no level reader; reading it needs one in the gl_test
image, or a run of `mp2_bootstate` in the same boot). Next: rerun 96 and
119-121 with the level reading, then sort what still fails at both levels.

Integer immediates (`imm_s20`, `imm_u20`) are not a cause. They show no
signal under knob mode 3, and two same-boot comparisons read them directly:

- In the f1a37b23 slice, `unary_operator.pre_increment_result` (and
  `post_increment_effect`) `ivec3` and `ivec4` pass, vertex and fragment,
  in shard 85, whose boot level is high, the same boot in which the `vec3`
  and `vec4` vertex cases of the same group fail. The `ivec` programs step by the integer constant `1`, an integer
  immediate on the ST row's default compile.
- In the f2538b20 sweep, shard 47 (`indexing.vector_subscript`) and shard 55
  (`loops.while_dynamic_iterations`) hold int-immediate programs (static and
  dynamic subscripts, loop counters) that pass beside the vec3, vec4 and
  `*_float_vertex` cases that fail in the same boot; the `basic_*_int_*`
  loops of shard 55 pass while the `basic_*_float_vertex` ones fail.

So an integer immediate is read correctly on the ST row. No issue is filed
for it, and no dEQP case stays in this group.

### 6.5 mp2_bootstate aborts reading GPU+0x200 (closed)

The abort is fixed on main (`bootstate-window`: "mp2_bootstate reads a table
of answering GPU offsets that reaches above 0x1fc"). The probe now reads
only the offsets that answer, so the window past 0x200 can be read without
the external abort that `bootstate_mp2.c` took in boot 1 of the session
(`ESR_ELn 0x96000210`, `FAR_ELn 0x48280200`, record
`20261212-0810-bootstate-686abdc8-1`). No issue is needed. What is left of
this draft is the use of the registers above 0x200 for H3 (section 5); that
belongs to `bootstate-session2`, not to the probe.

### 6.6 No cold or NRST boot can be run from a task machine

**Title:** `board-stm32mp2 sessions: stm32mp257f-dk-reset cannot be used from the task machine that holds the lease`

**Body:** `stlink-nrst` exists only on the machine that the ST-LINK is
plugged into. A task machine that leases `resource:stm32mp257f-dk-reset` has
no forwarded command or tool for it, so `bootstate-session` ran warm (SYSRST)
boots only (records `20261212-0810-bootstate-686abdc8-*`). The difference
between a power-cycled and a warm boot is what H3 needs, so H3 stays open for
any state that a warm reset keeps. Fix: a forwarded reset tool, as the serial
console has, then a rerun of the session with power-cycled boots once 6.5 is
fixed.

### 6.7 Lane shape and stage of the dEQP-GLES2 failures

This section sorts the DK-only dEQP-GLES2 Fail cases (the cases the X2 passes)
by pipeline stage and by the output lanes the result depends on, to show which
of them 6.1 can explain and which it cannot. It carries no counts; the
families of `tools/cts/mp2-gles2-families.txt` and the slices hold the figures.
Lane z is the third lane of the colour the case reads back: 6.1 gives it a
gain chosen per GPU power-on, on one fixed half of the pixels. The dEQP shader
tests pad a result narrower than vec4 with constants (`vec2` as
`vec4(r, 0.0, 1.0)`, `vec3` as `vec4(r, 1.0)`), so a result narrower than three
lanes has a constant z and only a constant, not an ALU product, reaches lane z.

**Class V: vertex stage (all of it belongs to 6.1).** The cases named
`*_vertex`: `operator` smoothstep, mod, log, refract, faceforward,
`sequence.side_effects`, `unary_operator.pre_increment_result`,
`matrix.mul.dynamic_*_vec4_mat4`, `indexing.vector_subscript` vec3/vec4. Their
results are vec3 or vec4, so lane z of a vertex result is an ALU product that
the varying carries to the colour. Tests of this class on the board:
- The per-boot twins `pre_increment_result` (shards 85 and 86) and
  `vector_subscript` vec4 (shards 47 and 48) fail in one boot and pass in the
  other with the same image. A failure that follows the boot and not the
  code is 6.1's signature, and they separate the vertex stage from any
  compile difference.
- `pre_increment_result.mediump_vec2_vertex` has no ALU lane z (constant 0);
  it is in the twin shard and fails or passes with the boot, so it reads the
  gain through the constant lane (class C below), not through a product.

**Class F-z: fragment stage, lane z is an ALU product or a texture
result scaled by one.** Fits 6.1 (blue gain):
- `texture.filtering`, `.size`, `.mipmap`, `.format`, `.wrap`: the
  TextureRenderer's `u_colorScale.z` product on every colour format but a8.
- `fbo.render.color.mix_*` (same product on a rendered texture).
- `texture.specification` 2D cases and the cube cases that are not in class A.
  The cube shader builds the coordinate's z with a mad or mov, so the gain
  moves the look-up and the float formats (`l16f` and the like) fail
  too (the rule file's `lanez-texture-cube-coordinate`).
- `fragment_ops.interaction.basic_shader` (a mul or mad writes z or w).
- `shaders.operator`, `functions`, `matrix`, `conversions`,
  `constant_expressions`, `algorithm`, `random` and `builtin_variable`
  results of vec3 or vec4 (or mat3/mat4 read as vec3/vec4), and
  `shaders.indexing.*` and `struct.*nested_struct_array*` fragment cases of
  those types.
- `shaders.swizzles` ivec3 cases: the source lane z (`b`, `z`, `p`) is in
  every one of them, which is why all are in the failure set.

**Class C: fragment stage, lane z is a constant.** `float`, `int`, `bool`,
`vec2`, `ivec2`, `bvec2` results of `operator`, `functions`, `conversions`,
`constant_expressions` and `indexing` (`vec2_component_write_*`). Their padded
or literal z reaches the colour through the literal read of 6.1 (the f20
immediate of lane z); the lane-z knob's three arms read the same pixels within
a boot, so this is the same cause on constants, not a second one. It would be
refuted by a class-C case that fails on a boot where a class-F-z case passes.

**Class A: alpha and coordinate group (not 6.1's blue gain).** Blue does not
explain these, and a8 has no blue at all:
- `texture.mipmap.{2d,cube}.generate` of formats with a multi-bit alpha: a8,
  la88, rgba4444, rgba8888 in 2d, and a8 in cube. The formats without alpha
  (l8, rgb565, rgb888) do not fail.
- `texture.specification` cube cases of the alpha formats: `a8`, `a16f`,
  `alpha` (and `la88`, `luminance_alpha`, which carry alpha too) in
  `basic_teximage2d`, `basic_texsubimage2d`, `texsubimage2d_empty_tex`,
  `basic_copyteximage2d` and `basic_copytexsubimage2d`.
  The per-boot alpha excess of 6.2 is the one candidate, unmeasured per
  boot; bootstate-alpha's reading is the test.

Everything else in texture, fbo and fragment_ops fits class F-z or C
(blue or constant lane z); no texture, fbo or fragment_ops failure outside
class A is left without a 6.1 reading.

**Cause 2 of the list at the head of section 6:** the fragment cases of class
F-z that are left after the fragment split and fail on every boot (the f2538b20
and the 7d917455 sweeps list the same `matrix.mul`, `vector_subscript`,
`faceforward` and `refract` fragment cases). They do not follow the boot, so
they are not 6.1's gain. Their results are vec3/vec4 dot-class or
component-write products, which the mul/mad predicate of 6.8 does not
reach (mode 10's fragment dot-product split is the untried A/B, 6.9). Issue
draft:

**Title:** `DK (GC8000): fragment vec3/vec4 matrix.mul, vector_subscript, faceforward and refract cases fail on every boot with both z/w splits on`

**Body:** At f2538b20 and again at 7d917455 the cases named above fail in
both sweeps while the i.MX8MP passes them; unlike the vertex cases they do
not flip with the boot. Suspect an instruction that is neither `mul` nor
`mad` writing lane z or w (a dot product, or a `mov` of one). Next: dump the
fragment program of `matrix.mul.uniform_lowp_vec4_mat4_fragment` and
`faceforward.highp_vec3_fragment`, list the
instructions that write z or w, and run the shards under lane-z knob mode
10; the fix, if mode 10 clears them, is to add that split to the ST default.

**Cannot be explained by 6.1 today (open):**
- Class A above, until the alpha excess is read beside the blue level.
- The mediump ivec4 swizzle fragment cases whose result has no z lane
  (`mediump_ivec4_w`, `_wx`, `_wwww`, and the same with `a`, `q` source
  letters: `a`, `ab`, `ar`, `qp`, `qs`, `wz`, `www`, `aaaa`). The integer
  result is read back through its lanes without a z product, so a blue gain
  has nothing to act on. They are studied separately (ivec4-swizzle-study,
  ivec4-swizzle-diff): do not file them under 6.1.
- A class-V or F-z failure that survives a boot read as low is not shown
  to be 6.1 either; the boot level has to be read per shard (6.4).

### 6.8 The ST row splits fragment mul/mad z and w by default

Lane-z knob mode 4 (`LANE_Z_FS_ZW_SPLIT`, `src/shaderc/online/vivante/zw_split.rs`)
keeps every fragment-shader `mul` and `mad` result out of lanes z and w: such
an instruction computes its z and w lanes in x and y of a spare temporary, the
first above the allocator's count, and a `mov` copies them into place. Board
session `dk-arith-mode3` (plan #443) ran it beside the literal arms on the
DK, at both boot levels: the fragment arithmetic, colour-texture and
`fragment_ops.interaction.basic_shader` cases of class F-z (6.7) passed under
it and failed under the literal arms. The literal arms (modes 0-3) gave the
same results at the same level.

So the split is the ST row's default compile, not a knob:

- `ChipProfile::fs_mul_zw_split` (`src/core/gpu/vivante/profile.rs`): true
  on `GCNANOULTRA31_VIP2_ST`, false on the i.MX8MP's GC7000UL, whose output
  does not change. `vivante::FS_ZW_SPLIT` is the built part's value.
- `SelectOptions::fs_zw_split` carries it to codegen, as `f20_literals`
  carries the literal placement, so one build can compile for either row.
  `SelectOptions::now` takes `knobs_lane_z::fs_zw_split()`: the profile's
  value under mode 0 and the modes that compile as mode 0 (5-9), always under
  mode 4, never under the literal arms 1-3 (which keeps an A/B against the
  split possible on one image).
- The ST default keeps its own literal placement (floats in the constant
  file, integer immediates as s20). Mode 3's integer placement is not part of
  it: it fixed nothing on its own.
- This split reaches fragment shaders only. The DK failures left under mode
  4 were in the vertex stage (class V); the vertex version of the split is
  the ST default too now (6.9). The driver's internal shaders
  (`src/vivante/internal.rs`) and Mesa's reference tables are not compiled
  online and are not touched.

The cost on the ST row is one temporary per fragment program that has such an
instruction and one or two instructions per rewritten `mul`/`mad`. A program
already at the register limit is refused (`OutOfRegisters`), as under mode 4.
Pinned in `tests/vivante_st_zw_split_default.rs`.

### 6.9 The ST row splits vertex mul/mad z and w by default

Lane-z knob mode 11 (`LANE_Z_VS_ZW_SPLIT`, debug name `vs-zw-split`,
`src/shaderc/online/vivante/vs_split.rs`) is the same rewrite on a vertex
program: every `mul` and `mad` that writes lane z or w of a temporary computes
those lanes in x and y of a spare temporary and a `mov` copies them into
place. A write of an output register (the position, the point size, a
varying) stays as it was; an output's register that first holds a temporary
counts as a temporary's only when the instructions after it overwrite its z
and w before any branch. Board session `dk-residual-1011` (plan #443) ran
mode 11 against mode 4 on the DK: the vertex-stage residual cases (class V:
refract, `sequence.side_effects`, faceforward, the dynamic-loop `_vertex`
cases, gl_test 47 and 182) passed under it, and no case that passed under
mode 4 failed.

So the vertex split is the ST row's default compile too, beside the fragment
split of 6.8:

- `ChipProfile::vs_mul_zw_split` (`src/core/gpu/vivante/profile.rs`): true
  on `GCNANOULTRA31_VIP2_ST`, false on the i.MX8MP's GC7000UL, whose output
  does not change. `vivante::VS_ZW_SPLIT` is the built part's value.
- Codegen asks `knobs_lane_z::vs_zw_split()` after allocation, as before:
  the profile's value under mode 0 and the modes that compile as mode 0 (5-9
  and any unknown value), always under mode 11, never under the literal arms
  1-3 nor under the fragment-only modes 4 and 10. So mode 4 against mode 11
  stays an A/B of the vertex split on one image, and mode 11 remains an alias
  that forces it on any row with mode 4's literal placement.
- The ST default keeps its own literal placement (floats in the constant
  file, integer immediates as s20), as in 6.8.
- Mode 10's fragment dot-product split is not part of the default.

The cost on the ST row is one temporary per vertex program that has such an
instruction and one or two instructions per rewritten `mul`/`mad`; a program
already at the register limit is refused (`OutOfRegisters`), as under mode
11. Pinned in `tests/vivante_st_vs_split_default.rs`.

## 7. Stale wording

Searched `docs/`, `README.md` and `ROADMAP.md` for "pending Q11": no file
this item touches holds it. The note `docs/notes/pre-study-stm32mp257f-dk.md`
used to describe the ST row's line width range and the `state.rs` clamp as
"a follow-up, not this row"; its Q11 row now reads "Decided (2026-11-25)" and
"Landed on main" (range 1..16, `programmed_line_width`), so that wording is
gone and there is nothing to reword there. What still says "pending Q11" is
history: `docs/notes/stm32mp257f-dk-p9.md` (lines naming the 21 excluded
names, plan #405's file), `docs/notes/vivante-st-line-width.md` (the
decision note, which describes the reason it replaces) and one comment in
`tools/cts/mp2-gltest-expected.txt` ("once pending Q11"). They describe what
was true when written and are left alone.

## 8. Evidence in the tree

- `tools/cts/log/2026-12-12-mp2-gles2-7abb37b1-shards000-022`,
  `...-shards023-045`, `...-shards046-068`,
  `2026-12-13-mp2-gles2-7abb37b1-shards069-091`, `...-shards092-114`,
  `...-shards115-137`, `2026-12-13-mp2-gltest-7abb37b1`,
  `2026-12-15-mp2-gles2-2f540d98-shards000-022`, `...-shards023-045`,
  `...-shards046-068`, `2026-12-15-mp2-gltest-2f540d98`,
  `2026-12-22-mp2-gles2-f2538b20-shards000-022` .. `...-shards115-137` (six
  parts, `023-045`, `046-068`, `069-091`, `092-114`, `115-137`): the DK's
  runs on origin/main images, listed in section 9.
- `tests/vivante_st_texture_renderer.rs`, `tests/vivante_st_int_literals.rs`,
  `tests/vivante_st_profile.rs`, `tests/vivante_lane_z_knob.rs`: what the host
  pins for the gate and the knob.
- `tests/vivante_lane_z_zw_split.rs`, `tests/vivante_st_zw_split_default.rs`:
  the z/w split under the knob and as the ST row's default (6.8).
- `tests/vivante_lane_z_vs_split.rs`, `tests/vivante_st_vs_split_default.rs`:
  the vertex z/w split under the knob and as the ST row's default (6.9).
- `tools/probes/stm32mp257f_dk/mp2_bootstate`: the boot-state probe.

## 9. Confirming runs on origin/main

Both fixes, the ST constant-file literal gate (`4bba247ee`) and the ST row's
`line_width_range` 1..16 with the glLineWidth clamp (`67910ff41`), are
ancestors of every image below: of board-confirm's `1258e7c7` already, and so
of `7abb37b1` and `f2538b20`. They are also in `2f540d98`'s history. That
commit is not an ancestor of the clone this note was written in, so its
slices stand on their own README's word for the image. No slice holds a run
of the fixes at `1258e7c7` itself (section 2).

Where each `mp2-gltest-diff:` / `mp2-p9-diff:` line is kept (grep for the
prefix; the figures are not copied here):

| run | commit | slices | raw records (gitignored, `records/stm32mp257f-dk/`) | diff line kept in |
| --- | --- | --- | --- | --- |
| gl_test set | `7abb37b1` | `2026-12-13-mp2-gltest-7abb37b1` | `20261213-1717-gltest-set-7abb37b1` | `mp2-gltest-diff:` in that slice's `README.md` (the same for both runs) |
| gl_test set | `2f540d98` | `2026-12-15-mp2-gltest-2f540d98` | `20261215-0156-gltest-set-2f540d98` | `mp2-gltest-diff:` per run in that slice's `README.md` |
| dEQP-GLES2, 138 shards in six parts | `7abb37b1` | `2026-12-12-mp2-gles2-7abb37b1-shards000-022`, `-shards023-045`, `-shards046-068`, `2026-12-13-mp2-gles2-7abb37b1-shards069-091`, `-shards092-114`, `-shards115-137` | `20261212-HHMM-shard-NNNN-7abb37b1` and `20261213-HHMM-shard-NNNN-7abb37b1` per shard | `mp2-p9-diff:` once per part, in the commit message of the commit that added the part (`4314356a9`, `3235eae20`, `5f67a1b57`, `c6f7c34d3`, `2bab7d339`, `83811a17a`); the whole-sweep line over all 138 shard logs is in the body of the commit whose subject is "docs: stm32mp257f-dk-lane-z.md points at the whole-sweep mp2-p9-diff lines of the 7abb37b1 and f2538b20 sweeps"; not in the slices |
| dEQP-GLES2, parts 1 to 3 only | `2f540d98` | `2026-12-15-mp2-gles2-2f540d98-shards000-022`, `-shards023-045`, `-shards046-068` | `gles2-2f540d98-p1`, `gles2-2f540d98-shards023-045`, `gles2-2f540d98-shards046-068` | `mp2-p9-diff:` in the commit message of each part (`36bcf9250`, `ab193555d`, `9256005df`); not in the slices |
| gl_test 6, 11, 47, 182, 189 alone | `f1a37b23` | `2026-12-23-mp2-gltest-f1a37b23` | the record names in that slice's `README.md` (`gltest_c5_boot<n>`); the raw records were lost when the working copy was rebuilt, the slice holds the redacted consoles | `mp2-gltest-diff:` in the commit message of the commit whose subject is "tools/cts/log: DK gl_test 6/11/47/182/189 alone and the shaders.operator and texture.filtering.2d shards at f1a37b23, with the boot level per shard"; no boot level recorded |
| dEQP-GLES2, shaders.operator (shards 62..86) and texture.filtering.2d (116, 117) | `f1a37b23` | `2026-12-23-mp2-gles2-f1a37b23-shards062-086-116-117` | per-shard runner rows in that slice's `README.md` (raw records lost, as above) | `mp2-p9-diff:` in the body of the same commit; the boot level of each shard is the `level` column of the slice's `times.tsv` |
| dEQP-GLES2, 138 shards in six parts, z/w split default | `f2538b20` | `2026-12-22-mp2-gles2-f2538b20-shards000-022` .. `-shards115-137` | per shard, see each README | no per-part `mp2-p9-diff:` line (parts `55defd6b0`, `16cafc922`, `2b121ebf4`, `d3b248c88`, `0ee139bb5`, `e7fdd7075`); the whole-sweep line over all 138 shard logs is in the body of the commit whose subject is "docs: stm32mp257f-dk-lane-z.md points at the whole-sweep mp2-p9-diff lines of the 7abb37b1 and f2538b20 sweeps" |

What is missing, not invented:

- The `2f540d98` sweep stops at part 3; parts 4 to 6 were not run there.
