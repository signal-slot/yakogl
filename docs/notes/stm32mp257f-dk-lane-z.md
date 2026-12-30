<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: the lane-z f20-immediate cause is refuted; the fault is per boot

The STM32MP257F-DK (Vivante GCNANOULTRA31_VIP2) fails dEQP-GLES2 cases and
gl_test 6, 11, 47, 182 and 189, which the i.MX8MP passes. P9 proposed that an
f20 float immediate is read wrong in lane z; the fix for that (a constant-file
placement) landed and a board A/B run shows it changes nothing: the excess is
the same under every literal placement and differs from one boot to the next.
This note records the hypothesis, the evidence against it, a correction to P9's
reading of gl_test case 6, and what still fails, with one issue draft per
cause. It holds causes and evidence only; the run records are the slice
directories. What the ST profile compiles today, and why, is section 6.14:
the GPU's flop-reset job at the ring init makes lanes z and w right, and the
two lowerings that are left are there for speed.

## 1. The hypothesis and what landed for it

The hypothesis below was refuted on the board (section 2); this section
keeps its history.

`stm32mp257f-dk-p9.md` ("Cause of the DK-only failures") proposed: an f20
immediate in an instruction source (`build::Src::imm_f32`) is read with bits
8-10 set in lane z by about half the threads (0.5 reads 0.9375, 1.0 reads
1.875, 8.0 reads 15.0), which reproduces gl_test case 189 to the byte. What
was built for it (plan #375):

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

Board session `board-confirm` (the DK, images that have the
constant-file gate `4bba247ee`, judged on the serial console). Records, under
the gitignored `records/stm32mp257f-dk/` (`*` stands for the image's commit):

| record | what ran |
| --- | --- |
| `20261211-1402-gltest_lanez5-*` | gl_test 6, 11, 47, 182, 189 on the fix |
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
sessions (records `20261211-1753-deqp-sweep-b-*/` and sweep-a's record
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
| `20261212-0810-bootstate-*-1` | boot 1: the probe built from origin/main as it stands, aborting at GPU+0x200 |
| `20261212-0810-bootstate-*-2` .. `-10` | boots 2-10: the probe with its register window cut to 0x000..0x1fc (one line of `bootstate_mp2.c`, `WINDOW_WORDS (0x800u / 4u)` to `(0x200u / 4u)`, a diagnostic build that was not committed) |
| `20261212-0810-bootstate-*-session` | the whole console, the runner's outputs, the one-line patch, the images' hashes, the register diff, and `uartfeed.py`, the console feeder |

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
  value outside the exact, low and high classes. The alpha excess was read
  later through gl_test itself (6.2), not through this probe.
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

What fails on the DK under the ST row's splits is read from these runs on
origin/main images. The names in bold are used below.

- **The fragment-split runs**: after the fragment split (6.8, `87ac0838c`) and
  before the vertex split (6.9, `326b51bdf`).
  - the fragment-split sweep, the whole dEQP-GLES2 list:
    `tools/cts/log/2026-12-22-mp2-gles2-f2538b20-shards000-022` ..
    `-shards115-137`, and its gl_test set
    `tools/cts/log/2026-12-22-mp2-gltest-f2538b20`;
  - the targeted slices: `tools/cts/log/2026-12-23-mp2-gltest-f1a37b23` and
    `tools/cts/log/2026-12-23-mp2-gles2-f1a37b23-shards062-086-116-117`.
- **The both-splits runs**: after the vertex split and before the defaults of
  6.12a: the gl_test set `tools/cts/log/2026-12-23-mp2-gltest-f9385cb3` and the
  both-splits sweep `tools/cts/log/2026-12-23-mp2-gles2-7d917455-shards000-022`
  .. `-shards115-137`.

The Fail cases of the fragment-split runs are sorted by cause in 6.10, which
also says what the both-splits runs show. The case names are in each slice's
`cases.tsv`, the numbers in the slices; none is copied here.

In the fragment-split runs every Fail case is a `shaders.*` dEQP case or
gl_test 47 or 182. No case of the colour `texture.*` groups, `fbo`,
`fragment_ops`, the `binary_operator` groups (`div` included) or `swizzles`
fails, and no case whose name carries an `int`, `ivec`, `bool` or `bvec` type
fails except the mixed `sequence.side_effects.*_vec4_ivec4_bvec4_vertex` cases
of the targeted dEQP slice, which fail beside their float `*_vec4_vertex` twins
(Cause 2). Status of each subsection:

| subsection | status |
| --- | --- |
| 6.1 per-power-on lane-z gain | open; its dEQP cases left are Cause 1 of 6.10 |
| 6.2 per-boot alpha excess | old draft replaced: lane w of the vertex fault, part of Cause 2 of 6.10, no issue of its own |
| 6.3 div vec3 Pass-to-Fail | closed: no `div` case fails, no draft |
| 6.4 shards without a level reading | open as a list; the integer immediates are closed, no issue |
| 6.5 mp2_bootstate abort | closed, no draft |
| 6.6 no cold or NRST boot from a task machine | open |
| 6.7 lane shape and stage | the sort of the earlier sweeps; class V is Cause 2, class A and the integer group are closed |
| 6.8, 6.9 the ST splits | design records, no draft |
| 6.10 causes of the Fail cases left | Cause 1 and Cause 2 open with drafts; Cause 3 fixed, draft for a general issue |
| 6.13 issue texts | comment texts for #1281 and #7, from before 6.14 |
| 6.14 the lowerings after the flop reset | the decision in force: the two `mul`/`mad` splits stay, for speed; the dot-product lowering and the output split are off |

The sweep comparison with P9 (`tools/cts/mp2-p9-diff.py`) is dominated by each
boot's level. The fragment-split sweep's `deqp: lane-z level=exact` lines do
not read it: its image compiles its level draw with the fragment split on,
which hides the gain (the help of `CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT`), so
the sweep has no level reading for any shard. Only the targeted dEQP slice
reads the level, per shard (6.4).

### 6.1 Per-power-on lane-z gain (blue)

Status: open. The fragment split (6.8) keeps fragment `mul`/`mad` results
out of lanes z and w, so the colour-texture, `fbo` and gl_test 6, 11 and 189
symptoms below pass under the ST defaults (the fragment-split runs); the gain
itself is not explained. The dEQP cases of 6.1 left under the defaults are the
dot-product cases of Cause 1 (6.10).

**Title:** `DK (GC8000): lane-z results carry a gain (x1.3125 or x1.875) chosen per GPU power-on on one fixed half of the pixels`

**Body:** On the STM32MP257F-DK, lane-z results (constants and ALU products)
come back with extra bits in their f20 field (about `| 0x280` at low,
`| 0x700` at high). gl_test 189 checks 2 and 3 read blue `0x3f`/`0x54` on low
boots and `0x5a`/`0x78` on high boots, where `0x30`/`0x40` is wanted. Check 1
passes on every boot. Cases 6 and 11 pass on low boots only. Before the
fragment split became the ST default, the same cause failed every colour
`texture.*` case that goes through `u_colorScale.z` (`texture.filtering.2d`,
`.size`, `.mipmap`, `.format`, `.wrap`) and `fbo.render.color.mix_*`; under
the split they pass, as do gl_test 6, 11 and 189 (slices
`tools/cts/log/2026-12-22-mp2-gltest-f2538b20` and
`tools/cts/log/2026-12-23-mp2-gltest-f1a37b23`). The
TextureRenderer shader has no literal and compiles byte-identically to the
i.MX8MP's (`tests/vivante_st_texture_renderer.rs`). A8 passes because its
blue is 0, and groups that only `texld` pass.

The literal placement is not the cause: the three arms of the lane-z knob give
the same pixels within a boot (records `20261211-1402-gltest_lanez5-*`,
`20261211-1409-gltest_lanez_ab-`, `20261211-1436-gltest_lanez_ab2-`).

`mp2_bootstate` over warm boots (records
`records/stm32mp257f-dk/20261212-0810-bootstate-*-2` .. `-10` and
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

Do not remove the constant-file gate before the cause is known. See
`docs/notes/stm32mp257f-dk-lane-z.md` sections 2 and 5.

### 6.2 Per-boot alpha excess (replaced: lane w of the vertex fault)

The earlier draft here asked whether the state-B alpha excess of gl_test 47
and 182 (and the alpha of 141) shares 6.1's cause. The alpha-excess study
answers it: the excess is lane w of the vertex `mul`/`mad` fault whose lane z
6.9 splits out, and lane w has its own per-boot on/off state, apart from the
blue level. It has no blend or render-state cause. So it gets no issue of
its own; it is part of Cause 2 (6.10). Case 141 is not in the gl_test set
or the five-case image of the runs this section reads, so none of them says
anything about it.

The study predicts that with the vertex split (the ST default since
`326b51bdf`) case 47 passes and case 182 still fails its checks 2 and 4. The
targeted gl_test slice neither bears this out nor refutes it: its image
predates `326b51bdf`. It reads 47 and 182 failing in both boots, on blue
(lane z) the same in both, and on alpha (lane w) in boot 2 only (the slice's
README has the readings). That is the picture without the vertex split, with
the alpha on/off following the boot as the study says. The first gl_test
set with the vertex split, `tools/cts/log/2026-12-23-mp2-gltest-f9385cb3/`,
bears the prediction out: 47 passes in both runs and 182 fails checks 2 and
4 (its two vertex checks) and nothing else, with values that differ between
the runs.

### 6.3 dEQP div vec3 Pass-to-Fail (closed)

Closed, no issue. A group of `shaders.operator.binary_operator.div` cases
passed in P9 and failed in later sweeps; `div-gate-study` ruled out the
constant-file gate and left the fragment colour output off `t1` (commit
`965d678b9`) or 6.1 as the two suspects. Under the ST defaults no `div` case
fails: every `div` case passes in the fragment-split sweep and in the targeted
dEQP slice (shards 62..86 hold `binary_operator`). The suspect output
register has no case left to explain, and no board check is planned for it.

### 6.4 Other shard clusters from the sweep

**Title:** `DK (GC8000): dEQP-GLES2 shader clusters (shards 75, 82, 85, 96) and texture shards 119-121: the boot level is read for 62..86, 116 and 117 only`

**Body:** The sweep-b list for finding causes is shards 119-121 and the shader
clusters 75, 82, 85 and 96. The sweep-b runs did not record the boot level, so
a failure there could not be told apart from 6.1. The targeted slice
`tools/cts/log/2026-12-23-mp2-gles2-f1a37b23-shards062-086-116-117` records it:
its image prints the lane-z level of its boot (level draw compiled with the
z/w split off, `CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT`), and `times.tsv` has
one `level` value per shard, so each of those shards can be sorted by its own
boot. That closes the "level unrecorded" part for shards 62..86 (which hold
75, 82 and 85) and 116 and 117. Left: shards 96 and 119-121 are outside that
slice, and no sweep slice has the column (the fragment-split sweep's
`level=exact` is the split level draw, not a reading; section 6's
introduction). gl_test's five-case slice records no level (its image has no
level reader; reading it needs one in the gl_test image, or a run of
`mp2_bootstate` in the same boot). The fragment-split sweep
(`tools/cts/log/2026-12-22-mp2-gles2-f2538b20-shards*`) leaves nothing in shards
96 and 119-121 that waits for a level today; the level
matters for them only once a run fails there. Next: read the level in any run
of 96 or 119-121 that fails, and in the gl_test image, then sort what still
fails at both levels.

The integer immediates (`imm_s20`, `imm_u20`) are not a cause, and no issue is
filed for them. The integer-immediate study read same-boot pairs where an
integer path passes beside a failing float one: in shard 85 of the targeted
dEQP slice the highp and lowp `unary_operator.pre_increment_result` ivec3 and
ivec4 cases pass in both stages in the boot where the highp and lowp vec3 and
vec4 vertex cases of the same group fail (the mediump cases, in shard 86, all
pass); in shard 55 of the fragment-split sweep every
`loops.while_dynamic_iterations` int case passes in the boot where the float
vertex cases fail; and in shard 47 of that sweep every failing
`indexing.vector_subscript` case reads directly, while every case of the shard
that reads through an integer subscript passes in the same boot. Knob mode 3
(the wide-mask integer immediates) showed no signal either. No dEQP case of the
integer-immediate group fails in the fragment-split sweep.

### 6.5 mp2_bootstate aborts reading GPU+0x200 (closed)

The abort is fixed on main (`bootstate-window`: "mp2_bootstate reads a table
of answering GPU offsets that reaches above 0x1fc"). The probe now reads
only the offsets that answer, so the window past 0x200 can be read without
the external abort that `bootstate_mp2.c` took in boot 1 of the session
(`ESR_ELn 0x96000210`, `FAR_ELn 0x48280200`, record
`20261212-0810-bootstate-*-1`). No issue is needed. What is left of
this draft is the use of the registers above 0x200 for H3 (section 5); that
belongs to `bootstate-session2`, not to the probe.

### 6.6 No cold or NRST boot can be run from a task machine

**Title:** `board-stm32mp2 sessions: stm32mp257f-dk-reset cannot be used from the task machine that holds the lease`

**Body:** `stlink-nrst` exists only on the machine that the ST-LINK is
plugged into. A task machine that leases `resource:stm32mp257f-dk-reset` has
no forwarded command or tool for it, so `bootstate-session` ran warm (SYSRST)
boots only (records `20261212-0810-bootstate-*`). The difference
between a power-cycled and a warm boot is what H3 needs, so H3 stays open for
any state that a warm reset keeps. Fix: a forwarded reset tool, as the serial
console has, then a rerun of the session with power-cycled boots (6.5, the
probe's abort, is fixed already).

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

This sort was made on the sweeps before the fragment split (6.8). Under the
ST defaults (section 6's introduction, which names the slices) class C's cases
are cleared, and what is left of class F-z is the fragment dot-product cases of Cause 1 (6.10:
`constant_expressions` dot/length/distance, `matrix.mul`, the direct-read
`vector_subscript` cases, `faceforward` and `refract`); class V is Cause 2,
its dot-product cases Cause 1; class A and the integer group are closed
below.

**Class V: vertex stage (the vertex `mul`/`mad` fault, Cause 2 of 6.10).**
First read as 6.1; the vertex split (6.9) and the alpha-excess study (6.2)
place it in the vertex `mul`/`mad` writes of lanes z and w, with its
dot-product cases (`matrix.mul.dynamic_*_vec4_mat4`) in Cause 1. The cases named
`*_vertex`: `operator` smoothstep, mod, log, refract, faceforward,
`sequence.side_effects`, `unary_operator.pre_increment_result`,
`matrix.mul.dynamic_*_vec4_mat4`, `indexing.vector_subscript` vec3/vec4. Their
results are vec3 or vec4, so lane z of a vertex result is an ALU product that
the varying carries to the colour. Tests of this class on the board:
- The per-boot twins `pre_increment_result` (shards 85 and 86) and
  `vector_subscript` vec4 (shards 47 and 48) fail in one boot and pass in the
  other with the same image. A failure that follows the boot and not the
  code is a per-boot signature (6.1's gain in lane z, or lane w's on/off
  state of 6.2), and they separate the vertex stage from any compile
  difference.
- `pre_increment_result.mediump_vec2_vertex` has no ALU lane z (constant 0);
  it is in the twin shard and fails or passes with the boot, so it was read
  as the gain through the constant lane (class C below), not through a
  product. The vec2 `unary_operator` vertex cases still fail in shard 85 of
  the targeted slice; how a vec2 result meets the vertex fault is not read.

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
  Closed: no case of this class fails after the fragment split, so nothing is
  left to explain and no issue is filed. What failed them before is not read;
  the alpha excess of 6.2 is the vertex fault's lane w, not shown to be theirs.

Everything else in texture, fbo and fragment_ops fits class F-z or C
(blue or constant lane z); none of them fails after the fragment split either.

**Not explained by 6.1 in the earlier sweeps, and their state now:**
- Class A above: closed, the fragment split clears it (the fragment-split
  sweep's slices, section 6's introduction).
- The integer-immediate group (6.4): closed, the fragment split clears it (the
  same slices) and it is not a cause.
- The mediump ivec4 swizzle fragment cases whose result has no z lane
  (`mediump_ivec4_w`, `_wx`, `_wwww`, and the same with `a`, `q` source
  letters: `a`, `ab`, `ar`, `qp`, `qs`, `wz`, `www`, `aaaa`), studied
  separately (ivec4-swizzle-study, ivec4-swizzle-diff): no `swizzles` case
  fails after the fragment split, so they have no draft here.
- A class-V or F-z failure that survives a boot read as low is not shown
  to be 6.1 either; the boot level has to be read per shard (6.4). Class V
  is now Cause 2 (6.10).

### 6.8 The ST row splits fragment mul/mad z and w by default

Still the default, but for another reason than the one below: 6.14.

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

Still the default, but for another reason than the one below: 6.14.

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

### 6.10 The Fail cases left, by cause

Every Fail case of the fragment-split runs (section 6's introduction names
them) falls under one of the three causes below. Groups only; the case names
are in the slices' `cases.tsv`. The same shards fail different cases in the
sweep and in the targeted slice (the `sequence.side_effects` and
`unary_operator` vertex cases fail in the targeted slice and pass in the
sweep, for one). The two images are different commits, so such a difference
alone does not show the boot's part; these vertex cases are put under Cause 2
because they also fail in one boot and pass in another on one image (the twin
shards of 6.7).

**Cause 1: dp3/dp4 products of source lanes z and w (refines 6.1).**
Cases, all fragment unless named:
`constant_expressions.builtin_functions.geometric` `dot`, `length` and
`distance` of vec3 and vec4; `matrix.mul` vec4 * mat4
(const, uniform, dynamic) and `dynamic_highp_vec3_mat3`, and
`matrix.mul.dynamic_*_vec4_mat4_vertex`; the `indexing.vector_subscript`
vec3 and vec4 `*_direct_read_fragment` cases; `operator.geometric`
`faceforward` and `refract` fragment. Likely cause: a dp3 or dp4 multiplies
lanes z and w of its sources in the ALU's own lanes z and w, whatever lanes
its destination writes, so it meets the DK's lane-z/w fault through its
products, not through its result (commit `496eb696e`). Neither split
rewrites a dot product, and mode 10, which moves the dot product's
destination to lane x, did not clear these cases on the board
(`dk-residual-1011`). Mode 12 (`dp-mul-mad`, `dp_split::lower_dp_encoded`)
lowers every dp3/dp4 of both stages to a `mul`/`mad` chain in lane x, as
Mesa computes these shaders. Its board run (`mode12-session`, flop
reset on) did not answer it: the default image already
passes every Cause 1 case on shards 59, 79 and 80, and mode 12 gives the
identical result (slices `tools/cts/log/2026-12-25-mp2-gles2-769b7a3c-mode12` and
`tools/cts/log/2026-12-25-mp2-gles2-769b7a3c-mode12-default`). Cause 1 stays open: it is not seen on a flop-reset
boot.

Title: `DK (GC8000): dot products whose sources have lanes z or w fail under both z/w splits; run lane-z mode 12 on the board`

Body: Under the fragment split (the ST default since `87ac0838c`) the DK fails
the dEQP-GLES2 R1 group (slices
`tools/cts/log/2026-12-22-mp2-gles2-f2538b20-shards*` and
`tools/cts/log/2026-12-23-mp2-gles2-f1a37b23-shards062-086-116-117`):
constant_expressions dot/length/distance of vec3 and vec4, matrix.mul vec4 *
mat4 in both stages and dynamic vec3 * mat3, the direct-read vector_subscript
fragment cases, faceforward and refract fragment. Every one of these shaders
has a dp3/dp4 that reads source lanes z/w; their dot products already write
lane x or y, which is why mode 10 changed nothing on the board. The mode-12 A/B
with the flop reset on (`tools/cts/log/2026-12-25-mp2-gles2-769b7a3c-mode12`
and `tools/cts/log/2026-12-25-mp2-gles2-769b7a3c-mode12-default`) passes on
both images, so it separates nothing. Next: run lane-z knob mode 12
(`-DCONFIG_DEQP_MP2_LANE_Z_MODE=12`) on the R1 shards with
`CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET=n`, so boots land at level high or low
again, with the level reading (`-DCONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y`),
several boots. If it clears them, make the lowering the ST row's default
through a `ChipProfile` field (the i.MX8MP's output byte-equal); if not, read
the dot product's source lanes on the board. It also takes the `_vertex` cases
that fail with the vertex split on and with it off:
`faceforward.highp_vec3_vertex`
(`tools/cts/log/2026-12-23-mp2-gles2-7d917455-shards*`) and, in the mode-4
against default A/B (`tools/cts/log/2026-12-24-mp2-gles2-e52a3708-mode4` and
`-mode4-default`), `matrix.mul.dynamic_*_vec4_mat4_vertex`, `faceforward` highp
and mediump vec3 and `refract` highp and mediump vec3_float vertex. Each has a
dp3 or dp4 the vertex split does not rewrite. See
`docs/notes/stm32mp257f-dk-lane-z.md` 6.1 and 6.10.

**Cause 2: the vertex `mul`/`mad` fault in lanes z and w (refines 6.7's
class V and takes in 6.2).** Cases, all `*_vertex`: `operator`
`common_functions.mod` and `smoothstep`, `exponential.log`,
`geometric.faceforward` and `refract`, `sequence.side_effects`, and the
`unary_operator` pre/post increment and decrement effect and result cases
(vec2, vec3, vec4); `loops.while_dynamic_iterations` float; the
`indexing.vector_subscript` vec3 and vec4 `*_direct_read_vertex` cases; and
gl_test 47 and 182 (their vertex-stage checks). Likely cause: a vertex
`mul` or `mad` that writes lane z or w returns a wrong value. Lane z carries
the fault of 6.1 (the targeted gl_test slice reads the same wrong blue in both
boots); lane w has its own per-boot on/off state, which is the alpha excess of
47 and 182 (6.2). The vertex split (6.9, `326b51bdf`) is the ST
default that answers it; `dk-residual-1011` passed these cases under it as
mode 11, and none of the fragment-split runs has it.

The first runs on main with the vertex split default are the both-splits runs
of section 6's introduction. In the gl_test set 47 passes and 182 still fails
checks 2 and 4, as 6.2 predicts. In the sweep the `mod`, `smoothstep`, `log`,
`refract`, `loops`, `unary_operator` and `vector_subscript` vertex cases
pass, and the vertex groups below fail (beside Cause 1's `matrix.mul`). That
sweep's image reads no level (`level=n/a`), so a level does not sort them:
- `sequence.side_effects` vec4 vertex: without the split they fail in the
  targeted slice and pass in the fragment-split sweep, so one sweep with the
  split cannot tell a gap of the split from the boot's state.
- `geometric.faceforward.highp_vec3_vertex`: it fails in both dEQP runs without
  the split as well. `faceforward` computes a dot product in either stage,
  which the vertex split does not rewrite, so this case may be Cause 1's.
- `angle_and_trigonometry.acos` highp and mediump vec4 vertex: they pass in
  both dEQP runs without the split and fail with it, the only vertex cases that
  do. Whether the split's rewrite of these programs is wrong or the boot
  differs is not read.

The mode-11 A/B of `vs-split-session` (the vertex z/w split, mode 11, against
the default image) has no slice in this tree: no directory under
`tools/cts/log/` and no commit subject names it, and the handoff's records were
not given to this change. So no outcome of that session is stated here and no
figure of it is copied. What the tree holds on the same A/B is
`dk-residual-1011` (6.9: mode 11 against mode 4, class V passes under mode 11)
and, since the split is the ST default, the both-splits runs. Those say: the
vertex split clears the alpha excess (gl_test 47 passes) and most of class V,
and it does not clear gl_test 182, `sequence.side_effects` vec4 vertex,
`faceforward.highp_vec3_vertex` and the `acos` vec4 vertex cases. Correction to
6.9: it lists `faceforward` among the cases that passed under mode 11; the
both-splits sweep fails `faceforward.highp_vec3_vertex` with the split on. When
the session's slices land, read them against this paragraph; if they show the
split fixing one of the three groups, move that group out of the draft below.

The mode-4 against default A/B (item `mode4-session`) is the other A/B of the
vertex split. Both images were built from one origin/main commit with
`CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y`: the default image (fragment and
vertex split) and one with `CONFIG_DEQP_MP2_LANE_Z_MODE=4` (fragment split on,
vertex split off, literals in the constant file). They ran the class V shards
of `vs-split-session` (46, 47, 48, 55, 59, 76-80), one boot each. Slices, under
`tools/cts/log/`:
- `2026-12-24-mp2-gles2-e52a3708-mode4-default` (default image);
- `2026-12-24-mp2-gles2-e52a3708-mode4` (mode 4);
- `2026-12-24-mp2-gles2-e52a3708-mode4-default3` (default image again on
  shards 76 and 77, whose first default boot read low and mode 4's high): no
  case fails.

What the vertex split does, read from the three `cases.tsv`:
- It fixes the `_vertex` cases that fail under mode 4 on high boots and pass on
  the default image: `mod` vec3 and vec4, `smoothstep`, `refract` vec4_float
  and the `vector_subscript` vec3_direct, vec3_static_subscript,
  vec4_component, vec4_direct and vec4_static_subscript
  `*_write_direct_read_vertex` cases. This is the lane z/w `mul`/`mad` fault of
  Cause 2, and the split answers it. On the low boots (46, 78) mode 4 fails no
  `_vertex` case.
- It causes no vertex failure: no `_vertex` case fails on the default image
  and passes under mode 4.
- These `_vertex` cases fail on both images, with their `_fragment` twins:
  `matrix.mul.dynamic_*_vec4_mat4_vertex` (highp, mediump, lowp),
  `faceforward` highp and mediump vec3, and `refract` highp and mediump
  vec3_float. The split does not touch them, so they are not the `mul`/`mad`
  fault; they belong to Cause 1 (dp3/dp4), which the draft above names.
- The slices hold no `sequence.side_effects`, `acos` or gl_test 182 case, so
  the three groups left open above are not read by this A/B; they stay under
  Cause 2's draft.
- The fragment-only differences between the images (`vector_subscript`
  `*_write_direct_read_fragment`: vec3_static_subscript, vec4_direct and
  vec4_dynamic_subscript fail only under mode 4, vec3_dynamic_loop_subscript
  only on the default image) are not the vertex split: one boot each, and mode
  4 also moves the integer literals. The several-boot run of shard 47 (slice
  `tools/cts/log/2026-12-25-mp2-gles2-769b7a3c-shard47-boots`) read every boot
  at level `exact` and no case fails, so it cannot separate the boot's part
  from the integer-literal part: with the flop reset on the per-boot gain is
  gone. The mode-7 rerun slice
  `tools/cts/log/2026-12-23-mp2-gles2-27e77735-rerun-mode7`, where no case
  fails either, points the same way. To separate them, repeat it on a build
  with the flop reset off.

Title: `DK (GC8000): gl_test 182 and the sequence.side_effects, acos vec4 vertex dEQP cases still fail with the ST vertex split (default since 326b51bdf)`

Body: The vertex split (mode 11's rewrite) is the ST default, so it is not a
candidate fix any more; the alpha excess (lane w) of gl_test 47 is fixed by
it (`tools/cts/log/2026-12-23-mp2-gltest-f9385cb3`), and `mod`, `smoothstep`,
`log`, `refract`, `loops`, `unary_operator` and `vector_subscript` vertex cases
pass with it (`tools/cts/log/2026-12-23-mp2-gles2-7d917455-shards*`, whose
image reads no level). Still failing under it in the same slices: gl_test 182
(checks 2 and 4, values change between runs), `sequence.side_effects` vec4
vertex, and `acos` highp and mediump vec4 vertex, which pass without the split.
`faceforward.highp_vec3_vertex` and the other `_vertex` cases that fail
on both images of the mode-4 A/B are Cause 1's (their dot products are not
rewritten). The mode-4 A/B
(`tools/cts/log/2026-12-24-mp2-gles2-e52a3708-mode4` and `-mode4-default`)
shows the split fixing other `_vertex` cases (`mod`, `smoothstep`, `refract`
vec4_float, `vector_subscript`) and causing none; it does not read the groups
above. Next: list the vertex programs of gl_test
182, of `sequence.side_effects.highp_vec4_vertex` and of
`angle_and_trigonometry.acos.highp_vec4_vertex` under the ST default and look
for a lane z or w write the split leaves (an output register is left as it
was, 6.9) or a rewrite that changes a value; run them with the level
reading over several boots (`-DCONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y`); then
sort what fails by level and by lane. The `matrix.mul` vec4 * mat4 vertex
cases are Cause 1's. See `docs/notes/stm32mp257f-dk-lane-z.md` 6.2, 6.9 and
6.10.

**Cause 3: a compiler regression, not a board cause.**
`shaders.random.exponential.fragment.66` failed to link (the varying-row plan
of the link, the same Fail as on the X2) until `1c08f3451` fixed it. Before
that change the case is Fail with "Failed to compile shader" in
`tools/cts/log/2026-12-22-mp2-gles2-f2538b20-shards092-114/cases.tsv`
(shard 98, its `shard-0098.log` has the link message); after it, the case is
Pass in `tools/cts/log/2026-12-23-mp2-gles2-7d917455-shards092-114/cases.tsv`.
It is not a DK cause, so the draft below is for a general issue (not the
DK's), to be posted and closed by that commit.

Title: `vivante: a fragment shader whose own varying packing shares a row the vertex shader keeps apart failed to link (random.exponential.fragment.66)`

Body: `dEQP-GLES2.functional.shaders.random.exponential.fragment.66` failed
online-shaderc link on the Vivante path with "fragment varying 'q' is in lane 1
of its input row, but the vertex shader writes it in lane 0 of register 2 (the
varying rows of the two stages differ)". It failed on the DK
(`tools/cts/log/2026-12-22-mp2-gles2-f2538b20-shards092-114`, shard 98) and was
predicted to fail on the i.MX8MP / Armadillo-X2 too (plan #300). Cause:
`VivRows::of_link` found the fragment's varyings each in a vertex row of its
own and returned NONE, which to a fragment compile means "pack what you read by
yourself"; the recompile gave the same shared row and the link refused the pair
(`docs/notes/gc-varying-packing.md`). Fixed by `1c08f3451` (the plan is written
out one row per varying unless the fragment's own packing is that layout too);
the case passes in `tools/cts/log/2026-12-23-mp2-gles2-7d917455-shards092-114`.
Pinned on the host by `tests/vivante_es2_varying_lanes.rs`. Nothing is left
open except posting and closing; the same cause explains the case on the X2.
See `docs/notes/stm32mp257f-dk-lane-z.md` 6.10.

### 6.11 Knob mode 12: dot products as a mul/mad chain (`dp-mul-mad`, r1-h1-knob)

Lane-z knob mode 12 (`LANE_Z_DP_MUL_MAD`, debug name `dp-mul-mad`,
`src/core/gpu/vivante/knobs_lane_z.rs`) is a test mode for the R1 group of
6.10 (the fragment `dot`, `length`, `distance` and `vec4 * mat4` cases). It
is mode 11 (mode 4's literal placement, the fragment split and the vertex
split of 6.8 and 6.9, on any row) and one more rewrite. The earlier
dot-product split, mode 10 (`fs-dp-split`), moves the destination of a `dp3`
or `dp4` to a scratch lane and copies it back; r1-study's finding (H1) is
that this cannot help, because a `dp3`/`dp4` multiplies the z and w lanes of
its sources in the ALU's own lanes z and w whatever lanes it writes. Mode 12
therefore leaves no `dp3` or `dp4` in the shader at all.

What it changes, in either stage:

- Every `dp3` and `dp4` becomes a chain of `mul` and `mad` in lane x of the
  splits' spare register `T` (the first register above the allocator's
  count): one source lane per line, from the highest lane down, then one
  `mov` of `T.x` into every lane the dot product wrote. This is how Mesa
  etnaviv gets the R1 shaders: it folds the constant ones and computes
  `vec4 * mat4` as a `mul`/`mad` chain, highest component first, and emits no
  dot product for them.
- A `dp2` stays as it is: it reads and writes lanes x and y only.
- The destination, saturate, rounding, source modifiers and an immediate
  source are carried as they were, and the scratch lines come first, so a
  source that is the destination is read whole before the copy.
- A shader that has such a dot product needs one more temporary; if it is
  already at the limit it is refused (`OutOfRegisters`), as under modes 4
  and 11.
- Because the lowering sees every `dp3`/`dp4`, it also covers the
  `faceforward` and `refract` fragment programs, whose dot product the
  `mul`/`mad` splits do not reach (`tests/vivante_lane_z_r1_lowering.rs`
  pins that none is left in them).

The code path:

- `shaderc::online::codegen` (`src/shaderc/online/codegen.rs`) asks
  `vivante::knobs_lane_z::dp_mul_mad()` (`dp_mul_mad_for(mode)`: true for
  mode 12 only, no profile does it). It then allocates five instructions of
  room per instruction (`DP_MUL_MAD_LINES`) instead of three, and runs the
  lowering last, after the fragment `mul`/`mad` split, the dot-product split
  and the vertex split, so it touches no instruction they touched.
- `shaderc::online::vivante::dp_split::lower_dp_encoded`
  (`src/shaderc/online/vivante/dp_split.rs`) does the rewrite on the encoded
  words, with `expand_mul_mad` building one dot product's lines,
  `dp_lanes_lowered` naming the lanes, and branch targets and the back-edge
  list moved with the instructions. The temporary is counted once, whichever
  splits ran.

Selecting it:

- the library's test knob `gc_debug_set_lane_z_literals(12)`
  (`test-knobs`); the default is the profile's (mode 0), which keeps its dot
  products;
- a dEQP image: `-DCONFIG_DEQP_MP2_LANE_Z_MODE=12` (needs
  `DEQP_TEST_KNOBS`; the symbol accepts 0-13 in both of its menus,
  `driver/samples/zephyr/deqp/Kconfig`);
- the gl_test image's lane-z A/B (`CONFIG_GL_TEST_MP2_LANE_Z_AB`) has no
  arm for mode 12 (its arms are 0, 5, 6, 8, 9, 10, 11, 13 and 7); a gl_test
  session that wants it calls the setter itself.

Pinned in `tests/vivante_lane_z_r1_lowering.rs`. Board sessions
`dk-mode12-session` and the later residual sessions of plan #443 hold what
the mode did on the DK; their slice directories are the record, not this
note.

### 6.12 Knob mode 13: the vertex split takes the output registers (`vs-out-split`)

Lane-z knob mode 13 (`LANE_Z_VS_OUT_SPLIT`, debug name `vs-out-split`) is
mode 11 (6.9) with one difference: the vertex split no longer leaves the
shader's output registers alone. Mode 11 and the ST default keep a vertex
`mul` or `mad` that writes an output (the position, the point size, a
varying) as it was, because the outputs' z and w are what the rasteriser
and the varyings read. Mode 13 treats them like temporaries, so no vertex
`mul` or `mad` writes lane z or w of any register: the lanes are computed in
x and y of the spare temporary and a `mov` copies them into the output's z
and w, so every value is kept.

Why: `vs-fsat-study` (plan #443) found that the wrong vertex values of the
DK's gl_test case 182 (`fsat`), which change from boot to boot, come from
vertex `mul`/`mad` writes to lanes z and w of an output register, the case
mode 11 leaves. On the host, case 182's folded vertex shader goes from one
`mad r1.xyzw` to `mad T.xy`, `mad r1.xy` and `mov r1.zw`; each split shader
uses one more temporary. The saturate lowering itself is not touched.

The code path:

- `vivante::knobs_lane_z::vs_out_split()` (`vs_out_split_for(mode)`: true
  for mode 13 only). `vs_zw_split_for` answers true for mode 13 as for 11 and
  12, so the vertex split runs; `src/shaderc/online/codegen.rs` then calls
  `shaderc::online::vivante::vs_split::split_vs_encoded` with
  `Outputs::default()` (no output registers) instead of
  `Outputs::of(abi_outputs(..))` (the outputs, in the registers the allocator
  placed them in). `temporary_writes` in `vs_split.rs` decides which writes
  count as a temporary's; with no outputs given, all do.
- Mode 13 is mode 11's literal placement and both splits, plus this; it
  writes no other state. Its compile-cache key differs from mode 11's: the
  lane-z field of the key is four bits (bits 3-6 of `switches`, so keys 9-15
  are free for later modes), and bit 7 is still the colour-output knob.
- It was the ST profile's default from `c8a66147d` (6.12a) until 6.14; on
  the A/B image mode 13 still means mode 4's placement and no lowering.

Selecting it:

- `gc_debug_set_lane_z_literals(13)` (`test-knobs`);
- a dEQP image: `-DCONFIG_DEQP_MP2_LANE_Z_MODE=13`;
- the gl_test lane-z A/B has a `vs-out-split` arm (mode 13, in the order
  0, 5, 6, 0, 8, 0, 9, 0, 10, 0, 11, 0, 13, 0, 7, 0, after mode 11 and before
  the flop reset), printed as `vs-out-split rc R13` on the summary line
  (`driver/tools/pvrlab/gl_test.c`, `CONFIG_GL_TEST_MP2_LANE_Z_AB`).

Pinned in `tests/vivante_lane_z_vs_out_split.rs`.

### 6.12a The ST defaults of modes 12 and 13 (`mode12-default`, `vs-out-default`)

Both defaults are withdrawn (6.14): `dp_mul_mad` and `vs_out_zw_split` are
false on every row. This section is their history.

With these two changes the ST row (`GCNANOULTRA31_VIP2_ST`) compiled by
default as modes 12 and 13 together: its own literal placement (mode 2's),
the fragment and vertex splits of 6.8 and 6.9, the vertex split over every register, outputs
included (6.12), and then the dp3/dp4 lowering of 6.11 in both stages. The
GC7000UL (i.MX8MP, i.MX8MN) keeps its old compile word for word; its profile
answers false to both.

- `mode12-default` (commit `a40822e0c`, `ChipProfile::dp_mul_mad`). Cause:
  a `dp3`/`dp4` multiplies the z and w lanes of its sources in the ALU's own
  lanes z and w whatever lane it writes (r1-study H1), so no split of its
  destination clears the R1 fragment cases (`dot`, `length`, `distance`,
  `vec4 * mat4`, and `faceforward`/`refract`, whose dot product the
  `mul`/`mad` splits do not reach). Design: a profile bit that makes
  `knobs_lane_z::dp_mul_mad_for` follow the profile under mode 0; codegen
  already asked it in both stages. Board evidence: session `dk-mode12-session`,
  cited in the code as `tools/cts/log/2026-12-23-mp2-gles2-32cf2fe3-mode12` (no
  directory of that name is in the tree), and session `mode12-session`, slices
  `tools/cts/log/2026-12-25-mp2-gles2-769b7a3c-mode12` and
  `tools/cts/log/2026-12-25-mp2-gles2-769b7a3c-mode12-default` (6.10).
- `vs-out-default` (commit `c8a66147d`, `ChipProfile::vs_out_zw_split`).
  Cause: gl_test case 182's vertex saturate reads wrong and changes per boot
  because a vertex `mul`/`mad` writes lane z or w of an output (varying)
  register, the one case the mode-11 default left alone (`vs-fsat-study`).
  Design: a profile bit that makes `vs_out_split_for` follow the profile
  under mode 0, so codegen hands the vertex split no output registers. Board
  evidence: session `dk-mode13-session`, slices
  `tools/cts/log/2026-12-24-mp2-gltest-d19a6da4-mode13` (case 182) and
  `tools/cts/log/2026-12-24-mp2-gles2-d19a6da4-mode13` (the vertex cases, the
  `sequence.side_effects` vec4 ones included).
- Modes 12 and 13 stay A/B modes. `dp_mul_mad_for` is false for the literal
  arms 1-3 and modes 4, 10, 11 and 13; `vs_out_split_for` is false for 1-3,
  4, 10, 11 and 12. So an image built with mode 11, 12 or 13 differs from
  the default: mode 12 has mode 4's literal placement and the lowering, mode
  13 has mode 4's placement and the output split but no lowering, and the
  default has mode 2's placement and both. The combination of the default
  had not run on the board when it landed; read the results of an image
  from a main with both commits as that run, not as either session's.
- Tests: `tests/vivante_st_r1_default.rs` and
  `tests/vivante_st_vs_out_split_default.rs` (rows `vivante-st` and
  `gpu-vivante`).

Building an A/B image: a dEQP image takes
`-DCONFIG_DEQP_MP2_LANE_Z_MODE=12` or `=13` (with `DEQP_TEST_KNOBS`), against
the default image. The gl_test image's lane-z A/B
(`CONFIG_GL_TEST_MP2_LANE_Z_AB`) has the mode-13 arm (`vs-out-split`) and
no mode-12 arm.

Per-boot level variance and the "regressions" after the vertex split: the
lane-z level of a boot changes from power-on to power-on (section 5). The
`sequence.side_effects` vec4 vertex cases and
`refract.highp_vec4_float_fragment` failed in the first sweep after the vertex
split (slices `tools/cts/log/2026-12-23-mp2-gles2-7d917455-shards*`) and had
passed in the sweep before it
(`tools/cts/log/2026-12-22-mp2-gles2-f2538b20-shards*`); that is the level of
the boot that ran them, not a compile change (host studies `vs-regress-study`,
`refract-vec4-study`). The default image's `lane-z level=` line
(`deqp-level-print`, `driver/samples/zephyr/deqp/Kconfig`) prints the boot's
level before the first case so each shard's result can be read against it.

### 6.13 Issue texts

Texts for a person to post; agents do not run `gh`. They name code changes and
slice directories, no counts or scores; the figures are in the slices. The new
issues are the drafts of 6.10 (Cause 1, Cause 2, Cause 3). Mode 12's board run
(`mode12-session`, slices
`tools/cts/log/2026-12-25-mp2-gles2-769b7a3c-mode12` and
`tools/cts/log/2026-12-25-mp2-gles2-769b7a3c-mode12-default`) and the shard 47
boots (`tools/cts/log/2026-12-25-mp2-gles2-769b7a3c-shard47-boots`) did not
answer Cause 1: see 6.10.

Comment for #1281 (STM32MP257F-DK):

> The DK's own dEQP-GLES2 and gl_test failures are traced, and the lane-z
> f20-immediate hypothesis of P9 is refuted by a board A/B: the ST constant-file
> literal gate (`4bba247ee`) changes nothing; the excess differs per power-on.
> Landed on origin/main: the gate (`4bba247ee`), the ST row's line width range
> 1..16 with the glLineWidth clamp (`67910ff41`, board record
> `20261125-1540-q11-*`), the fragment z/w split as the ST default
> (`87ac0838c`) and the vertex z/w split (`326b51bdf`), the varying-row fix
> `1c08f3451`. Confirming runs, as slice directories under `tools/cts/log/`:
> `2026-12-22-mp2-gles2-f2538b20-shards000-022` .. `-shards115-137` and
> `2026-12-22-mp2-gltest-f2538b20`; `2026-12-23-mp2-gles2-7d917455-shards000-022` ..
> `-shards115-137`; `2026-12-23-mp2-gltest-f1a37b23` with
> `2026-12-23-mp2-gles2-f1a37b23-shards062-086-116-117`;
> `2026-12-24-mp2-gles2-e52a3708-mode4`, `-mode4-default`, `-mode4-default3`.
> What remains: Cause 1 (dp3/dp4 products of source lanes z and w; mode 12 is
> the candidate; its A/B with the flop reset on passed on both
> images, slices `2026-12-25-mp2-gles2-769b7a3c-mode12` and `2026-12-25-mp2-gles2-769b7a3c-mode12-default`, so it
> needs a run with the flop reset off) and Cause 2 (gl_test 182 and the
> `sequence.side_effects`, `acos` vec4 vertex cases under the vertex split);
> Cause 3 (the varying-row link failure) is fixed. Open issues are the drafts
> in `docs/notes/stm32mp257f-dk-lane-z.md` 6.10. Per-boot state is not
> controllable from a task machine (6.6).

Comment for #7 (stage 5, more boards):

> STM32MP257F-DK (Vivante GCNANOULTRA31_VIP2, `gpu-vivante` with
> `vivante-st`): gl_test and dEQP-GLES2 run on the board from origin/main images
> with no hang and no refusal; the whole 138-shard sweeps are the slice
> directories `2026-12-30-mp2-gles2-7abb37b1-shards000-022` to
> `2026-12-30-mp2-gles2-7abb37b1-shards115-137`,
> `2026-12-22-mp2-gles2-f2538b20-shards000-022` to `-shards115-137` and
> `2026-12-23-mp2-gles2-7d917455-shards000-022` to `-shards115-137` under
> `tools/cts/log/`. The DK-only
> failures are not the P9 f20-immediate cause: the lane-z gain is a per-boot state,
> answered in part by the ST row's fragment and vertex z/w splits
> (`87ac0838c`, `326b51bdf`). Remaining causes: dot products over lanes z/w
> (Cause 1), the vertex `mul`/`mad` cases left under the split (Cause 2); the
> link failure of `random.exponential.fragment.66` was a general compiler
> regression, fixed by `1c08f3451` (Cause 3). Next on the DK: P8 display, P10
> boot from storage, glmark2. Details and issue drafts:
> `docs/notes/stm32mp257f-dk-lane-z.md` 6.10 and 6.13.

### 6.14 The lowerings after the flop reset: which stay, and why

The four lowerings of 6.8 to 6.12a were added against wrong values in lanes z
and w while the GPU came up without galcore's PPU flop-reset job. Since
`63cd4bafb` the ring init runs that job by default
(`CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET`), so each lowering was asked again
whether it is needed for right results and, if not, whether it is worth its
time.

**Right results: none of the four is needed.** Knob mode 2 turns all four off
and keeps the float literals in the constant file. With the flop reset on, the
whole dEQP-GLES2 list ran under it, each shard in one of the slices
`tools/cts/log/2026-12-29-mp2-gles2-f521b3ae-splitsoff`, `-splitsoff-000-041`,
`-splitsoff-042-092` and `-splitsoff-093-137`: no case has another status than
in the default build's slices `2026-12-26-mp2-gles2-c8a66147-shards000-022` ..
`-shards115-137`. gl_test 6, 11, 47, 182 and 189 pass under it on every boot
(`tools/cts/log/2026-12-30-mp2-gltest-b59d5578-splitsoff`). All of these are
warm boots from ST's Linux; no boot after a real power-off was run (6.6).

**Speed decides.** The evidence is glmark2 on the board, one image a mode, each
boot with mode 0 beside it: the ladder on terrain and refract
(`tools/cts/log/2026-12-30-mp2-glmark2-60ad6e9c-lanez-ladder-1`, `-2`, `-3`,
`-4`, `-11`, `-12` and `-13`) and all scenes for the vertex split
(`tools/cts/log/2026-12-30-mp2-glmark2-08ae0984-vssplit-4` and
`-vssplit-11`).

| field | now | why |
| --- | --- | --- |
| `fs_mul_zw_split` | true | mode 3 to 4: terrain gains much more than refract loses |
| `vs_mul_zw_split` | true | mode 4 to 11: terrain gains, refract loses; the geometric mean over the scenes of the frame-time ratio of mode 11 to mode 4 is below 1, in each pair of boots too. Nearly every other scene is held by the display's refresh and does not move |
| `dp_mul_mad` | false | mode 11 to 12: both scenes get slower |
| `vs_out_zw_split` | false | mode 11 to 13: both scenes get slower |

So mode 0 on the ST row is mode 11 with one difference: the integer literals of
the wide-mask sites stay s20 immediates, where mode 11 reads them from the
constant file. The ladder shows no effect of that placement (mode 2 to 3). This
exact combination was not one of the measured images.

What the choice rests on, and what it does not:

- Why the fragment split makes terrain faster is not known. The number of
  instructions does not explain it: the split makes a program longer, and the
  host study's prediction from instruction counts was refuted by the ladder.
  What is left is a hypothesis: that a fragment `mul` or `mad` which writes
  lane z or w costs extra on this core. No run has tested it by itself.
- Terrain's time without the splits (mode 3) changes between boots, so
  the size of the fragment split's gain is uncertain; its sign is not. Refract
  at mode 11 has two levels between boots.
- The vertex split costs GPU cycles in scenes with much vertex work that the
  display's refresh hides. A measurement without that bound could change its
  answer.
- Right results on the DK now rest on the flop reset alone. An image built with
  `CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET=n` compiles dot products and vertex
  outputs that 6.10 and 6.12 found wrong without the job.

The lowering passes and all knob modes stay, so each step can be measured
again. Tests: `tests/vivante_st_zw_split_default.rs`,
`tests/vivante_st_vs_split_default.rs`, `tests/vivante_st_r1_default.rs` and
`tests/vivante_st_vs_out_split_default.rs`.

## 7. Stale wording

The Q11 row of `docs/notes/pre-study-stm32mp257f-dk.md` no longer calls the
ST row's line width range and the clamp "a follow-up, not this row": commit
`190b1889e` reworded it to say both landed, the range `[1.0, 16.0]` measured
in record `20261125-1540-q11-*` and the clamp in
`programmed_line_width` (`src/vivante/backend.rs`), with
`glGetFloatv(GL_LINE_WIDTH)` keeping the width as set. This note needs no
change for it.

"pending Q11" stands in two notes, both as history:
`docs/notes/stm32mp257f-dk-p9.md` (P9's record of the exclude file as it
was then; plan #405 holds that note) and `docs/notes/vivante-st-line-width.md`
(the option study written before the decision). The exclude file itself,
`tools/cts/mp2-deqp-gles2-exclude.txt`, now excludes no case, so its former
Q11 names run in the whole sweeps (since
`tools/cts/log/2026-12-22-mp2-gles2-f2538b20-shards000-022` ..
`-shards115-137`). `README.md` and `ROADMAP.md` do not say
it.

## 8. Evidence in the tree

- `tools/cts/log/2026-12-30-mp2-gles2-7abb37b1-shards000-022`,
  `...-shards023-045`, `...-shards046-068`,
  `2026-12-30-mp2-gles2-7abb37b1-shards069-091`, `...-shards092-114`,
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
`line_width_range` 1..16 with the glLineWidth clamp (`67910ff41`), are in every
image below. The board-confirm session (section 2) has no slice. The slices are
under `tools/cts/log/`; the figures and the image's commit are in each slice's
`README.md` and `cases.tsv`, or in the message of the commit that added the
slice (`git log -- <slice>`), and are not copied here.

| run | slices | what it showed |
| --- | --- | --- |
| gl_test set, before the fragment split | `2026-12-13-mp2-gltest-7abb37b1` | the constant-file gate alone fixes nothing: 6, 11, 47, 182 and 189 fail in both runs |
| gl_test set, before the fragment split | `2026-12-15-mp2-gltest-2f540d98` | 47, 182, 189 and 192 fail in both runs; 6 and 11 follow the boot (fail in one run, pass in the other) |
| dEQP-GLES2, whole list in six parts, before the fragment split | `2026-12-30-mp2-gles2-7abb37b1-shards000-022`, `2026-12-30-mp2-gles2-7abb37b1-shards023-045`, `2026-12-30-mp2-gles2-7abb37b1-shards046-068`, `2026-12-30-mp2-gles2-7abb37b1-shards069-091`, `2026-12-30-mp2-gles2-7abb37b1-shards092-114`, `2026-12-30-mp2-gles2-7abb37b1-shards115-137` | the colour `texture.*` groups, `fbo.render`, `fragment_ops.interaction.basic_shader` and the `shaders.*` arithmetic still fail with the gate alone (6.7) |
| dEQP-GLES2, before the fragment split, no slice for shards 115-137 (the `texture.*` groups) | `2026-12-15-mp2-gles2-2f540d98-shards000-022`, `2026-12-15-mp2-gles2-2f540d98-shards023-045`, `2026-12-15-mp2-gles2-2f540d98-shards046-068`, `2026-12-23-mp2-gles2-2f540d98-shards069-091`, `2026-12-23-mp2-gles2-2f540d98-shards092-114` | the same `fbo.render`, `fragment_ops.interaction.basic_shader` and `shaders.*` classes fail |
| gl_test 6, 11, 47, 182, 189 alone, after the fragment split | `2026-12-23-mp2-gltest-f1a37b23` | 6, 11 and 189 pass, 47 and 182 fail in both boots (6.2); no boot level recorded |
| dEQP-GLES2, `shaders.operator` (shards 62..86) and `texture.filtering.2d` (116, 117), after the fragment split | `2026-12-23-mp2-gles2-f1a37b23-shards062-086-116-117` | the texture cases pass; the Fail cases are the vertex cases of Cause 2 and the `faceforward` and `refract` cases (6.10); the boot level of each shard is the `level` column of `times.tsv` |
| dEQP-GLES2, whole list in six parts, after the fragment split | `2026-12-22-mp2-gles2-f2538b20-shards000-022` .. `-shards115-137` | only `shaders.*` cases fail, sorted in 6.10; no level reading |

The raw records are host-local (gitignored, `records/stm32mp257f-dk/`); those
of the two targeted runs (gl_test 6, 11, 47, 182, 189 alone; shards 62..86, 116
and 117) were lost when the working copy was rebuilt, and their slices hold the
redacted consoles.
