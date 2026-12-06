<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Bring-up record: STM32MP257F-DK, the first triangle

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `dc6c9b99`, `a2d1b144`, `979256b1`, `f807c680`, `f807c840`, `a8cfe406`, `af17c0c8aa2a`, `6c5b8a70`, `d1fa271c`, `2a5b1d12`, `eb893db3`, `e0ee66cb`, `9e520020`, `3a1fe755`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

The STM32MP257F-DK's board runs in order (return trial, GPU power and
identity, `gc_fence`, `gc_clear`, `gc_triangle`, `gl_test` case 1): each
step's expected lines, the board verdicts with their records, and the
findings (the watchdog catch, GPU 0x8000/0x6205 customer 0x15, the
supply-fault guide keyed on BL2's reset reason).

Opened 2026-11-12 from the host-side studies, main `fb51ce43` (plan #349,
roadmap stage 5, issues #7 and #1281; the pre-study's rows P6 and P7,
`docs/notes/pre-study-stm32mp257f-dk.md:902-903`). **All eight steps have
run on the board** (steps 1-6 on 2026-11-21, steps 7-8 on 2026-11-23;
steps 1, 2 and 4-6 re-run on 2026-12-03 at `084c39fd`; "Board verdicts" below), but `tools/cts/log/` has no DK
directory at this tip. Every value in the step sections is marked
*expected* (a host source gives it) or *derived* (a study's reasoning, cited);
a board item replaces a step's line in "Board verdicts" with the reading,
and a result is its slice under `tools/cts/log/`. This note keeps the
current state only — no per-session log (CLAUDE.md); the run records are the
runner's (`records/…/INDEX.txt`).

The port itself is settled by the pre-study: the same Rust Vivante kernel side
extends to this GPU (`driver/docs/vivante-kernel-rust.md`, "The STM32MP257F-DK's
GC8000", `:314-364`), the identity row is `DB_STM32MP257F`
(`driver/rust/src/gpu/vivante/hw.rs:107-135`), the power is SCMI over OP-TEE
then the RCC (`driver/rust/src/soc/stm32mp2/power.rs:8-16`, `rcc.rs:31-38`),
the board layer is `driver/zephyr/lib/board/stm32mp2/`, and the runner is
`tools/board-stm32mp2.sh`. What is open is only what the board must answer —
this note's steps are ordered to answer it.

## The run order

The pre-study's board order (sections 6 and 8, rows P6/P7): the return before
any GPU step (`docs/notes/pre-study-stm32mp257f-dk.md:775-779`), then power
and identity from our image (`:780-794`), then the old Vivante order
`gc_fence`, `gc_clear`, `gc_triangle`, then the GL step
(`:795-799`, after `docs/notes/imx8mp-gc-bringup.md:131-135`).

| step | image | runner call | done when |
| --- | --- | --- | --- |
| 1 return trial, ends | `mp2_hello` | `MP2_NO_WATCHDOG=1 tools/board-stm32mp2.sh run <img> <logdir> mp2_hello` | banner, `mp2: mp2_hello done: PSCI SYSTEM_RESET at <n> ms`, board back in ST's Linux: `verdict=done rc=0` |
| 2 return trial, hangs on purpose | `mp2_hello` with `CONFIG_MP2_HELLO_HANG=y` | `MP2_NO_WATCHDOG=1 … run --expect-watchdog <img> <logdir> mp2_hello_hang` | banner + hang line, no PSCI line, back over ssh: `verdict=watchdog_reset rc=0` |
| 3 layer + watchdog | `mp2_identify` | `… run … mp2_identify` | `gc_wdog_arm: armed …`, `mp2_identify: PASS: …`, `verdict=done` |
| 4 power + identity | `mp2_gpu` | `… run … mp2_gpu` | `mp2_gpu: verdict PASS model=0x8000 rev=0x6205 … intr=ok idle=ok` |
| 5 fence | `gc_fence` | `… run … gc_fence` | `gc_fence: fence 1 irqs 1 …`, `gc_fence: PASS` |
| 6 clear | `gc_clear` | `… run … gc_clear` | `gc_clear: 256x128 wrong pixels 0 …`, `gc_clear: PASS` |
| 7 triangle | `gc_triangle` | `… run … gc_triangle` | the five check lines, `gc_triangle: PASS (0 failing checks)` |
| 8 GL case 1 | `gl_test` with `CONFIG_GL_TEST_MP2_SET_HEAD=y` | `… run … gl_test_case1` | `gl_test: case 1 uniform: PASS`, `gl_test: all: 0 of 1 cases failed` |

`mp2_hello` carries no `gc_wdog_arm: armed` marker (no
`CONFIG_YAKOGL_STM32MP2_WDOG` in its `prj.conf`), so the runner refuses it
without `MP2_NO_WATCHDOG=1`, deliberately (`tools/board-stm32mp2.sh:448-461`,
marker `:191` = `driver/zephyr/lib/board/stm32mp2/stm32mp2_wdog.c:130`). BL2's
IWDG is what resets those runs (pre-study `:255-259`). Steps 3-8 images carry
the marker on their own (`app.conf` `CONFIG_YAKOGL_STM32MP2_WDOG=y`).

Setup once, with no person at U-Boot's prompt: `tools/board-stm32mp2.sh
status`, then `install`. Install writes `preboot=run yako_hook` together with
the `yako_*` variables in one environment write, after printing the exact undo
(the pristine image's `dd` back, or `uninstall`, which deletes `preboot` and
the `yako_*` variables; `tools/board-stm32mp2.sh:1104-1107`). ST's r3.1 U-Boot
has `CONFIG_USE_PREBOOT` (implied by `ARCH_STM32MP`, not unset in
`configs/stm32mp25_defconfig`), so it runs `preboot` before the autoboot and
ST's `bootcmd`; the DK's stock environment has no `preboot`
(dk-linux-baseline: 73 variables, none named `preboot`), so the runner owns
it (`:39-71`). It writes `preboot` only when the environment has none: a
`preboot` of another value is never overwritten or wrapped, and install stops
with `NEEDS A PERSON` (rc 7) before any write (`:717-723`). `bootcmd` stays
ST's and is never written; a `run yako_hook; ` prefix on it is only the
documented fallback a person types for a U-Boot without `USE_PREBOOT`
(`:56-67`). `status` and `run` count either as hooked. `probe` runs the
pre-checks without booting anything (`:15,1339`). Every boot is a one-shot
that U-Boot clears and saves before loading (`:68-71,331`): a boot that does
not return to ST's Linux cuts the board off until a person is there. `yako_hook`
first prints `yakogl-mp2: hook` on every boot, so the console shows it ran
before ST's boot; a boot of the DK that lacks that line means `preboot` did not
run. The start line is `go` after `dcache off; icache off` (`:332`), which is
what step 1's hand-over record reads (below). Before the return trial the
runner-safety-audit gaps are closed by `runner-fixes` (signal-safe undo,
first-use fixes); the board items run after it.

## Step 1-2: the return trial

Console shape (expected; `tools/probes/stm32mp257f_dk/mp2_hello/README.md:21-37`):
`MP2:A EL2`, `MP2:A1`, `MP2:B console up (USART2, polled)`, the
`mp2-handover:` line, the counter and watchdog lines, the Zephyr banner,
`mp2_hello: PASS: counted 5 s in … ms`, then the end line
`mp2: mp2_hello done: PSCI SYSTEM_RESET at … ms`
(`driver/zephyr/lib/board/stm32mp2/stm32mp2.c:156-158`; the runner's end
regex `tools/board-stm32mp2.sh:205`). After it TF-A resets the SoC and the
console shows TF-A, OP-TEE, U-Boot and ST's Linux again — the board answers
ssh from the new boot within `RUN_BOUND + RETURN_BOUND` (120 + 180 s; Linux is
back on the network about 35 s after a reset, #1281, `tools/board-stm32mp2.sh:99-102`).

The `mp2-handover:` line answers the pre-study's Q8 (hand-over state,
pre-study `:823`) and prints `CNTFRQ_EL0`, for which no reading from a CPU
exists yet (Q6, `:479-480`, `:821`). Its format is `stm32mp2.c:38-49`; with the
runner's `go` the expected values are *derived* from TF-A r3.1 / U-Boot r3.1:
EL2, SCTLR M/C/I = 0 (MMU and caches off), `x0 = 0` with `x1` non-null, `x2`
and `x3` indeterminate (`stm32mp2.c:43-45`, restated in commit `073db528`).
`cntfrq` is expected 40 MHz (board-read via U-Boot, expected for the CPU
register, pre-study `:479-480`, Q6 `:821`). `pc` is expected 0xa0000000, the
load address (`tools/board-stm32mp2.sh:189-190`).

Step 2 is the caught hang: the image prints
`mp2_hello: hanging on purpose with interrupts locked, the OP-TEE watchdog must reset`
(`tools/probes/stm32mp257f_dk/mp2_hello/src/main.c:34`) and spins with
interrupts locked, so the layer's 20 s lifetime timer cannot fire
(`stm32mp2.c:28-30,236-252`). BL2 armed the IWDG before hand-over and a hang
resets the board in about 32 s (pre-study `:255-258`); the runner's verdict is
`watchdog_reset` when the banner and the hang line are there, no PSCI line
follows, and Linux answers within `WDOG_BOUND` (120 s)
(`tools/board-stm32mp2.sh:108-121,544-552`). A `psci_reset_before_wdog`,
`no_hang` or `not_back` verdict means the board layer or the runner, not the
board, needs the fix. If the board does not come back, the runner prints
`NEEDS A PERSON` and never retries (`:136-139`): release the board and report
it (plan #322 rule).

### The return trial through the RAM ring (2026-11-24; ramlog, no console: board evidence, not a row)

Item ramlog-trial ran steps 1 and 2 again over ssh only (no console, no
reset line on any farm machine), with the console text meant to come back
through the RAM ring (`MP2_NO_CONSOLE=1 MP2_RAMLOG=1 MP2_NO_WATCHDOG=1`,
`--expect-watchdog` for step 2). Images built at `384dd08d` (on main) with
`-DYAKOGL_WERROR=ON` and
`-DEXTRA_CONF_FILE=tools/probes/stm32mp257f_dk/ramlog_conf/ramlog.conf`
(ring 0xb0100000, 0x10000 bytes); the hang image adds
`-DCONFIG_MP2_HELLO_HANG=y`. Sequence: `status`, `install`, run (a),
run (b), `uninstall`.

| run | record | runner verdict | back after | Linux started |
| --- | --- | --- | --- | --- |
| (a) `mp2_hello` | `20261124-0242-mp2_hello-e47f2db8` | `rc=0 verdict=done … blind boot_verdict=unknown result=none back_after=58s` | 58 s | 27 s after the reboot |
| (b) `mp2_hello_hang` | `20261124-0247-mp2_hello_hang-e00ebc6d` | `rc=0 verdict=done … blind boot_verdict=unknown result=none back_after=76s` | 76 s | 54 s after the reboot |

- **The return held both times, with no person**: the one-shot was taken
  (U-Boot cleared `yako_once`, the runner found it gone), the board came back
  into ST's Linux within the bound, and the runner's cleanup read back.
- **The ring did not come back** (meta `ramlog=missing` in both runs): no
  `/boot/yakogl/ramlog.bin` after either reset, so there is no console text,
  and `dk_verdict.py` had nothing to judge. Run on the empty text, it gives
  `verdict return-trial banner=FAIL psci-reset=FAIL` for (a) and
  `verdict hang-trial banner=FAIL hang-line=FAIL no-psci-reset=FAIL` for (b).
  These are FAILs of missing evidence, not of the board. The ring writer is
  linked into both images (`ramlog_init`, `ramlog_out` in `zephyr.map`). ST's
  r3.1 `ext4fs_write` refuses only `metadata_csum`, which bootfs does not
  have (its features: `has_journal ext_attr resize_inode orphan_file
  filetype extent 64bit flex_bg sparse_super large_file huge_file dir_nlink
  extra_isize`). No pristine-env variable loads near 0xb0100000. Linux has
  `STRICT_DEVMEM=y`, so the ring's RAM cannot be read from Linux afterwards.
  Without U-Boot's console (`yakogl-mp2: ramlog saved` / `… write failed`, or
  neither) it stays open whether the ring was lost in the warm reset (BL2
  initialises the DDR on every boot; the ramlog-study's claim that the
  content survives is a source reading, not a measurement), was overwritten
  before `preboot` ran, or the snippet never matched the magic. The reset
  reason is not in any ring (BL2's line comes before our image in any case).
- **Indirect timing evidence** (*derived*, from meta `t_reboot`, `t_back`,
  `up`): Linux started 27 s later in (b) than in (a). That matches a hang
  reset by the 32 s watchdog against a 5 s run ended by PSCI (about 27 s),
  and not the layer's 20 s lifetime timer (about 15 s). In both runs the old
  Linux was gone 13 s after the reboot.
- End check: `uninstall` reported `stock boot files: unchanged since
  install`; `/boot` is again 25 files with listing digest `dc6c9b99…`, as
  before the session. The `u-boot-env` partition was not byte for byte back
  after `uninstall` (`a2d1b144…` against `979256b1…`): U-Boot's own
  `saveenv` in the hook had changed `api_address` (`f807c680` to
  `f807c840`) and rewritten the inactive copy, and `uninstall` only unsets
  the runner's variables. The pristine 16 KiB that `install` kept (its
  printed undo, the two copies at 0x7c000) were written back with `dd`.
  The partition then read `979256b1…`, and `status` showed copy 1 with CRC
  0x31f3ce39 and flags 0x62 (73 variables) and copy 2 with CRC 0x9aa9c6b4
  and flags 0x61, as before the session.

## Step 3: the layer, OP-TEE's watchdog, the marker

`mp2_identify` arms the `arm,smc-wdt` (SMC fid 0xbc000000, timeout 32 s, a
PET every second until the 20 s lifetime;
`tools/probes/stm32mp257f_dk/mp2_identify/README.md:24-37`). Expected lines
(`README.md:43-62`), key ones:

- `gc_wdog_arm: armed OP-TEE arm,smc-wdt fid 0xbc000000, timeout 32 s, PET every 1000 ms until 20000 ms of uptime` (`stm32mp2_wdog.c:130-133`; the literal the runner checks in the image, `tools/board-stm32mp2.sh:85-88`);
- on refusal: `mp2: OP-TEE watchdog arming FAILED: <command> answered <code> …: resetting now` (`stm32mp2_wdog.c:123-129`) — that is a board-layer fix, not a verdict;
- `mp2_identify: PASS: watchdog armed (32 s), N PETs in … ms`.

Open question this step answers (*derived*, pre-study `:257-258`): Linux's
client calls INIT first and never ENABLE with 0; our probe sends SET_TIMEOUT
then ENABLE without INIT (`mp2_identify/README.md:29-34,67-70`). Whether
OP-TEE accepts that is the board's answer, and the point where the board layer
is fixed if it refuses.

## Step 4: power and identity (mp2_gpu)

Sequence and expected console shape:
`tools/probes/stm32mp257f_dk/mp2_gpu/README.md:10-28,59-93` (all
*expected*, nothing run). The order is galcore's, pinned by host tests
(`power.rs:8-16`: PERFORMANCE domain 1 level read/set/read-back, POWER domain
0 on/read-back, then `RCC_GPUCFGR` gate and reset, then `HI_IDLE_STATE`
(0x004); pre-study `:510-519`, `:605-617`). Lines to read:

- `mp2_gpu: optee smc 0xb2000009 … -> …`: the capability exchange; the reply
  is *derived* as 0x8074 from OP-TEE r3.1's source (pre-study `:540-552`), and
  this run is its confirming read;
- the session to the SCMI pseudo-TA (UUID a8cfe406-d4f5-4a2e-9f8d-a25dc754c099,
  invoke command 4, channel 0; pre-study `:577-604`): whether OP-TEE accepts a
  non-Linux client's `TEE_LOGIN_REE_KERNEL` is open (pre-study `:595-601`) —
  ACCESS_DENIED here is a finding, not a fault;
- every `scmi >` / `scmi <` line is logged before the request is sent, so a
  panic leaves the last request on the console (pre-study `:872-881`,
  `power.rs:24-26`);
- `mp2_gpu: rcc gpucfgr 0x00000002` (gate on, clocks running), `0x00000003`
  (reset held), back to `0x00000002` (`rcc.rs:31-38`; *open question*: the
  reset bit's polarity is unconfirmed from RM0457, `rcc.rs:18-21` — the run
  shows whether the reset then reaches idle);
- `mp2_gpu: identity …: GC8000 rev 0x6205 product 0x80003 …` and the field
  line: model 0x8000, revision 0x6205, product 0x80003, eco 0 were *read*
  under ST's Linux (#1281, pre-study `:132-133`); `streams=16` is the row's
  value (Mesa `st gc_feature_database.h` :4756 and Linux
  `etnaviv_hwdb.c:205`, cited as such at pre-study `:156`, `:379`;
  `hw.rs:110-112,128`); the **customer id has never been read from the board**:
  expected 0x15 from the row (pre-study `:134-135`, Q1 `:816`; the table
  does not match it: `hw.rs:108-109,120`), printed as `customer=0x…` — this run closes
  that part of Q1;
- `mp2_gpu: gpu intr_enbl wrote 0xffffffff read 0xffffffff, then 0`:
  `HI_INTR_ENBL` (0x014, `driver/rust/src/gpu/vivante/regs.rs:53`) must read
  back what was written — the i.MX8MP's aliveness instrument
  (pre-study `:786-792`, `imx8mp-gc-driver-notes.md:98`; the write and
  read-back are `hw.rs:431,435` — the pre-study's `hw.rs:379-383` moved at
  this tip);
- `mp2_gpu: reset: rcc 0x00000003 held, 0x00000002 released; idle 0x7fffffff after 1 reads`: the reset reaches idle (`mp2_gpu/README.md:86-89`);
- `mp2_gpu: verdict PASS model=0x8000 rev=0x6205 product=0x80003 eco=0x0 customer=0x… intr=ok idle=ok`.

Nothing at or above the GPU's offset 0x800 is read from the CPU — the crate
refuses it before the bus (`gc_power_mp2.c:19-20`; the finding it guards:
`driver/docs/vivante-kernel-rust.md:258-263`, two builds that read the
0x800+ state space rebooted the i.MX8MP). Wrong identity is refused with one
`gc_power: REFUSED …` line and a PSCI reset (rule `gc_power_mp2.c:14-15`,
line and reset `:54-59`).

## Step 5: gc_fence — the interrupt route and the fence

The run powers the GPU through the board layer (`driver/samples/zephyr/gc_fence/README.md:34-38`,
`gc_power_mp2.c:9-15`), then connects SPI 183 (INTID 215;
`gc_irq_mp2.c:41-51`, `app.overlay`). After the connect the image prints the
route line (`gc_irq_mp2.c:98-104`):

- **expected `route=ours`**: enable, priority and target read normally,
  because TF-A r3.1's BL31 leaves SPI 183 in group 1, non-secure
  (`plat/st/stm32mp2/bl31_plat_setup.c:151`, cited in commit `073db528`;
  `gc_irq_mp2.c:93-94`). The second line's `expect=1` can still print
  `mismatch`: from non-secure EL1 `GICD_IGROUPRn` may read RAZ, and then the
  pair is `mismatch` + `route=raz` (`gc_irq_mp2.c:11-13,76-90`, commit
  `073db528`'s message). `route=raz` (all of enable/prio/target read 0) means
  **the interrupt is not routed to us** — a group/routing problem in the
  firmware chain, the Q6 open part (pre-study `:821`), not a GPU fault;
  `dist-off`/`cpuif-off`/`disabled`/`other-cpu`/`masked` name the other ways
  (`gc_irq_mp2.c:76-90`).
- the fence itself: `gc_fence: fence 1 irqs 1 elapsed <us> us irq-latency <us> us (completed 1, wait 0)` then `gc_fence: PASS` (`gc_fence/README.md:44-47`). That `irqs 1` is trustworthy because only the interrupt handler moves the counter — a retired fence with `irqs 0` is one retired with no interrupt counted (`gc_fence/README.md:50-58`). A "no interrupt from the GPU" (`route=ours`, `pend=0` after a fence) vs "not routed" (`route=raz`) is exactly what the two lines tell apart (`gc_irq_mp2.c:17-19`).
- before the fence, reset and init print the `gc diag:` read-backs the
  galcore-init-diff study asked for (`hw::DIAG_REGS` in
  `driver/rust/src/gpu/vivante/hw.rs`; reads only, all below 0x800):
  `gc diag: reset-attempt n=<k> 004=<IDLE_STATE> 000=<CLOCK_CONTROL>` on
  every reset attempt, then `gc diag: after-reset 3a8=… 10c=…` and
  `gc diag: after-init 3a8=… 10c=…`. A fence that does not retire is read
  from them first: `3a8` bit 0 = 1 after reset or init is galcore's suspect 1
  (`_ResetGPU` releases the secure-AHB soft reset by writing bit 0 back to 0,
  and `gckHARDWARE_InitializeHardware` writes 0x3A8 = 0x2; our reset never
  clears bit 0 and our init keeps it), an attempt count above 1 or an
  `004` that is not idle shows a reset that settled late, and `10c` is the
  pulse eater galcore programs in both places.
- the idle loop's WAIT delay scales with the devicetree's assumed 800 MHz core clock, never read on this board (`app.overlay:8-13` comment; `driver/docs/vivante-kernel-rust.md:307-309`): latency only, not a fault.

## Step 6: gc_clear — the resolve engine

`gc_clear: 256x128 wrong pixels 0 (clear 1 0, clear 2 0, guard 0)` then
`gc_clear: PASS` (`gc_clear/README.md:46-51`): two clears with different
colours through the **resolve engine** (this family has no BLT engine —
`gcFEATURE_BIT_REG_BltEngine` 0 in both rows, `driver/samples/zephyr/gc_triangle/README.md:60-61`),
every pixel compared, two guard rows must keep their poison
(`driver/samples/zephyr/gc_clear/README.md:16-21`). This is the pre-study's "the first clear reads
back through the resolve engine" (pre-study `:802-803`).

## Step 7: gc_triangle — the three apexes

One Gouraud triangle, red top / green bottom-left / blue bottom-right, into a
256x128 linear target cleared to `0x00102030` with poisoned guard rows
(`gc_triangle/README.md:19-22`). The check is the i.MX8MP's three-apex
read-back (`docs/notes/imx8mp-gc-bringup.md:233-238` — the `gl_triangle_user`
lines: red apex, green left, blue right, window written by GPU, PASS;
pre-study `:803-804`), re-expressed as five named checks
(`gc_triangle/README.md:24-33`: red apex, green left, blue right, outside,
covered within 20% of the triangle's area). Expected shape
(`gc_triangle/README.md:97-106` — the pixels shown there "only show the
shape; they are not a measurement", `:121-122`):

```
gc_triangle: red apex   PASS (… ) = rrggbbaa
gc_triangle: green left PASS (…) = …
gc_triangle: blue right PASS (…) = …
gc_triangle: outside    PASS (background kept outside the box and in the guard rows)
gc_triangle: covered    PASS N pixels (8389..12583 expected)
gc_triangle: PASS (0 failing checks)
```

`gc_clear` passing while `gc_triangle` fails points at the 3D pipe
(`gc_triangle/README.md:13-15`). The record carries which checks failed
(`gc_triangle/README.md:125-134`). This run also exercises the 64 MiB `gpu-reserved`
carveout at 0xfa800000 with the CPU reading back GPU-written memory — the
coherence question Q14 (pre-study `:829`) has no source answer except this
read-back. `CONFIG_GC_TRIANGLE_LINEAR_OUT=y` adds a resolve-engine copy into
a 1280x720 linear scan-out-shaped buffer (`gc_triangle/README.md:54-91`): not needed for
the first run, useful groundwork for the display step (P8,
`docs/notes/stm32mp257f-dk-display.md`).

## Step 8: gl_test case 1 (the gc_gl_triangle step)

Build with `-DCONFIG_GL_TEST_MP2_SET_HEAD=y` so the run is case 1 alone, the
regression set's first case (`gl_test/README.md:141-162`; the set order starts
1, `driver/tools/pvrlab/runner/src/lib.rs:52-55`; the name "uniform",
`lib.rs:773`; the C body "case 1: fragment uniform",
`driver/tools/pvrlab/gl_test.c:1560` — the pre-study's `:1449` citation moved
at this tip). Expected lines: `gl_test: case 1 uniform: PASS` (line shape as
the runner's own tests print it, `lib.rs:901`) and the tally
`gl_test: all: 0 of 1 cases failed` (`gl_test/README.md:14-16`), with the
`yk-record:` line, kind CASE, on the console (`gl_test/README.md:164-171`). The
board conf raises the layer's lifetime to 100 s for gl_test
(`driver/samples/zephyr/gl_test/boards/stm32mp257f_dk_stm32mp257fxx_a35.conf:16`);
anything longer needs the runner's `RUN_BOUND` raised with it
(`gl_test/README.md:169-171`, `tools/board-stm32mp2.sh:206`). The ST profile's
expected differences (the line-width cap, Q11) are P9 work; case 1 is not a
line-width case (`docs/notes/pre-study-stm32mp257f-dk.md:826`; the
gl-regression-study's report is in the plan, not the tree).

Reading the run: the runner's verdict line
(`tools/board-stm32mp2.sh:122-133`) and `boot_verdict` (`:134-135`). The
`result=` field and the `MP2_HOLD_S` hold read the image's final line through
`result_of`, anchored at the line start: `<prog>: PASS: ` / `<prog>: FAIL: `
(`mp2_identify`, `mp2_hello`), `<prog>: PASS` / `<prog>: FAIL (...)` /
`<prog>: FAIL at step N: ...` (`gc_fence`, `gc_clear`, `gc_triangle`),
`mp2_gpu: verdict PASS|FAIL`, and `gl_test: all: N of M cases failed` (0 is
`pass:gl_test`, anything else `fail:gl_test`). Sub-lines (`gc_triangle:
linear: PASS ...`, `gl_test: case 1 ...: PASS`) are not results. The
sample's own last line `gl_test: PASS` matches the generic `<prog>: PASS`
form, so the one-case image read `result=pass:gl_test` even before it
printed a tally (below, "How steps 7-8 were run and judged"; since
`b7236e03` it prints `gl_test: all: <0|1> of 1`); a run that stops
before both reads `result=none`. A FAIL turns the verdict to `failed`.

## When it looks like a hardware fault: supply first

The DK's only supply is its USB-C cable (pre-study `:783-785` — "A result
that looks like a hardware fault is first checked against the supply"): a
brown-out can reboot or stall the board mid-run and reads like a GPU fault.
The discriminator is the boot you did not look at: **capture the console from
BL2**, which the runner already does — the capture starts before the reboot
(`tools/board-stm32mp2.sh:897-898`), so every record's `console.txt`/
`console.raw` holds the new boot's TF-A BL2 lines. ST's TF-A v2.10-r3.1 BL2
for stm32mp2 prints the SoC's reset reason at the start of every boot, as a
`NOTICE` (always on) after the board model and board info
(*confirmed by reading the source*; paths are relative to the tag
`v2.10-stm32mp-r3.1` of github.com/STMicroelectronics/arm-trusted-firmware):

```
Reset reason: <text> (0x<RCC_C1BOOTRSTSCLRR>).<boot>
```

- format: `NOTICE("Reset reason: %s (0x%x).%s\n", reason_str, rstsr, boot_str)`,
  `plat/st/stm32mp2/bl2_plat_setup.c:181-182`; called from BL2 at `:582`
  (function `print_reset_reason`, `:129-183`).
- `0x%x` is the raw `RCC_C1BOOTRSTSCLRR` (offset `0x420`,
  `include/drivers/st/stm32mp25_rcc.h:260`) read at `:132`; the bits are
  `:2289-2309`: `PORRSTF` 0, `BORRSTF` 1, `PADRSTF` 2, `HCSSRSTF` 3,
  `VCORERSTF` 4, `VCPURSTF` 5, `SYSC1RSTF` 6, `SYSC2RSTF` 7,
  `IWDG1SYSRSTF`..`IWDG5SYSRSTF` 8-12, `C1RSTF` 13, `STBYC1RSTF` 20,
  `D1STBYRSTF` 22. `IWDGXSYSRSTF` is the OR of the five IWDG flags (`:2311-2315`).
- `<boot>` is ` Cold boot.` when `RCC_BDCR.RTCCKEN` is 0, else ` Warm boot.`
  (`bl2_plat_setup.c:142-147`): a cold boot means the backup domain lost its
  RTC clock enable, which a real power loss does and a reset does not (an
  inference from the code, not checked on the board).
- the text is chosen in this order (`bl2_plat_setup.c:152-179`):

| `PADRSTF` | first flag found, in this order | text after `Reset reason: ` | class |
| --- | --- | --- | --- |
| set | `PORRSTF` | `Power-on reset (por_rstn)` (`:166`) | power-on / supply |
| set | `BORRSTF` | `Brownout reset (bor_rstn)` (`:168`) | brown-out / supply |
| set | `SYSC2RSTF` or `SYSC1RSTF` | `System reset (SYSRST)` (`:171`) | system reset |
| set | `HCSSRSTF` | `Clock failure on HSE` (`:173`) | clock |
| set | any `IWDGnSYSRSTF` | `IWDG system reset (iwdgX_out_rst)` (`:175`) | watchdog |
| set | none of those | `Pin reset from NRST` (`:177`) | pin reset |
| clear | `STBYC1RSTF` | `System exits from Standby for CA35` (`:154`) | not a reset |
| clear | `D1STBYRSTF` | `D1 domain exits from DStandby` (`:156`) | not a reset |
| clear | `VCPURSTF` | `System reset from VCPU monitor` (`:158`) | VCPU monitor |
| clear | `C1RSTF` | `CA35 reset by CM33 (C1RST)` (`:160`) | CM33 reset |
| clear | none | `Unidentified` (`:162`) | - |

  `VCORERSTF` is defined but has no text: with `PADRSTF` set and nothing
  else a VCORE reset reads `Pin reset from NRST` (read from the code; the
  board's value is unverified). The test order matters: with `POR` and `IWDG`
  both set the line says power-on.
- ST's U-Boot `v2023.10-stm32mp-r3.1` (github.com/STMicroelectronics/u-boot)
  prints **no** reset reason on stm32mp2: a search of `arch/arm/mach-stm32mp`,
  `board/st`, `cmd`, `drivers/watchdog` and `drivers/clk/stm32` for
  `reset reason`/`reset cause`/`RSTSCLRR`/`BOOTRST` finds nothing there (only
  other SoCs print `Reset cause:`, e.g. `arch/arm/mach-imx/cpu.c:245`); only
  the register header `include/stm32mp25_rcc.h` mentions the flags. The BL2
  line is the only source.
- BL2 arms IWDG1 for 32 s (`fdts/stm32mp257f-dk.dts:164-167`
  `timeout-sec = <32>`, `status = "okay"`; `stm32_iwdg_init`/`stm32_iwdg_refresh`
  at `plat/st/stm32mp2/bl2_plat_setup.c:536-540`), and a watchdog reset shows
  as the `IWDG system reset (iwdgX_out_rst)` text above. The `X` in the text
  is literal; only the raw word says which instance fired (bits 8-12).
  **Answered by the board** (step 2, 2026-11-21): the SMC watchdog timeout
  sets `IWDG1SYSRSTF`. The BL2 line after the watchdog-caught hang was
  `Reset reason: IWDG system reset (iwdgX_out_rst) (0x2134). Warm boot.`, and
  0x2134 has bit 8 set. OP-TEE's sources are not in these two trees, so the
  source did not answer it; the `IWDG1`/`IWDG2` base-to-instance mapping is
  `plat/st/stm32mp2/stm32mp2_private.c:646-656`. Either bit gives the same text.
- the PSCI reset our image issues: `SYSTEM_RESET` goes to `stm32_system_reset`
  (`plat/st/stm32mp2/stm32mp2_pm.c:1230-1239`, `INFO("BL31: System cold
  reset")`), which sends SCMI `SYSTEM_POWER_STATE_SET` with the cold-reset
  type (`plat/st/stm32mp2/scmi/scmi_common.c:527-535`); the SCMI server then
  resets the SoC. **Answered by the board** (step 1, 2026-11-21, and every
  PSCI end since then, steps 3-8): the next BL2 prints
  `Reset reason: System reset (SYSRST) (0x2074). Warm boot.` (`SYSC1RSTF`,
  bit 6), not `Pin reset from NRST`. The server is not in these sources, so
  the board is the only answer. It is not a power-on text unless the supply
  fell.

Only that line separates the causes:

| what happened | console signature |
| --- | --- |
| PSCI reset by the image (normal end) | BL2 `Reset reason: System reset (SYSRST) (0x2074). Warm boot.` (read on the board, steps 1-8; no power-on text); the end line `mp2: <why>: PSCI SYSTEM_RESET at <n> ms` immediately before the new boot (`stm32mp2.c:156-158`; the runner's `END_RE`, `board-stm32mp2.sh:205`) |
| lifetime reset (too long, not too long for the watchdog) | end line with `why = lifetime over` (`stm32mp2.c:236-239`) |
| fatal error | `mp2: fatal error <reason>`, then the end line (`stm32mp2.c:163-168`) |
| watchdog reset (a hang, or our own 32 s arm firing un-fed) | BL2 `Reset reason: IWDG system reset (iwdgX_out_rst) (0x...)` (0x2134, `IWDG1SYSRSTF`, on the board in step 2); no end line at all; the reset lands about 32 s after the stall — 32 s from BL2's IWDG, about 27 s after an OP-TEE panic (pre-study `:255-258`) |
| OP-TEE panic | the last logged request is the last line before the reset (every request is logged before it is sent, `power.rs:24-26`, pre-study `:872-881`); reset sooner, ~27 s |
| supply loss / brown-out | BL2 `Reset reason: Power-on reset (por_rstn) (0x...)` or `Reset reason: Brownout reset (bor_rstn) (0x...)`, usually with ` Cold boot.`; or the console shows no BL2 lines at all (board silent: `boot_verdict=not_started/no_lines`, `board-stm32mp2.sh:129-133`) |

So: read `console.txt` from the boot boundary backwards, find the end line or
its absence, then read BL2's line. A GPU step that fails twice, a board that
resets with no end line, or a record with no BL2 lines is checked against the
cable and the supply **before** any register-level theory — and before
blaming SCMI, the GIC or the GPU. The eMMC/microSD and partitions are guarded
by the runner (`dev_guard`, `board-stm32mp2.sh:341-354`); a supply fault is
the one failure the runner cannot undo for you.

## Board verdicts

Current state only; each board item replaces its row (verdict + date + the
runner record directory name) and folds the findings into the pre-study
(`prestudy-update`) and `tools/cts/` (after plan #336).

| step | board item | verdict |
| --- | --- | --- |
| 1 return trial, ends | dk-verdicts | **PASS** 2026-12-03, built from origin/main `084c39fd`, `20261203-0023-mp2_hello-5c5bf483`: run `board-stm32mp2.sh stm32mp257f-dk mp2_hello rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=63s`, judged on the console `board-stm32mp2.sh stm32mp257f-dk mp2_hello rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=pass:mp2_hello back_after=63s console=external`; excerpt (a) below |
| 2 return trial, watchdog-caught hang | dk-verdicts | **PASS** 2026-12-03, built from `084c39fd`, `20261203-0025-mp2_hello_hang-448c16b0`: run `board-stm32mp2.sh stm32mp257f-dk mp2_hello_hang rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=76s`, judged `board-stm32mp2.sh stm32mp257f-dk mp2_hello_hang rc=0 verdict=watchdog_reset boot=uboot-sd row boot_verdict=hung result=none back_after=76s console=external`; excerpt (b) below |
| 3 layer + OP-TEE watchdog armed | gpu-identity | **PASS** 2026-11-21, `20261121-1058-mp2_identify-58f413f3`: `verdict=done rc=0`, back after 59 s |
| 4 power + identity (`mp2_gpu`) | dk-verdicts | **PASS** 2026-12-03, built from `084c39fd`, `20261203-0026-mp2_gpu-8a117358`: run `board-stm32mp2.sh stm32mp257f-dk mp2_gpu rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=44s`, judged `board-stm32mp2.sh stm32mp257f-dk mp2_gpu rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=pass:mp2_gpu back_after=44s console=external`; excerpt (c) below. (2026-11-21: the first run `20261121-1059-mp2_gpu-e0ee66cb` `verdict=failed rc=4`, fixed in `2da6568d`) |
| 5 `gc_fence` | dk-verdicts | **PASS** 2026-12-03, built from `084c39fd`, `20261203-0028-gc_fence-0e9295cd`: run `board-stm32mp2.sh stm32mp257f-dk gc_fence rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=44s`, judged `board-stm32mp2.sh stm32mp257f-dk gc_fence rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=44s resets=absent record=594b0206,00000001,00000001,01001058 console=external`; excerpt (d) below |
| 6 `gc_clear` | dk-verdicts | **PASS** 2026-12-03, built from `084c39fd`, `20261203-0029-gc_clear-d0defd97`: run `board-stm32mp2.sh stm32mp257f-dk gc_clear rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=58s`, judged `board-stm32mp2.sh stm32mp257f-dk gc_clear rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b020a,00000001,00000002,01000080 console=external`; the card was renumbered across this run's reboot (`card_before`/`card_after` differ) and the runner resolved it again; excerpt (e) below |
| 7 `gc_triangle` | triangle-rerun | **PASS** 2026-11-23, `20261123-0451-gc_triangle-250f61d4`: `gc_triangle: PASS (0 failing checks)`, all five checks PASS, `verdict=returned rc=0` (judged `verdict=done … result=pass:gc_triangle`), back after 44 s |
| 8 `gl_test` case 1 (`gc_gl_triangle`) | gltest-board | **PASS** 2026-11-26, built from origin/main `dd6cfa02`, `20261126-0118-gl_test_case1_tally-d3a5c59e`: `gl_test: case 1 uniform: PASS` (10 checks), tally `gl_test: all: 0 of 1 cases failed (1 passed; …)`, `verdict gl-case1 case1=PASS tally=PASS:0/1 final=PASS record=PASS:kind=1`, `verdict=returned rc=0` (judged `verdict=done … result=pass:gl_test`), PSCI reset at 3,312 ms of the 100 s lifetime, back after 60 s; console excerpt `tools/cts/log/2026-11-mp2-gltest-p9/tally/`. The 2026-11-23 run (`20261123-0454-gl_test_case1-ed1e6361`, triangle-rerun) passed the case without the tally line, the defect fixed below |
| P9 dEQP-GLES2, 17,144 cases (83 groups less the 21 Q11 names) in 138 shards | deqp-s1 .. deqp-s6, p9-report | **Run complete, not pass-clean** 2026-11-25 to 2026-12-01, every image built from origin/main `66fcaa3a` (rebuilds at that commit for slice 2 and slice 6) and shard 116 run again on 2026-12-01 from an image built at origin/main `aeb05c1e`, records `20261125-1736-shard-0000-b1f62b39` .. `20261128-0708-shard-0137-fd9f2dea` and `20261201-1427-deqp-shard0116-0a312a44`, logs `tools/cts/log/2026-11-mp2-gles2-p9/`: Pass 15,717, Fail 1,360, NotSupported 34 (the i.MX8MP's accepted 34), QualityWarning 33, 0 without a result; against the i.MX8MP (17,318 / 0 / 34 / 19 at `0fbe61a3`) `mp2-p9-diff: shared 12, new 1348, fixed 5, missing 0, excluded 21` — new = (a) shader arithmetic 874 + (b) colour texture 460 + (c) `fragment_ops.interaction` 14, the 5 `fixed` are warnings on both boards. No hang, no refusal (`draws refused 0` and `0 without` in all 138), no run cut by the lifetime; image time 2.7 to 413.3 s a shard (shard 117, 68.9 % of the 600 s lifetime), 1,901.9 s in all. Details and the per-slice time table: `docs/notes/stm32mp257f-dk-p9.md` section 6, "The full sweep" |

### The 2026-12-03 re-run of rows 1, 2, 4, 5 and 6 (dk-verdicts)

One session, one lease of the board and its A35 console, in the order
`mp2_hello`, `mp2_hello_hang`, `mp2_gpu`, `gc_fence`, `gc_clear`. Every image
was built from origin/main `084c39fd` for `stm32mp257f_dk/stm32mp257fxx/a35`
with `-DYAKOGL_WERROR=ON` (Zephyr `af17c0c8aa2a`; the hang image adds
`-DCONFIG_MP2_HELLO_HANG=y`); each image prints that commit in its build line.
The sequence was `BOARD_BOOT=standalone tools/board.sh stm32mp257f-dk status`,
`tools/board-stm32mp2.sh install` (its UNDO printed before the environment
write), the five runs through `BOARD_BOOT=standalone tools/board.sh
stm32mp257f-dk run …` (which hands `run` to `tools/board-stm32mp2.sh`;
`MP2_NO_CONSOLE=1`, `MP2_NO_WATCHDOG=1` for the two `mp2_hello` images,
`--expect-watchdog` for the hang), then `tools/board-stm32mp2.sh uninstall`.
The runner cannot open the console from where it runs, so the console was read
through connected's serial tools and saved as `console.mcp.txt` in each
record, from U-Boot's hook to BL2's next `Reset reason:` line. The `optee msg`
hex dumps, BL2's `INFO` lines and the PSCI power-domain map were left out.
The "judged" lines in the table are `tools/board-stm32mp2.sh judge <record>
console.mcp.txt`. `dk_verdict.py` on the same files gave 0 failed checks in
all five runs. Every boot of our image was followed by BL2's `Reset reason:
System reset (SYSRST) (0x2074). Warm boot.`, except the hang (IWDG, below), so
no run points at the supply. No run needed a person or a retry.

End state: `uninstall` printed its own undo, then `stock boot files:
unchanged since install` and `unhooked: no preboot of ours, no yako_*
variable, bootcmd 'run bootcmd_stm32mp' (not written), /boot/yakogl removed`.
The 25 files of `/boot`, read with `sha256sum` before `install` and after
`uninstall`, are identical (the sorted listing digests `dc6c9b99…` both
times, as on 2026-11-24), and `/boot/yakogl` is gone. In the card's
`u-boot-env` the active copy (copy 1, 73 variables, CRC 0x37e00fc7) holds the
same 8187 data bytes as before `install`, with no `preboot` and no `yako_*`.
The partition's bytes differ only through U-Boot's own `saveenv` in the hook:
copy 1's flag counter (0x0c to 0x18) and the inactive copy 2 (flags 0x17, the
environment as the hook saved it during the last run, as it already was before
this session with an earlier run's `yako_file`). That partition was not written
back by hand: the runner's `restore` leaves that to a person with the owner's
agreement. The board was back in ST's Linux at the end.

(a) `mp2_hello`, the return trial: banner, hand-over state and the PSCI end

```
yakogl-mp2: hook
yakogl-mp2: go 0xa0000000
MP2:A EL2
MP2:B console up (USART2, polled)
mp2-handover: v=1 el=2 sctlr=0x30c50830 m=0 c=0 i=0 x0=0x1 x1=0xf8099c78 x2=0xf8099c78 x3=0xa0000000 pc=0xa000370c cntfrq=40000000 mpidr=0x80000000 psci=0x10001
*** Booting Zephyr OS build af17c0c8aa2a ***
mp2_hello: build 084c39fd2
mp2_hello: PASS: counted 5 s in 5018 ms
mp2: mp2_hello done: PSCI SYSTEM_RESET at 5022 ms
NOTICE:  Reset reason: System reset (SYSRST) (0x2074). Warm boot.
```

`verdict return-trial banner=PASS psci-reset=PASS`, `verdict handover
fields=PASS el=2 m=0 c=0 i=0 x0=0x1 x1=0xf8099c78 pc=0xa000370c
cntfrq=40000000 mpidr=0x80000000 psci=0x10001`. EL2, with the MMU, D-cache
and I-cache off (SCTLR 0x30c50830: M, C, I clear). x0/x1 are `go`'s
argc/argv, so U-Boot's `go` hands over no DTB pointer (Q8 above). The
hand-over values are the same as on 2026-11-21 and 2026-12-01.

(b) `mp2_hello_hang`, the watchdog return: hang line, no PSCI line, IWDG reset

```
mp2-handover: v=1 el=2 sctlr=0x30c50830 m=0 c=0 i=0 x0=0x1 x1=0xf8099c68 x2=0xf8099c68 x3=0xa0000000 pc=0xa00036bc cntfrq=40000000 mpidr=0x80000000 psci=0x10001
mp2_hello: build 084c39fd2
mp2_hello: hanging on purpose with interrupts locked, the OP-TEE watchdog must reset
E/TC:0   Panic 'Watchdog' at /usr/src/debug/optee-os-stm32mp/4.0.0-stm32mp-r3.1/core/drivers/stm32_iwdg.c:218 <stm32_iwdg_it_handler>
NOTICE:  Reset reason: IWDG system reset (iwdgX_out_rst) (0x2134). Warm boot.
```

`verdict hang-trial banner=PASS hang-line=PASS no-psci-reset=PASS`,
`verdict supply boot1=PASS:Warm:PADRSTF,VCORERSTF,VCPURSTF,IWDG1SYSRSTF,C1RSTF`.

(c) `mp2_gpu`, power and identity: the SCMI log, model and revision, `HI_INTR_ENBL`, reset to idle

```
gc_wdog_arm: armed OP-TEE arm,smc-wdt fid 0xbc000000, timeout 32 s, PET every 1000 ms until 20000 ms of uptime
mp2_gpu: build 084c39fd2
mp2_gpu: optee smc 0xb2000009 0x0 0x0 0x0 -> 0x0 0x8074 0x45 0x4
mp2_gpu: scmi > 004c0400
mp2_gpu: scmi < 004c04000000000000000200
mp2_gpu: scmi > 084c040001000000
mp2_gpu: scmi < 084c0400000000000008af2f
mp2_gpu: scmi > 074c0400010000000008af2f
mp2_gpu: scmi < 074c040000000000
mp2_gpu: scmi > 084c040001000000
mp2_gpu: scmi < 084c0400000000000008af2f
mp2_gpu: scmi > 00440400
mp2_gpu: scmi < 004404000000000000000200
mp2_gpu: scmi > 04440400000000000000000000000000
mp2_gpu: scmi < 0444040000000000
mp2_gpu: scmi > 0544040000000000
mp2_gpu: scmi < 054404000000000000000000
mp2_gpu: rcc gpucfgr 0x00000006 at entry
mp2_gpu: rcc gpucfgr 0x00000007 (reset held)
mp2_gpu: rcc reset released after 1 reads
mp2_gpu: gpu idle 0x7fffffff after 1 reads
mp2_gpu: identity 0x14010000: GC8000 rev 0x6205 product 0x80003 customer 0x15 eco 0 (built 20200106 16282900)
mp2_gpu: gpu intr_enbl wrote 0xffffffff read 0xffffffff, then 0
mp2_gpu: reset: rcc 0x00000007 held, 0x00000006 released; idle 0x7fffffff after 1 reads
mp2_gpu: verdict PASS model=0x8000 rev=0x6205 product=0x80003 eco=0x0 customer=0x15 intr=ok idle=ok
mp2: mp2_gpu done: PSCI SYSTEM_RESET at 732 ms
```

Every SCMI request is on the console before it is sent (`scmi >`), and every
answer has status 0. PERFORMANCE version 0x20000; domain 1 is set to level
800000000 (`0x2faf0800`) and read back. POWER version 0x20000; domain 0 is
set on and read back. There was no OP-TEE panic. `verdict gpu-identity
model=PASS:0x8000 rev=PASS:0x6205 customer=0x15`, `verdict gpu-intr
readback=PASS:0xffffffff intr=ok`, `verdict gpu-idle
reset-idle=PASS:0x7fffffff idle=ok verdict=PASS`.

(d) `gc_fence`: the interrupt route and the fence retired with its interrupt

```
sample: build tree=084c39fd2 table=6c5b8a70
gc_power: model=0x8000 rev=0x6205 product=0x80003 eco=0x0 customer=0x15 table=1
I: irq 215 connected
gc_irq: spi=183 intid=215 enable=1 cfg=1 target=0x01 self=0x01 prio=0xa0 group=0 pend=0 active=0 gicd_ctlr=0x1 typer=0xfc2c secext=1 gicc_ctlr=0x41 pmr=0xf0 route=ours
gc_fence: fence 1 irqs 1 elapsed 4184 us irq-latency 30 us (completed 1, wait 0)
yk-record: 594b0206 00000001 00000001 01001058
gc_fence: PASS
mp2: board: run over: PSCI SYSTEM_RESET at 877 ms
```

`verdict gc-irq route=PASS:ours igroupr=mismatch`, `verdict gc-fence
model=PASS retired=PASS irq=PASS:1 final=PASS record=PASS:kind=2`.

(e) `gc_clear`: both clears read back through the resolve engine

```
sample: build tree=084c39fd2 table=6c5b8a70
gc_clear: target 256x128 stride 1024 at GPU 0xfa860000
gc_clear: 256x128 wrong pixels 0 (clear 1 0, clear 2 0, guard 0)
yk-record: 594b020a 00000001 00000002 01000080
gc_clear: PASS
mp2: board: run over: PSCI SYSTEM_RESET at 897 ms
```

`verdict gc-clear model=PASS readback=PASS:0 final=PASS record=PASS:kind=2`.

### The `gl_test` regression set (P9 result, 2026-11-24, `a5f1dc8e`): 5 FAIL, 1 SKIP, 44 PASS

The P9 result of the whole set is the run built from `a5f1dc8e` (origin/main),
the same commit as the dEQP-GLES2 sweep (`docs/notes/stm32mp257f-dk-p9.md`
section 6). Records: `20261124-1038-gl_test_set-a5f1dc8e` (default image, case
10 skipped) and `20261124-1044-gl_test_all-a5f1dc8e` (`GL_TEST_MP2_SKIP=""`, the
whole 50-case set; case 10 ran and **passed**). Both came back on Linux after
58-70 s. Tally:

`gl_test: all: 5 of 49 cases failed (44 passed; 0 timed out; first failure case 6 at index 5; second failure case 11; 1 skipped, first skip case 16)`

Diff against the i.MX8MP, built from `a5f1dc8e` (new failures 6, 11, 47, 182, 189;
flaky 0; expected 0; case 16 counts through its own SKIP line, commit `1e546068`):

`mp2-gltest-diff: new 5, flaky 0, expected 0, missing 0` (back on Linux after 70 s of 100 s lifetime)

The per-case verdicts below are the same at `a5f1dc8e` and in the rerun that
follows. The rerun at `670913e1` is a confirmation, not the P9 result. At
`dd6cfa02` (next section), cases 6 and 11 passed in two of three runs: their
FAIL depends on the run (state B below).

#### The set at `dd6cfa02` (2026-11-26, gltest-board): 3 or 5 FAIL, by run

Every image was built from origin/main `dd6cfa02` (banner `sample: build
tree=dd6cfa02 table=6c5b8a70`) with `-DYAKOGL_WERROR=ON
-DCONFIG_GL_TEST_MP2_SKIP='""'`.
`mp2-gltest-shards.py --skip "" --budget-ms 90000` plans 1 shard of 50
cases. The shard image takes the list (`shard-0000.conf`,
`GL_TEST_MP2_CASES`). The default-walk image is the `670913e1` rerun's
build. Each ran as a one-shot with `tools/board-stm32mp2.sh`
(`MP2_NO_CONSOLE=1`) and was judged on the A35 console. The logs and
README are in `tools/cts/log/2026-11-mp2-gltest-p9/set/`.

| run | record | `gl_test: the suite took` | `PSCI SYSTEM_RESET at` | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S` | back on Linux | failed |
| --- | --- | --- | --- | --- | --- | --- |
| shard 0 of 1 | `20261126-0119-gltest_set-46b5cec3` | 11,415 ms | 14,404 ms | 100 s (14 % used, no `mp2: lifetime` line) | 57 s | 3 of 49: 47, 182, 189 |
| shard 0 of 1, rerun | `20261126-0123-gltest_set_rerun-46b5cec3` | 11,419 ms | 14,408 ms | 100 s (14 %) | 70 s | 5 of 49: 6, 11, 47, 182, 189 |
| default walk | `20261126-0124-gltest_set_default-f0b0e969` | 11,414 ms | 14,387 ms | 100 s (14 %) | 57 s | 3 of 49: 47, 182, 189 |

`gl_test: all: 3 of 49 cases failed (46 passed; 0 timed out; first failure case 47 at index 30; second failure case 182; 1 skipped, first skip case 16); precompiled hits 0, compiler runs 190`

- runner: `board-stm32mp2.sh stm32mp257f-dk gltest_set rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=57s`
- judged on the captured serial console: `board-stm32mp2.sh stm32mp257f-dk gltest_set rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=fail:gl_test back_after=57s console=external`
- against the i.MX8MP (`tools/cts/mp2-gltest-diff.py shard-0000.console.txt`,
  defaults): new 47, 182 and 189; flaky 0, expected 0, stale 0, skip
  differences 0, no verdict 0. The shard's last line:

`mp2-gltest-diff: new 3, flaky 0, expected 0, missing 0` (shard 0 of 1 at `dd6cfa02`: 14.4 s of the 100 s lifetime, the suite 11.4 s of it)

The rerun's line is `mp2-gltest-diff: new 5, flaky 0, expected 0, missing 0`
(14.4 s of 100 s), and the default walk's is `mp2-gltest-diff: new 3, flaky
0, expected 0, missing 0` (14.4 s of 100 s).

- Two states. The wrong pixels repeat exactly within each state, and every
  wrong channel is too large.
  - State A (the first run and the default walk): 6 and 11 pass. 47 reads
    `0x80938080`/`0x80a98080` (want `0x80808080`), 182 reads `0x73d57340`
    (want `0x73bf7340`), and 189 reads `0xff3f3050`/`0xff542040`.
  - State B (the rerun, and every earlier set run): 6 and 11 read
    `0xff120fe7` at the apex (want `0xff090fe7`). 47 reads
    `0x99b48080`/`0xb5f18080`, 182 reads `0x7efa7340`, and 189 reads
    `0xff5a3050`/`0xff782040`. Alpha was right at `670913e1`, but here
    47's and 182's alpha is high as well.

  The first run and the rerun booted the same `zephyr.bin`. Between
  `670913e1` and `dd6cfa02`, the only commits under `src/vivante/` are
  licence headers. So 6 and 11 were not fixed, and the DK's verdict for
  them depends on the run. The cause is open and is not fixed here. It is
  given as a new cause for the Vivante back end, not as an expected
  difference.
- no hang and no refusal in any of the three: `yakogl: draws refused 0`,
  fences 173 of 173, `irq errors 0`. The stall dump after
  `gl_test: FAIL rc=-1` shows the front end idle with nothing pending.
- `tools/cts/mp2-gltest-expected.txt` is unchanged. Q11 is decided (option
  A, pre-study), and its wide-line entries were dropped in `fb2e449c`, so
  the list has nothing stale.
- Board state: the card's `u-boot-env` (`d1fa271c…`) and `/boot` (25 files,
  `dc6c9b99…`) were the same after `uninstall`. The 16 KiB that U-Boot's
  `saveenv` rewrote were written back to the card's partition, resolved
  again from the disk `/boot` is mounted on and checked as type SD
  (`mmcblk0p7` by then, `mmcblk1p7` at `install`). Nothing was written to
  the eMMC.

#### Confirmation: the rerun at `670913e1` (2026-11-25), one run of 100 s

The whole 50-case `SET_ORDER` (`driver/tools/pvrlab/runner/src/lib.rs:53-54`)
is one run: `tools/cts/mp2-gltest-shards.py --skip "" --budget-ms 90000`
plans 1 shard of 50 cases, and the run used 14.4 s of the 100 s lifetime.
No lifetime or `RUN_BOUND` change is needed. The image was
built from `670913e1` (origin/main; banner `sample: build tree=670913e1 table=6c5b8a70`,
`zephyr.bin` sha256 `dd466b98…`). It is `driver/samples/zephyr/gl_test` with
`-DYAKOGL_WERROR=ON -DCONFIG_GL_TEST_MP2_SKIP='""'` and no `SET_HEAD`
(`.config`: `GL_TEST_MP2_CASE=7`, `GL_TEST_MP2_SKIP=""`,
`YAKOGL_STM32MP2_LIFETIME_S=100`). It ran as a one-shot from the DK's U-Boot
off the microSD with `tools/board-stm32mp2.sh` (`MP2_NO_CONSOLE=1`). The
verdict comes from the A35 console, read through the farm's serial tools,
with `judge`. Record: `20261125-1325-gltest-set-670913e1`.

| shard | cases | `gl_test: the suite took` | `PSCI SYSTEM_RESET at` | lifetime | back on Linux after |
| --- | --- | --- | --- | --- | --- |
| 0 of 1 | 50 (49 counted, case 16 SKIP) | 11,431 ms | 14,407 ms of uptime | 100,000 ms | 70 s |

The console has no `mp2: lifetime` line. The image ended on its own PSCI
reset, and the next BL2 printed `Reset reason: System reset (SYSRST)
(0x2074). Warm boot.` Tally:

`gl_test: all: 5 of 49 cases failed (44 passed; 0 timed out; first failure case 6 at index 5; second failure case 11; 1 skipped, first skip case 16)`

- runner: `board-stm32mp2.sh stm32mp257f-dk gltest_set rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=70s`
- judged on the captured serial console: `board-stm32mp2.sh stm32mp257f-dk gltest_set rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=fail:gl_test back_after=70s console=external`
- against the i.MX8MP (`tools/cts/mp2-gltest-diff.py`, with the defaults): new failures 6, 11, 47, 182, 189. Flaky 0, expected 0, stale 0, skip differences 0. Case 16 counts as a verdict through its own SKIP line (commit `1e546068`). Last line, with the shard's time:

`mp2-gltest-diff: new 5, flaky 0, expected 0, missing 0` (shard 0 of 1: 14.4 s of 100 s, the suite 11.4 s of it)

- no hang and no refusal in the Vivante back end: `yakogl: draws refused 0`, fences 173 of 173 completed, `irq errors 0`. The run ends with `gl_test: FAIL rc=-1` because the five cases fail, and the stall dump that follows shows the front end idle with nothing pending.
- the five failing checks are the same as at `a5f1dc8e` (2026-11-24):
  - 6 `fbo`, checks 1 and 6: `v0 red apex (31,12) = 0xff120fe7 want 0xff090fe7`.
  - 11 `persist`, check 2: the same apex pixel.
  - 47 `es3inst`, checks 4 and 9: `instance 3 half white (48,16)` reads `0x80b48080` and `0x80f18080`, want `0x80808080`. The arrays read was `0x80b58080` at `a5f1dc8e`.
  - 182 `fsat`, check 2: `folded clamps, vertex (48,16) = 0x73fa7340 want 0x73bf7340`.
  - 189 `mulone`, checks 2 and 3: `0xff5a3050` (want `0xff303050`) and `0xff782040` (want `0xff402040`).

A source study traces these to an f20 literal read wrong in lane z; it is not yet board-confirmed, and `docs/notes/stm32mp257f-dk-p9.md` section 6, "Cause of the DK-only failures", has the case-by-case match.

Verdict per case, in `SET_ORDER` order (names from `case_names` in `driver/tools/pvrlab/gl_test.c`):

| case | name | verdict |
| --- | --- | --- |
| 1 | uniform | PASS |
| 2 | texture | PASS |
| 3 | depth | PASS |
| 4 | cull | PASS |
| 5 | scissor | PASS |
| 6 | fbo | **FAIL** |
| 8 | blend | PASS |
| 9 | stencil | PASS |
| 10 | prims | PASS |
| 22 | vao | PASS |
| 11 | persist | **FAIL** |
| 34 | unishare | PASS |
| 12 | stencil2 | PASS |
| 23 | winding | PASS |
| 13 | zls | PASS |
| 40 | qtstrip | PASS |
| 14 | api | PASS |
| 24 | compact | PASS |
| 58 | clearscis | PASS |
| 59 | clearmask | PASS |
| 60 | wrapmode | PASS |
| 61 | texincomp | PASS |
| 15 | egl | PASS |
| 16 | msaa | SKIP |
| 19 | es100 | PASS |
| 20 | etc | PASS |
| 41 | es3cube | PASS |
| 42 | es3array | PASS |
| 43 | es3vid | PASS |
| 46 | es3size | PASS |
| 47 | es3inst | **FAIL** |
| 48 | es3vol | PASS |
| 49 | es3facing | PASS |
| 45 | es3dyn | PASS |
| 44 | es3hdr | PASS |
| 172 | swapzs | PASS |
| 173 | splitzs | PASS |
| 181 | fusemad | PASS |
| 182 | fsat | **FAIL** |
| 183 | unipad | PASS |
| 188 | predif | PASS |
| 189 | mulone | **FAIL** |
| 190 | blendonce | PASS |
| 191 | varyfma | PASS |
| 192 | predlive | PASS |
| 197 | vtxgrid | PASS |
| 199 | es3trunc | PASS |
| 21 | rgb565 | PASS |
| 17 | ctx2 | PASS |
| 18 | image | PASS |

- Case 10 (`prims`) ran in the whole-set run and **passed**, check 11 (`loop: 3 px wide (17,32) = 0xff00ff00 ... ok`) included, so the hardware draws width 3 as at least 2 px. The one-case Q11 runs and the decision are in `docs/notes/stm32mp257f-dk-p9.md` section 6 (record `20261124-1344-q11_case10-0eca6ffc`).
- Case 16 (`msaa`) skips itself without a 4x config (`driver/tools/pvrlab/runner/src/lib.rs:65`), and prints a SKIP line, which `mp2-gltest-diff` (since `1e546068`) counts as its verdict; it is a SKIP, not a pass.
- Board state: the card's `u-boot-env` and the `/boot` listing were read before `install`. After the run, `uninstall` removed the hook and `/boot/yakogl`. U-Boot's own `saveenv` had rewritten the environment copies, so the baseline bytes were then written back to the card's `u-boot-env`. That partition was resolved again after the reboot from the disk `/boot` is mounted from, and checked as type SD, label `u-boot-env`, 512 KiB. It reads back as the baseline sha256, and `/boot` has the same files and digest as before. The card came back as `mmcblk0` after being `mmcblk2` before the reboot (meta.txt `card_before`/`card_after`). A path written down before a reboot is therefore never reused, including the `dd of=/dev/mmcblk…` undo line that `install` prints.
- The earlier set runs (2026-11-24, `a5f1dc8e`: `20261124-1038-gl_test_set-a5f1dc8e`, the default image with case 10 skipped, and `20261124-1044-gl_test_all-a5f1dc8e`, the whole set) gave the same verdicts, and the runs came back after 58-70 s.

Ramlog, no console: board evidence, not a row (ramlog-trial, 2026-11-24, `384dd08d`; "The return trial through the RAM ring" above). These blind runs do not replace rows 1 and 2, which rest on the console:

- return trial, ends: `20261124-0242-mp2_hello-e47f2db8`, `rc=0 verdict=done … blind boot_verdict=unknown result=none back_after=58s`; the ring did not come back (`ramlog=missing`), and `dk_verdict.py --expect return-trial` on the empty text gives `verdict return-trial banner=FAIL psci-reset=FAIL` (no evidence, not a board fault).
- return trial, watchdog-caught hang: `20261124-0247-mp2_hello_hang-e00ebc6d`, `rc=0 verdict=done … blind boot_verdict=unknown result=none back_after=76s`; `ramlog=missing`, and `dk_verdict.py --expect hang-trial` gives `verdict hang-trial banner=FAIL hang-line=FAIL no-psci-reset=FAIL` (the same: no evidence).

RAM ring, settled (commit `c1a6a35d`, record `20261124-1118-mp2_hello-bb11a30b`, run with the serial console attached): the DK's warm reset, both the PSCI reset and the IWDG one, does not keep DDR, so nothing written to a RAM ring survives into U-Boot. The blind trials' empty ring was this, not a snippet or ordering fault. This is a documented limit: the runner reports `ramlog=missing:ddr_lost_in_warm_reset`, covered by the host selftest `tools/probes/stm32mp257f_dk/ramlog/selftest.sh`. A DK verdict needs the console.

Records are gitignored, under `records/stm32mp257f-dk/` on the machine that ran them; they are cited by name only.

### How steps 1-4 were run and judged (2026-11-21)

Images built at `e07d066a` (the step 4 re-run's image from the source of
the fix `2da6568d`, built before that commit), `-DYAKOGL_WERROR=ON`, run by
`tools/board-stm32mp2.sh`, one-shot off the card's U-Boot
through the runner-owned `preboot`. The console was reachable only through
connected's serial tools, not as a device or bridge the runner opens, so
every run was `MP2_NO_CONSOLE=1` (the runner's own line is
`verdict=returned … blind`). The console text of each boot was read
through those tools and saved verbatim (line by line; BL2's image-load
`INFO` lines and the `optee msg` hex dumps left out) as `console.mcp.txt`
in the record. The verdicts below are `dk_verdict.py` on that file and
`tools/board-stm32mp2.sh tally` over a copy of the record with that file as
`console.txt` (`<record>.mcp-tally`). The board's firmware, read from the
console: TF-A `v2.10-stm32mp2-r2.0(debug)` (BL2 and BL31), OP-TEE
`4.0.0-stm32mp-r3.1` (`4.0.0-dev`, revision 4.0 `2a5b1d12`), U-Boot
`2023.10-stm32mp-r3.1`.

The env baseline of this session was the card as found on 2026-11-21
(`u-boot-env` sha256 `56bb18cf…6d822540`, both copies valid, no `preboot`
and no `yako_*`; `/boot` 25 files, listing digest `dc6c9b99…`), not the
2026-11-19 one (`eb893db3…`): an earlier run of this runner had installed,
run and uninstalled, and `uninstall` unsets the variables rather than
writing the old bytes back. Linux numbers the card `mmcblk0` or `mmcblk2`
(the eMMC `mmcblk1` or `mmcblk0`) from boot to boot (no `mmc` aliases in
the DT); the runner finds the card by its SD type and `/boot`, and both
numberings occurred in this session.

### The return trial (steps 1-2): PASS, the hang caught by the watchdog

- Step 1, `mp2_hello`: the console shows `yakogl-mp2: hook` (preboot ran),
  `yakogl-mp2: go 0xa0000000`, the banner, `mp2_hello: PASS: counted 5 s in
  5018 ms` and `mp2: mp2_hello done: PSCI SYSTEM_RESET at 5022 ms`; the next
  BL2 prints `Reset reason: System reset (SYSRST) (0x2074). Warm boot.`, so
  a PSCI `SYSTEM_RESET` reads as SYSRST, not as a pin reset (the open point
  of the supply section above). The board answered ssh from a new boot 47 s
  after the reboot.
  - `verdict return-trial banner=PASS psci-reset=PASS`
  - `verdict handover fields=PASS el=2 m=0 c=0 i=0 x0=0x1 x1=0xf8099c78 pc=0xa000370c cntfrq=40000000 mpidr=0x80000000 psci=0x10001`
  - `verdict supply boot1=PASS:Warm:PADRSTF,VCORERSTF,VCPURSTF,SYSC1RSTF,C1RSTF boot2=PASS:Warm:PADRSTF,VCORERSTF,VCPURSTF,SYSC1RSTF,C1RSTF`
  - `board-stm32mp2.sh stm32mp257f-dk mp2_hello rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=pass:mp2_hello back_after=47s`
- Step 2, `mp2_hello` with `CONFIG_MP2_HELLO_HANG=y`: after
  `mp2_hello: hanging on purpose with interrupts locked, the OP-TEE watchdog must reset`
  no PSCI line follows; OP-TEE's IWDG driver panics in its pre-timeout
  interrupt, `Panic 'Watchdog' at …/core/drivers/stm32_iwdg.c:218
  <stm32_iwdg_it_handler>` with a five-entry call stack, and the next BL2
  prints `Reset reason: IWDG system reset (iwdgX_out_rst) (0x2134). Warm
  boot.`: bit 8, **`IWDG1SYSRSTF`** (the supply section's open point: the
  watchdog that fires is IWDG1). The watchdog running here is the
  `arm,smc-wdt` that ST's Linux leaves running across the reboot
  (`systemd-shutdown … hardware watchdog 'arm_smc_wdt' … timeout of 32s`)
  and that U-Boot services while it runs (`WDT: Started watchdog with
  servicing every 1000ms (32s timeout)`); our image does not feed it. Back
  over ssh 89 s after the reboot.
  - `verdict hang-trial banner=PASS hang-line=PASS no-psci-reset=PASS`
  - `verdict handover fields=PASS el=2 m=0 c=0 i=0 x0=0x1 x1=0xf8099c68 pc=0xa00036bc cntfrq=40000000 mpidr=0x80000000 psci=0x10001`
  - `verdict supply boot1=PASS:Warm:PADRSTF,VCORERSTF,VCPURSTF,SYSC1RSTF,C1RSTF boot2=PASS:Warm:PADRSTF,VCORERSTF,VCPURSTF,IWDG1SYSRSTF,C1RSTF`
  - `board-stm32mp2.sh stm32mp257f-dk mp2_hello_hang rc=0 verdict=watchdog_reset boot=uboot-sd row boot_verdict=hung result=none back_after=89s`

### Step 3, `mp2_identify`: PASS

`gc_wdog_arm: armed OP-TEE arm,smc-wdt fid 0xbc000000, timeout 32 s, PET
every 1000 ms until 20000 ms of uptime`, `watchdog fid 0xbc000000 armed rc
0`, time left 31 s at main and after the wait, `mp2_identify: PASS:
watchdog armed (32 s), 3 PETs in 3041 ms`, end line at 3050 ms, back in
59 s. **OP-TEE accepts SET_TIMEOUT then ENABLE without an INIT from our
image** (rc 0 for both). Caveat: U-Boot's own `arm_smc_wdt` driver has
already run in that boot (`WDT: Started watchdog …`), so the service was
not untouched when our image called it.
- `verdict return-trial banner=PASS psci-reset=PASS`
- `verdict handover fields=PASS el=2 m=0 c=0 i=0 x0=0x1 x1=0xf8099c68 pc=0xa0003884 cntfrq=40000000 mpidr=0x80000000 psci=0x10001`
- `verdict identify-wdog armed=PASS pass-line=PASS`
- `verdict supply boot1=PASS:Warm:PADRSTF,VCORERSTF,VCPURSTF,SYSC1RSTF,C1RSTF boot2=PASS:Warm:PADRSTF,VCORERSTF,VCPURSTF,SYSC1RSTF,C1RSTF`
- `board-stm32mp2.sh stm32mp257f-dk mp2_identify rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=pass:mp2_identify back_after=59s`

### Step 4, `mp2_gpu`: PASS, model 0x8000 rev 0x6205, customer 0x15

OP-TEE's capability exchange answered `0x0 0x8074 0x45 0x4`: **0x8074**,
the derived value. The session to the SCMI pseudo-TA with
`TEE_LOGIN_REE_KERNEL` opened, and every SCMI request answered status 0:
PERFORMANCE version 0x20000, domain 1's level 800000 kHz (`0x2faf0800`)
read, set and read back; POWER version 0x20000, domain 0 set on and read
back on. No OP-TEE panic, no `E/TC` line; the session was closed and the
shared page unregistered at the end.

- First run (image `e0ee66cb`, `20261121-1059-mp2_gpu-e0ee66cb`): `mp2_gpu:
  rcc gpucfgr 0x00000007`, then `verdict FAIL power-on rc=-5 kind=8 step=0
  a=0x7 b=0x0` and a clean PSCI reset (`mp2: mp2_gpu FAIL: PSCI SYSTEM_RESET
  at 639 ms`). `power_up` read `RCC_GPUCFGR` once, right after clearing the
  reset bit, and the bit still read set.
  - `verdict return-trial banner=PASS psci-reset=PASS`
  - `verdict handover fields=PASS el=2 m=0 c=0 i=0 x0=0x1 x1=0xf8099c98 pc=0xa000392c cntfrq=40000000 mpidr=0x80000000 psci=0x10001`
  - `verdict gpu-identity model=FAIL:absent rev=FAIL:absent customer=absent`
  - `verdict gpu-intr readback=FAIL:absent intr=FAIL`
  - `verdict gpu-idle reset-idle=FAIL:absent idle=FAIL verdict=FAIL`
  - `verdict supply boot1=PASS:Warm:PADRSTF,VCORERSTF,VCPURSTF,SYSC1RSTF,C1RSTF boot2=PASS:Warm:PADRSTF,VCORERSTF,VCPURSTF,SYSC1RSTF,C1RSTF`
  - `board-stm32mp2.sh stm32mp257f-dk mp2_gpu rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=fail:mp2_gpu back_after=45s`
- Fix `2da6568d`: `power_up` and the reset-to-idle path read the register
  until the reset bit clears (at most `rcc::RELEASE_READS`, the count
  logged), and `power_up` also logs it at entry and with the reset held.
- Re-run (image `9e520020`, `20261121-1107-mp2_gpu-9e520020`):
  `rcc gpucfgr 0x00000006 at entry`, `0x00000007 (reset held)`,
  `0x00000006`, `rcc reset released after 1 reads`, `gpu idle 0x7fffffff
  after 1 reads`; `identity 0x14010000: GC8000 rev 0x6205 product 0x80003
  customer 0x15 eco 0 (built 20200106 16282900)`, features `0xe0687ca5`,
  minor0 `0xc9799eff`, minor1 `0xfefbfadb`, `table=1 streams=16`;
  `gpu intr_enbl wrote 0xffffffff read 0xffffffff, then 0`; the reset to
  idle `reset: rcc 0x00000007 held, 0x00000006 released; idle 0x7fffffff
  after 1 reads`; `mp2_gpu: verdict PASS model=0x8000 rev=0x6205
  product=0x80003 eco=0x0 customer=0x15 intr=ok idle=ok`. Nothing at or
  above the GPU's 0x800 was read.
  - `verdict return-trial banner=PASS psci-reset=PASS`
  - `verdict handover fields=PASS el=2 m=0 c=0 i=0 x0=0x1 x1=0xf8099c98 pc=0xa000392c cntfrq=40000000 mpidr=0x80000000 psci=0x10001`
  - `verdict gpu-identity model=PASS:0x8000 rev=PASS:0x6205 customer=0x15`
  - `verdict gpu-intr readback=PASS:0xffffffff intr=ok`
  - `verdict gpu-idle reset-idle=PASS:0x7fffffff idle=ok verdict=PASS`
  - `verdict supply boot1=PASS:Warm:PADRSTF,VCORERSTF,VCPURSTF,SYSC1RSTF,C1RSTF boot2=PASS:Warm:PADRSTF,VCORERSTF,VCPURSTF,SYSC1RSTF,C1RSTF`
  - `board-stm32mp2.sh stm32mp257f-dk mp2_gpu rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=pass:mp2_gpu back_after=59s`

The `RCC_GPUCFGR` reading: bit 1 (gate) and bit 2 read set at entry
(0x6; bit 2 is presumably the low-power enable, which the probe does not
write); writing bit 0 makes it read 1, clearing it makes it read 0, and the
GPU then reaches idle. So **set = reset asserted, clear = released**
(`rcc.rs`'s derived polarity, now read on the board). In the re-run the
release read clear at once, so the first run's late release is not
reproduced: what differed is that the re-run reads the register between
the assert and the release (the "reset held" read). Whether the release
needs a minimum assert time or only lagged once is open; the poll keeps
the step correct either way and logs the count.

### How steps 5-6 were run and judged (2026-11-21)

Images built at `6612c6cb` (banner `sample: build tree=6612c6cb`) for
`stm32mp257f_dk/stm32mp257fxx/a35` with `-DYAKOGL_WERROR=ON`, unchanged
defaults (`gc_power: ahb-reset-release off`), one-shot off the card's U-Boot
through the runner-owned `preboot`, `MP2_NO_CONSOLE=1` as in steps 1-4, the
console read through connected's serial tools and saved as
`console.mcp.txt` in each record (the `optee msg` hex dumps and BL2's
image-load `INFO` lines left out). Both runs were first time, no fix to the
board layer or the driver, and the power path read exactly as in step 4:
capability `0x8074`, every SCMI status 0, level 800000 kHz, `rcc gpucfgr
0x00000006 at entry`, `0x00000007 (reset held)`, released after 1 read, idle
`0x7fffffff` after 1 read, identity GC8000 0x6205 customer 0x15.

The runner's own end of the `gc_fence` run was wrong, not the board: Linux
numbered the card `mmcblk2` before the reboot and `mmcblk0` after it, the
runner kept the device it had resolved before the reboot, its post-cycle
read of `yako_once` failed (`dd: failed to open '/dev/mmcblk2p7'`), and its
"disarm" then wrote the pre-arm environment to `/dev/mmcblk2p7`, which no
longer named a device: `dd` created a 512 KiB regular file on devtmpfs (RAM,
gone at the next boot), read it back, and recorded `disarmed=on exit`. No
storage was written (U-Boot had already cleared `yako_once`), but with the eMMC
taking the stale number the same path would have written the eMMC. The
`gc_clear` run used a local copy of the runner that resolves the card again
after the new boot and writes only onto a block
device. That fix landed in `3d9808f9` ("board-stm32mp2.sh: resolve the card
again after each reboot and write the environment only onto its block
device"), proven by the 2026-11-26 reruns (`Board verdicts` rows 5 and 6,
`cd044c9f`, records `20261126-0941-gc_fence-4e20c7ab` and
`20261126-0944-gc_clear-d391cc4d`): the card renumbered again, the runner
resolved it again, both runs rc=0.
After both runs the environment partition was written back from the
session's pristine image and read back with sha256 `4150e472…` (the
session's baseline, no `preboot`, no `yako_*`), `/boot/yakogl` was removed,
and the 25 files of `/boot` read back with the same sha256 as before the
session.

`dk_verdict.py` on the saved text printed `gc-irq connected=FAIL
route=absent` for both runs. That was the parser, not the board: the Zephyr
minimal log prints `I: irq 215 connected` and the parser then stripped only
the full log prefix; with `I: ` stripped it printed `gc-irq route=PASS:ours
igroupr=mismatch` and still counted the run failed, because it treated
`mismatch` as bad, while the board layer's own comment (`gc_irq_mp2.c:11-13`)
expects `GICD_IGROUPRn` to read RAZ from non-secure EL1. Both halves were
fixed in `c7c06858` ("dk_verdict: gc-irq reads minimal-log level prefixes and
accepts igroupr=mismatch with route=ours"), as today's
`tools/probes/stm32mp257f_dk/verdict/dk_verdict.py` shows: run over the
three lines quoted in the `gc_fence` subsection below (`I: irq 215
connected` and the two `gc_irq:` lines), it prints `verdict gc-irq
route=PASS:ours igroupr=mismatch`, `1 checks, 0 failed`; `c7c06858` added
that pair to the self-test (`testdata/gc-irq.minimal-pass`, placeholder
values). The verdict lines below are the old parser's output on
`console.mcp.txt` as saved.

### gc_fence: PASS, the fence retires through SPI 183

- `I: carveout: 0xfa800000 (64 MiB) at 0xac000000`: the CPU maps the
  `gpu-reserved` carveout Normal non-cacheable (`gc_render.c:79-89`,
  `K_MEM_ARM_NORMAL_NC`), no cache maintenance anywhere; the GPU's MMU v2
  maps the same 64 MiB flat (`mmu: MTLB at 0xfa800000, carveout
  0xfa800000+65536K identity-mapped in 16 slave tables`, `mmu: on (PTA
  0xfa801000 entry 0 -> MTLB 0xfa800000, safe page 0xfa802000)`), and the
  front end runs its idle loop at `0xfa844000` (`WAIT 24414 cycles`). This
  works for the ring, the page tables and the fence (Q10, Q14: what works is
  non-cacheable on the CPU and flat in the GPU's MMU; a cacheable mapping
  with clean/invalidate was not tried).
- The interrupt: `I: irq 215 connected`, then
  `gc_irq: spi=183 intid=215 enable=1 cfg=1 target=0x01 self=0x01 prio=0xa0 group=0 pend=0 active=0 gicd_ctlr=0x1 typer=0xfc2c secext=1 gicc_ctlr=0x41 pmr=0xf0 route=ours`
  and `gc_irq: igroupr=0x00000000 (GICD_IGROUPR6) bit23=0 expect=1 mismatch`.
  **SPI 183 is routed to the A35 in group 1**: enable, priority and target
  read back as written, and the fence's interrupt arrived. `GICD_IGROUPR6`
  reads 0 from the non-secure side (RAZ, GIC-400 with the security
  extensions, `secext=1`), so `group=0` and `mismatch` are the view, not the
  group; `mismatch` with `route=ours` is the expected pair on this board.
  `cfg=1` has the trigger bit (bit 1 of the field) clear: level-sensitive,
  as configured; why bit 0 reads 1 was not looked into.
- 0x3A8: `W: AHB_CONTROL (0x3a8) reads 0xdeaddeac: the interconnect's
  pattern for an address no slave decodes`; `hw init: … AHB_CONTROL
  0xdeaddeae (absent: no slave at that address) INTR_ENBL 0xffffffff`;
  `gc diag: after-reset 3a8=0xdeaddeac 10c=0x01590880`, `after-init
  3a8=0xdeaddeae 10c=0x015d0880`. **Nothing decodes 0x3A8 in the GPU's
  non-secure window on this board** (no bit 0 to release), so the
  galcore-init-diff's suspect 1 does not apply and the
  `YAKOGL_STM32MP2_GC_AHB_RESET_RELEASE` opt-in is not needed. The fence
  retires without it. The reset took one attempt (`reset-attempt n=1
  004=0x7fffffff 000=0x00070100`).
- The result: `gc_fence: fence 1 irqs 1 elapsed 4169 us irq-latency 21 us
  (completed 1, wait 0)` and `gc_fence: PASS`, record `yk-record: 594b0206
  00000001 00000001 01001049` (kind APP, status 1, seqno 1, irqs 1, 0x1049 =
  4169 us from submit to the wait's return, which includes the wait's 1 ms
  polling step). The interrupt arrived 21 us after the submit
  (`gpu_busy_ns`). The image ended `mp2: board: run over: PSCI SYSTEM_RESET
  at 874 ms`; the next BL2 printed `Reset reason: System reset (SYSRST)
  (0x2074). Warm boot.`
  - `verdict handover fields=PASS el=2 m=0 c=0 i=0 x0=0x1 x1=0xf8099c78 pc=0xa000539c cntfrq=40000000 mpidr=0x80000000 psci=0x10001`
  - `verdict gc-irq connected=FAIL route=absent` (the parser's prefix defect above, fixed in `c7c06858`; with `I: ` stripped: `verdict gc-irq route=PASS:ours igroupr=mismatch`)
  - `verdict gc-fence model=PASS retired=PASS irq=PASS:1 final=PASS record=PASS:kind=2`
  - `verdict supply boot1=PASS:Warm:PADRSTF,VCORERSTF,VCPURSTF,SYSC1RSTF,C1RSTF boot2=PASS:Warm:PADRSTF,VCORERSTF,VCPURSTF,SYSC1RSTF,C1RSTF`
  - `board-stm32mp2.sh stm32mp257f-dk gc_fence rc=6 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=58s` (rc 6: the runner's stale card above, fixed in `3d9808f9`; the 2026-11-26 rerun, `Board verdicts` row 5, is rc=0)

### gc_clear: PASS, both clears read back through the resolve engine

- The same bring-up lines as `gc_fence`, then `gc_clear: target 256x128
  stride 1024 at GPU 0xfa860000`, two clears (submit, wait, read-back
  records `594b0504`-`594b0509`), and `gc_clear: 256x128 wrong pixels 0
  (clear 1 0, clear 2 0, guard 0)`, `gc_clear: PASS`, record `yk-record:
  594b020a 00000001 00000002 01000080` (kind APP, status 1, 2 clears, 256 <<
  16 | 128). Every pixel of both colours was right and both guard rows kept
  their poison: the resolve engine wrote the GPU's view of the carveout, and
  the CPU read the GPU's writes through its non-cacheable mapping with no
  maintenance (Q14: GPU-to-CPU visibility works with that mapping). End
  `PSCI SYSTEM_RESET at 894 ms`, then `Reset reason: System reset (SYSRST)
  (0x2074). Warm boot.`
  - `verdict handover fields=PASS el=2 m=0 c=0 i=0 x0=0x1 x1=0xf8099c98 pc=0xa000599c cntfrq=40000000 mpidr=0x80000000 psci=0x10001`
  - `verdict gc-irq connected=FAIL route=absent` (as for `gc_fence`, fixed in `c7c06858`)
  - `verdict gc-clear model=PASS readback=PASS:0 final=PASS record=PASS:kind=2`
  - `verdict supply boot1=PASS:Warm:PADRSTF,VCORERSTF,VCPURSTF,SYSC1RSTF,C1RSTF boot2=PASS:Warm:PADRSTF,VCORERSTF,VCPURSTF,SYSC1RSTF,C1RSTF`
  - `board-stm32mp2.sh stm32mp257f-dk gc_clear rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=45s`

### Q1, Q6 and Q8, as the board read them (2026-11-21)

- **Q6, `CNTFRQ_EL0`: 40000000 (40 MHz)**, the same in all five boots of
  our image (`mp2-handover: … cntfrq=40000000`; `timer 40000000 Hz` in the
  banners), matching what Linux showed. The system counter read
  144989186-147270173 ticks at `PRE_KERNEL_1` (3.6-3.7 s at 40 MHz).
- **Q1, the customer id: 0x15** (`identity …: customer 0x15`, the first
  read on this board; the ST row's expected 0x15). Also read: model 0x8000,
  revision 0x6205, product 0x80003, eco 0, date 0x20200106, time
  0x16282900, features 0xe0687ca5, minor0 0xc9799eff, minor1 0xfefbfadb.
- **Q8, what U-Boot hands over at `go`**: EL2; SCTLR_EL2 0x30c50830, MMU,
  D-cache and I-cache off (m=0 c=0 i=0, after the hook's `dcache off;
  icache off`); **x0 = 0x1**, not 0 as derived (U-Boot's `go` calls the
  entry with `argc - 1` and `argv + 1`: 1 for `go <addr>`), x1 = x2 = a
  U-Boot stack address (0xf8099c68-0xf8099c98 across boots, the argv
  pointer), x3 = 0xa0000000 (the load address); MPIDR 0x80000000
  (CPU 0); PSCI version 0x10001 (1.1). OP-TEE's SMC interface stays open
  after the hand-over: the watchdog SMCs (step 3) and the SCMI session
  (step 4) both work.

### How steps 7-8 were run and judged (2026-11-23)

Both images were built at `8fe07a2a` (banner `sample: build tree=8fe07a2a
table=6c5b8a70`, Zephyr `af17c0c8aa2a`) for
`stm32mp257f_dk/stm32mp257fxx/a35` with `-DYAKOGL_WERROR=ON`. `gc_triangle`
used its defaults (no `CONFIG_GC_TRIANGLE_LINEAR_OUT`) and was 103136 bytes.
`gl_test` was built with `-DCONFIG_GL_TEST_MP2_SET_HEAD=y` (head of 1 case,
`CONFIG_YAKOGL_STM32MP2_LIFETIME_S=100`) and was 2840528 bytes. Both ran on
the same lease, one after the other, with `tools/board-stm32mp2.sh` at the
same tip: `install`, then `run … gc_triangle`, then `run … gl_test_case1`.
As in steps 1-6, every run was `MP2_NO_CONSOLE=1`. The USART2 text was read
through connected's serial tools and saved as `console.mcp.txt` in each
record, line by line, verbatim. Left out of that file: BL2's image-load
`INFO` lines, the `optee msg` hex dumps, `gl_test`'s `px` picture rows and
its `display_power: rif` lines. The verdicts are `dk_verdict.py --expect
gc-triangle` / `--expect gl-case1` and `--expect supply` on that file, and
`tools/board-stm32mp2.sh judge <record> console.mcp.txt`.

The session's baseline was taken before `install` (dd of the card's
`u-boot-env`, sha256 `3a1fe755…a766e7`; `/boot` 25 files, listing digest
`dc6c9b99…`, the same as on 2026-11-21; no `/boot/yakogl`). The pristine
image that `install` kept has the same sha256. After both runs, the 16 KiB
of the two copies were written back from that image with the dd that
`install` printed as its undo, and `/boot/yakogl` was removed. The whole
512 KiB partition then read back as `3a1fe755…a766e7`, and `/boot` as the
same 25 files with the same digest. `status` then printed `install: absent`
and `left behind: nothing recorded`. The card was `mmcblk2` (type SD) and
the eMMC was `mmcblk0` throughout. The board was back in ST's Linux
(OpenSTLinux Weston) with Tailscale up. Every boot's BL2 printed
`Reset reason: System reset (SYSRST) (0x2074). Warm boot.`, so no supply
event occurred. The power path read as in steps 4-6: capability `0x8074`,
every SCMI status 0, `rcc gpucfgr 0x00000006 at entry`, released after 1
read, idle `0x7fffffff`, identity GC8000 0x6205 customer 0x15, `gc_irq: …
route=ours`, 0x3A8 absent (`0xdeaddeac`), one reset attempt.

**Step 7, `gc_triangle`: PASS.** The three-apex read-back passes on the
first run. The five check lines and the final line, verbatim:

```
gc_triangle: red apex   PASS (128,19) = ee0809ff
gc_triangle: green left PASS (35,111) = 09ee08ff
gc_triangle: blue right PASS (220,111) = 0908eeff
gc_triangle: outside     PASS (background kept outside the box and in the guard rows)
gc_triangle: covered     PASS 10506 pixels (8388..12582 expected)
gc_triangle: PASS (0 failing checks)
```

The record is `yk-record: 594b0209 00000001 0000290a 01000080`: kind APP,
status 1, 0x290a = 10506 covered pixels, 256 << 16 | 128. The run ended with
`mp2: board: run over: PSCI SYSTEM_RESET at 916 ms`. The 3D pipe drew into the
`gpu-reserved` carveout, and the CPU read it back through its Normal
non-cacheable mapping with no cache maintenance (Q14: GPU-to-CPU visibility
works for the 3D pipe too, not only for the resolve engine).

- `verdict handover fields=PASS el=2 m=0 c=0 i=0 x0=0x1 x1=0xf8099c98 pc=0xa0006690 cntfrq=40000000 mpidr=0x80000000 psci=0x10001`
- `verdict gc-irq connected=FAIL route=absent` (the parser's `I: ` prefix defect of steps 5-6, fixed in `c7c06858`; the line itself reads `route=ours`)
- `verdict gc-triangle model=PASS apex-red=PASS apex-green=PASS apex-blue=PASS outside=PASS covered=PASS final=PASS record=PASS:kind=2`
- `verdict supply boot1=PASS:Warm:PADRSTF,VCORERSTF,VCPURSTF,SYSC1RSTF,C1RSTF boot2=PASS:Warm:PADRSTF,VCORERSTF,VCPURSTF,SYSC1RSTF,C1RSTF`
- runner: `board-stm32mp2.sh stm32mp257f-dk gc_triangle rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=44s`
- judge: `board-stm32mp2.sh stm32mp257f-dk gc_triangle rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=pass:gc_triangle back_after=44s console=external`

**Step 8, `gl_test` case 1: PASS.** The first case through YakoGL's GL
core, the in-process compiler and the Vivante back end passes on the
board. It printed `gl_test: the first 1 case(s) of the regression set, from
case 1` and `gl_test: case 1 on the STM32MP257F-DK's GPU, skipping 10
(lifetime 100000 ms)`. All 10 checks were `ok` (orange centroid and apex,
background, cyan centroid, magenta via attribute 3, half inside/outside,
shift). Then, verbatim:

```
gl_test: case 1 uniform: PASS
gl_test: done
gl_test: the suite took 411 ms
```

The record is `yk-record: 594b0103 0001ff01 0000000a 00000000`: kind CASE,
case 1, no bad check (0xff), status 1, 10 checks. The sample's last line
is `gl_test: PASS`, and the run ended with `mp2: board: run over: PSCI
SYSTEM_RESET at 3308 ms`.

- `verdict handover fields=PASS el=2 m=0 c=0 i=0 x0=0x1 x1=0xf8099c68 pc=0xa01fb2e0 cntfrq=40000000 mpidr=0x80000000 psci=0x10001`
- `verdict gc-irq connected=FAIL route=absent` (the same parser defect, fixed in `c7c06858`)
- `verdict gl-case1 case1=PASS tally=FAIL:absent final=PASS record=PASS:kind=1`
- `verdict supply boot1=PASS:Warm:PADRSTF,VCORERSTF,VCPURSTF,SYSC1RSTF,C1RSTF boot2=PASS:Warm:PADRSTF,VCORERSTF,VCPURSTF,SYSC1RSTF,C1RSTF`
- runner: `board-stm32mp2.sh stm32mp257f-dk gl_test_case1 rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=57s`
- judge: `board-stm32mp2.sh stm32mp257f-dk gl_test_case1 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=pass:gl_test back_after=57s console=external`

**Found defect: the one-case image prints no `gl_test: all:` tally.**
`tally=FAIL:absent` is the only failing field of `gl-case1`. The board
passed the case, and the same result came from triangle-run on
2026-11-22. Two places expect the line: the step table (above) and
`gl_test/README.md:14-16`. The defect is in the image, not the parser.
`driver/samples/zephyr/gl_test/src/main_stm32mp2.c:132-135` sets `gl_case`
to `set[0]` when the head is a single case, so `gl_test_run()` runs that
case alone. Only the walk over a list prints `gl_test: all: …`
(`driver/tools/pvrlab/runner/src/lib.rs:408-415`, `all_line`). The sample
comment (`main_stm32mp2.c:39-40`) and its README promise the line anyway.

Proposed fix (not made here; code is outside this item). Choose one:

- make the one-case path print a one-case tally, `gl_test: all: <0|1> of 1
  cases failed …`, from `report()` (`main_stm32mp2.c:89-111`) when `one` is
  true. This keeps the kind-CASE single-case record that `dk_verdict.py`'s
  `record` check reads.
- or change the expectation: drop the tally from the step table and from
  `gl_test/README.md` for `SET_HEAD_CASES=1`, and make `dk_verdict.py`'s
  `tally` not judged (`tally=none`) when the log has no set walk.

The first is the smaller change. `result_of` already reads `gl_test: PASS`,
so the runner's `result=` is right either way.

Fixed (P9): `main_stm32mp2.c` prints the runner's `all_line` format for a
one-case run (`one_case_tally`, `0 of 1` or `1 of 1`); the first option was
taken. `CONFIG_GL_TEST_MP2_CASES` gives a shard's case list
(`tools/cts/mp2-gltest-shards.py` writes `shard-NNNN.conf`). It was confirmed
on the board on 2026-11-26 (gltest-board). The case-1 image, built from
origin/main `dd6cfa02` with `-DCONFIG_GL_TEST_MP2_SET_HEAD=y`, printed

```
gl_test: all: 0 of 1 cases failed (1 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 0 skipped, first skip case -1); precompiled hits 0, compiler runs 6
```

`dk_verdict.py --expect gl-case1` now reads `tally=PASS:0/1` (record
`20261126-0118-gl_test_case1_tally-d3a5c59e`, the step 8 row above; log
`tools/cts/log/2026-11-mp2-gltest-p9/tally/`). The record line is unchanged
(`yk-record: 594b0103 0001ff01 0000000a 00000000`). The shard images'
list path (`GL_TEST_MP2_CASES`, 50 cases) ran on the board in the same
session (`tools/cts/log/2026-11-mp2-gltest-p9/set/`).

## What these runs answer

Where the results are folded in: the pre-study's rows P6 and P7 (section 8),
its section 6 and its questions Q1, Q4, Q6, Q8, Q10, Q12 and Q14
(`docs/notes/pre-study-stm32mp257f-dk.md`), and the GC8000 section's "Read on
the board" list in `driver/docs/vivante-kernel-rust.md` (the RCC reset fix is
commit 2da6568d).

- Q1 customer id (step 4 prints it; expected 0x15, never read;
  pre-study `:134-136,816`);
- Q6 `CNTFRQ_EL0` from a CPU (steps 1-3 print `cntfrq=`; read 40 MHz) and
  SPI 183's route to the A35 (step 5's `gc_irq` line: `route=ours`, the
  fence's interrupt arrived) (pre-study `:479-480,821`);
- Q8 what U-Boot hands over at `go` (EL2, MMU/caches off, x0 = 0 with x1
  non-null; steps 1-4 print `mp2-handover:`) and whether the SMC interface to
  OP-TEE stays open (steps 3-4) (pre-study `:823`, `stm32mp2.c:43-45`);
- Q3 whether OP-TEE accepts our power requests without a panic: the
  capability reply (derived 0x8074), the SET_TIMEOUT-without-INIT question
  (step 3), the REE_KERNEL login question (step 4) (pre-study `:595-601,818`);
- the `RCC_GPUCFGR` reset bit's polarity, unconfirmed from RM0457
  (`rcc.rs:18-21`): step 4's reset-to-idle is the answer;
- Q14, the carveout's coherence with the A35 (pre-study `:829`): steps 5-6
  show a Normal non-cacheable CPU mapping with no maintenance works for the
  ring, the MMU tables and a resolve-engine write read back by the CPU.
  Step 7 shows the same for 3D-pipe output (the three apexes and the
  coverage read back right), and step 8 for a GL draw through the OSAL. A
  cacheable mapping was not tried;
- whether the ST row behaves like the i.MX8MP's end to end: **yes, for these
  steps**. Steps 5-8 passed on the board: the fence, the resolve engine, the
  3D pipe (`gc_triangle`'s five checks) and the GL core (`gl_test` case 1,
  10 checks). They are the proof before any CTS row (pre-study `:801-807`).
  What remains is the regression set and the dEQP-GLES2 sweep (P9, with the
  Q11 line-width decision);
- the supply check: every boot of steps 1-8 printed a warm SYSRST or IWDG1
  reason, never a power-on or brown-out one.

Out of this note's order: the display (P8, LTDC → DSI → ADV7535 → HDMI) is
`docs/notes/stm32mp257f-dk-display.md` and its bring-up note; the gl_test
regression set and the dEQP-GLES2 sweep (P9, the Q11 line-width decision) and
sign-off through `tools/board.sh` (P10) follow after these eight steps.
