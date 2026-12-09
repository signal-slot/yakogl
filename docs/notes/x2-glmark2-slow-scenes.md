<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->

# X2 board sessions: glmark2 terrain, shadow and refract

Development measurements on the Armadillo-X2 (i.MX 8M Plus, GC7000UL,
kexec-dev, never a row of `tools/cts/RESULTS.md`). The X2 stands in for the
Verdin i.MX8MP (away since 2026-11-16; same SoC and GPU), owner's rule of
2026-11-27, recorded rows included; every run's `meta.txt` says
`board_measured=Armadillo-X2 (i.MX 8M Plus, GC7000UL), stands in for the
Verdin iMX8MP`.

Per the owner's rule of 2026-12-06 this note keeps the **causes, the method
and the written stops only**: no ms a frame, no commit a run was measured at,
no board.sh verdict line, no record words and no picture value is written
here. A run's figures live in that run's commit message and issue; its raw
record stays under the gitignored, redacted `records/x2/<YYYYMMDD-HHMM>-<name>-<sha8>/`
(no board address, IP or UART path in it). The before commit of the
before/after pair is `72972ba4` (plan #355); it is named below only in the
run commands and the image build line. The figures removed from this note are in this file's git history before the commit
that removed them (`git show 248248749dd3:docs/notes/x2-glmark2-slow-scenes.md`), and the
rows that mattered are quoted in that commit's message.

**State, 2026-12-08: session A is not green.** The glmark2 half is complete
as console readings at one origin/main commit with `gc_tiled_rt` off and on
(2026-12-02), and all three scenes were measured at the before commit
(2026-12-08). On the board the knob moves no scene by more than the spread of
two runs of one arm; the pictures match by their means, and the knob-on
pictures on HDMI look right. The before-to-tip gain is large for shadow and
refract and real for terrain (causes below). Session A is not green because
no run ends `verdict=done` — one jump a turn from a lent machine, see "Why no
turn from a lent machine can make session A green" — and gl_test cases 3, 44
and 169 were not run with the knob on. That is the verdict `w6-default`
reads; W6 stays undecided, and W7 to W9 stay closed (whether tile status
works with the MMU off is still unanswered).

## Method

Images are built for `armadillo_x2/mimx8ml8/a53` from origin/main commits (a
`git worktree add --detach` of the commit, with that commit's own
`tools/cts/zephyr-modules.sh` in `ZEPHYR_MODULES` when it differs) and must
carry the watchdog marker `gc_wdog_arm: armed`; only the on images carry the
console line `glmark2: gc_tiled_rt=1 (tiled render targets; a measurement,
not a score)`. The dry run of the runner is read first, and the build check
finding the marker in the image stands in for seeing it on the console (it is
printed before the console starts). The loader `kexec_zephyr` and
`snvs_lpgpr` are gitignored and built on the worker (freestanding; here
`clang --target=aarch64-none-elf` with the Zephyr SDK's `ld.bfd`, as the SDK's
own gcc's default script fails the link). The runner's ssh must be the
connected ssh on `PATH`.

```sh
tools/cts/x2-glmark2-scenes.sh --commit 72972ba4 <outdir> terrain shadow refract
tools/cts/x2-glmark2-scenes.sh --commit origin/main <outdir> terrain shadow refract
# session A, on the commit that has gc_tiled_rt: the same, off then on
tools/cts/x2-glmark2-scenes.sh --commit origin/main --conf CONFIG_GLMARK2_GC_TILED_RT=y <outdir> terrain shadow refract
tools/cts/x2-scene-table.py <outdir>          # rows, --before <sha8> for pairs
X2_STOP_APPS=1 tools/cts/x2-glmark2-scenes.sh --commit origin/main <outdir> terrain shadow refract
```

`x2-glmark2-scenes.sh` runs `tools/board.sh x2 run` (kexec-dev) once per scene
with a PERF-page selector run each, and `x2-scene-table.py` reads one scene a
run, so a three-scene image gives its first scene only and the image's sha8
stands in the commit column. A session from a lent machine has **one jump a
turn** (below), so its runs are instead one three-scene image
(`CONFIG_GLMARK2_ARGS="-b terrain -b shadow -b refract"`) in one
`tools/board.sh x2 run <image> records/x2 <name>`, with `BOARD_HOST` from the
lease, `tools/cts/x2-ping` first in `PATH` and `X2_CONSOLE_LOG` naming a file
filled from the lease's serial tool; the figures come off the console
(`glmark2-frame:`, `yk-record:` lines), and no PERF page is read. The gl_test
images of session A are built with
`IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh gt0-on 0 -DCONFIG_GL_TEST_GC_TILED_RT=y`
(`SEL=3`, `SEL=44`) and `gt144-on 144` (`SEL=25`).

The board rules of the plan bind: `target:x2` plus the read-only
`target:x2-console` (never a character, break or line pulse sent to it;
`target:x2-display` is observation only), reachability checked from the
leased worker before any jump; never `NETBOOT_NO_WATCHDOG=1`; never write the
eMMC boot partitions, the U-Boot environment or swupdate; install and persist
nothing; leave the board as found; if it does not come back within the
runner's limit, stop, release and report that it needs a person, no retry. A
`not_back` ends the session (the run sheet's stop rule).

## What the board showed (causes)

- **Terrain's frame is the GPU's.** Each frame is dominated by the wait for
  the GPU's fragment shading (rank 1, `gc-slow-terrain.md`), not by the
  target layout. `gc_tiled_rt` neither wins nor loses: its early depth
  removes almost nothing, because `make_grid`'s draw order already sits at
  the overdraw floor (`gc-terrain-overdraw.md`), and by parts the `gc frame`
  wait falls at the low end of that model while the swap and the program
  setup, `gc rest` and emit CPU cost give part of it back. The `gc tiled
  copy` step is plan #328's RS copies: it is there with the knob off too, so
  it is not the knob's cost (the 2026-11-29 reading that it costs the RS
  round trip as CPU was corrected by the knob-off run of 2026-12-01). The
  PERF pages that would separate the parts were never read.
- **Shadow and refract were CPU-resolve bound at the before commit and are
  now swap bound.** At the before commit both spend nearly the whole frame in
  glmark2's `textures` step: the CPU depth resolve of the 1600x1200 depth
  texture (cause 1 of `gc-slow-shadow-refract.md`), measured on the board for
  the first time on 2026-12-08. At the tip the GL side of both frames is tiny
  and the frame is the swap's fence wait at the display's pace; the gain is
  plan #328's depth-texture path (wide loads in the resolve, the resolve
  waiting on its own kick, no cache maintenance on the carve-out). Shadow's
  frame is two display periods, so the present may be rounding the GPU time
  and the GPU time may lie under one period. Both runs log `dtpu mode 4`
  (the depth view).
- **The knob takes no draw of shadow or refract**, as the host said
  (`gc-tiled-wire.md` "Status", `tests/gc_scene_kicks_tiled.rs`): their on
  runs are the control. Shadow's depth-only pass does take W12a's no-colour
  arm from `44d81e41` on, which does not move the board time.
- **Terrain's before-to-tip gain** is plan #328's fence IRQ wait, one kick a
  mipmap chain and the RS copies: the `gc frame` wait roughly halves and
  program setup falls, while the swap stays; terrain's frame is still the
  GPU's.
- **Pictures.** The crc16 differ between every pair of runs (on/off, and two
  runs of one arm), because each scene's last frame depends on the time at
  which it was drawn; the crc16 follows the frame's time, not the knob. By
  the picture value's rule (`driver/docs/glmark2.md`, "The picture value")
  the mean decides, and the means agree within one level a channel; no arm
  is black; shadow's five probes are equal off and on. The knob-on pictures
  seen on HDMI on 2026-12-02 are right: terrain's hills whole with no tile
  pattern, the horse with its shadow, the refracting bunny.
- **A run whose HDMI is not scanning out** prints
  `the LCDIF is not scanning: nothing to adopt` and a refused swap buffer on
  every swap; the frame is still rendered and copied, so the swap column
  hardly moves, but it is not a picture-on-HDMI run, and two runs of one
  before image differed inside the `gc frame` wait — whether the display
  state is the cause is not known, and the gain stands either way.

## Chronology of the sessions

### No measurement, no jump made (2026-11-11)

No row exists; nothing here is a ms a frame. The session that follows the
dtpu session checked reachability before any jump and stopped: `ping` by the
board's name failed (name resolution), ssh reached the board only through
the forward connected makes for one turn with a per-task key kept in a tmpfs,
and the farm node's own key was not persisted — the same state in which a
later jump ended `not_back` although the board came back in Linux. The board
was left as found. The earlier `not_back` runs came from the runner losing
the board, not from a measured hang; they gave no ms a frame either.

### Second to eighth attempt (2026-11-12 to 2026-11-16): still no measurement

Seven turns, the same three facts each time: the worker carried no
`target:x2`/`target:x2-console` lease, so `getent hosts armadillo` returned
nothing and `tools/board.sh x2 status` stopped at `BOARD_HOST` unset; no jump
was made, no image built, the board was not touched. `ask_farm` named the
access route (root over Tailscale, logins from a fixed set of farm nodes,
the CP2102N console read-only on another node) which did not include these
workers. On the host, W1 to W5 of `gc-tiled-wire.md` behind `gc_tiled_rt`
(`gc_debug_set_tiled_rt`, default off) were on main; the earlier closed pull
requests for this item (a tiled chain layout with no caller, the W8/W9
fast-clear word builders, `depth_dump.rs`) failed CI and were not reused.

### Stop, 2026-11-21 (plan #355)

No X2 measurement; no run, no image, no jump, the board untouched, because
the X2 (farm resource `armadillo-x2`) has been **turned off on the farm
since 2026-11-17**, so no session could lease or reach it; behind that the
2026-11-11 reachability cause still held. Plan #355's acceptance c5 accepted
this written stop. Commands to run when the board returns: the ones in
"Method" (the before commit, the tip, and the tip with
`CONFIG_GLMARK2_GC_TILED_RT=y`).

### Stop, 2026-11-24 (plan #355, item x2-before-now)

No jump; nothing staged or copied; the board left as found, up on Linux.
Reachability, the cause of the 2026-11-11 stop, was cleared: from the leased
worker ssh logged in and `board.sh x2 status` read the board free (no lease,
runlevel `default`, kexec not loaded). The before terrain image built (the
marker present). What stopped it: **an application container runs on the
board** — the podman container `slint-launcher`, autostarting at every boot —
and `board.sh x2 run`'s readiness check (`x2_kexec_ready`, "nobody's
application running": a crash-route jump ends a container without a
shutdown) refuses the jump (rc 3, `something is running (containers 1)`).
Stopping the container or its autostart was not this item's to do (leave the
board as found, persist nothing), so the run stopped at the first scene in
the readiness read, before any copy. On the way (not causes): `kexec_zephyr`
and `snvs_lpgpr` must be built on the worker first, and `board.sh`'s ssh must
be the connected ssh. A session needs the launcher's autostart off for the
session — the owner's decision, not an agent's.

### Session A: stop, 2026-11-25 (plan #355, item x2-session-a), and the rerun stop the same day

The full lease set (x2, x2-console read only, x2-display) reached the board;
ssh logged in and the status read showed no lease and the board up — and
`podman ps` still listed `slint-launcher`, so no run was started: it would
end at rc 3 before staging, as on 2026-11-24. Not run, so not answered: the
knob-on picture match, gl_test 3, 44 and 169, the RS rate of an 800x600 tiled
copy, early depth under a TILED colour target, and TS with the MMU off (the
W7-W9 gate stays closed). Three more leased workers the same day read the
same container; the stop held. The owner did not answer; the attempts left no
record, because no run started.

### Update, 2026-11-27 (plan #417, item x2-runner-app): the runner stops the containers for a run

The stop above is lifted in `tools/board.sh` (`c10c1936`): `X2_STOP_APPS=1`
is the opt-in; once every other readiness word holds, the runner lists the
running containers, prints and records the undo (`podman start <name>`)
before anything changes, stops them, re-reads the readiness (it must say no
containers before anything is staged), and after the jump records whether
each came back, running the recorded undo once if not. Autostart, the
container config and the rootfs are never touched; unset or `0` keeps the old
refusal exactly. `tools/board_selftest.sh` pins all of this against a fake
board. The read-only probe of 2026-11-27 found the board with no container
running and the containers' autostart off, so the sessions can run as the
board is; in each record check `board_measured=`, and when the opt-in acted,
the `undo=`, `app_stop=` and `app_back=` lines of `meta.txt`.

### The crash route's interrupt check refused the jumps, 2026-11-27 (plan #417)

Plan #417's first two X2 sessions (case 222 `dtpu` and the glmark2 before
run) reached the board and were refused at the jump by the crash route's
interrupt check: `crash_irq_check` and its measured-chip list
`crash_irq_chips` in `driver/tools/kexec-zephyr/crash_irq.h` (`84e7adff`,
wired into `kexec_zephyr --crash` by `4c0626d1`, measured on the NanoPC-T6).
The X2 keeps handlers on two chips the T6 does not (`gpio-mxc` and
`irqsteer`), so their `/proc/interrupts` rows were outside the list: the
loader printed "an interrupt is left on a chip the crash route was not
measured with ... not triggering", brought the CPUs back and unloaded the
crash image; the runner's `not_back` line then reports a jump that never
happened. **Fixed in `fa8dcf85`: `crash_irq.h` takes a per-board chip list**
picked from the device tree's compatible string (`fsl,imx8mp` adds the two
chips; any other board keeps the T6 list). The two chips are MMIO chips that
set no irq bus lock; the evidence for them is the X2's own pre-check crash
jumps. With the X2 list the loader prints `crash: i.MX 8M Plus (fsl,imx8mp):
gpio-mxc and irqsteer rows are let through`, and the first jump with it is
watched for that line on the X2 console. The full session records are
`gc-depth-sample.md` ("The X2 session of 2026-11-27") and
`gc-slow-shadow-refract.md`.

### Stop, 2026-11-27 (plan #355, item x2-before-rerun): the board came back, but not to this worker's ssh key

The first jump with `fa8dcf85`'s loader held (the X2 list printed), the
before terrain image ran to `glmark2: PASS` on the console with the crash
list letting the jump through, the board reset by the watchdog and came back
to Linux — and then **refused this task machine's ssh key**: the key
connected installs for a task machine goes into `/root/.ssh` on the board's
tmpfs overlay; only the farm nodes' keys are persisted, so every reboot drops
it. The runner waited its bound and wrote the not_back verdict; under the
session rule there was no retry, and the later scenes, the tip run and the
PERF-selector runs were not started. The board does **not** need a power
cycle — its console shows Linux at the login prompt — it needs a login that
survives the reboot (a farm node's key, or the task key kept across the run's
reboot; both are owner decisions, and this item persists nothing). LPGPR
holds what the run wrote across the reset. With the key installed once a
turn, a task machine gets at most one jump a turn, and `board.sh` can never
read that jump's record: this is the cause the runs from here on end in
console figures and no `verdict=done`. A later turn of the same worker read
the board back up with no container; no further jump was made, as it would
lose the key the same way.

### The plan #413 i.MX8MP stand-in common set (2026-11-27, item x2-slow-dfabc888)

The Verdin i.MX8MP is off the farm (farm rule of 2026-11-27), so the stage-2
i.MX8MP common set (GM: glmark2-es2 800x600, 33 scenes; GT: gl_test) at the
then-current origin/main ran in its place, **measured on the Armadillo-X2**,
through `tools/cts/x2-common.sh`, which writes the marker
`measured-on: armadillo-x2` into every record it makes. The slow scenes of
issues #15 and #1106 are read from that run's record (the figures are quoted
in the 2026-12-08 commit that removed them from this note); they are recorded
there, not judged. That run's GM row was `not_back`: `board.sh`'s return
check pings the board host, which is an ssh alias no ping answers under a
lease, so the bound passed and the tree stopped before GT — the cause and the
ssh ping shim answering in its place are in the messages of `5b88ff782` and
`3dbc4ac9f`; a later run completed GM and GT.

### Stop, 2026-11-29 (plan #355, third try): the board was not reachable, no jump

Checked before any jump, as the plan's rule asks: the board's name did not
resolve, `BOARD_HOST` was unset (no lease reached this task) and the worker
had no ssh key for the board. No jump, no image; the board was not touched.
No ms a frame exists from this task. Host side: W1 to W5 of `gc-tiled-wire.md`
(and W10) are on main behind `gc_tiled_rt` (default off) with their tests;
what is left is the board session, from a worker holding a lease.

### Session A, knob on, 2026-11-29: measured on the Armadillo-X2, from the console

A kexec-dev development run; the leases were x2, x2-console (read only) and
x2-display; reachability checked first; a knob-on three-scene image built
from the tip of the day (the marker found in the image, `jump=ok`, no
container to stop). **One image, three scenes, one jump** — the lent
machine's key is only in the board's tmpfs and goes with the reset, so the
turn has one jump; `X2_KEEP_KEY` would persist the key, and the plan's rule
is to persist nothing. The console showed the three scenes run and pass, no
GL errors, no GPU reset and no refused draw, then the watchdog reset and
Linux at the login prompt; the record words equal the later knob-off runs'.
board.sh ended not_back after its wait (the key again); the board needed no
person. The reading: terrain's knob difference was inside one run's spread
(early depth removing almost nothing, as `gc-terrain-overdraw.md`'s model
said — the model's range, not a measured one, is quoted there); shadow and
refract unchanged (the host said so: no draw of theirs qualifies for a tiled
shadow); the picture means match; and it is **not** a green session A (no
`verdict=done`, no PERF page, gl_test 3, 44 and 169 not run, and the off arm
was at a different commit than this on arm). Left then: the off arm at the
same commit, the before run of shadow and refract, and the gl_test cases.

### Session A, knob off at the tip, 2026-12-01 (plan #355, item x2-session-a-rerun): measured on the Armadillo-X2, from the console

Verdict of this section, replaced by the one of "Session A, knob on at the
tip, 2026-12-02" below (the line `w6-default` reads): not green on
2026-12-01, because of one jump a turn, the off and on arms being from
different origin/main commits, and gl_test cases 3, 44 and 169 not run. What
was measured does not speak against the knob: with `gc_tiled_rt` on, no scene
moves more than a small fraction of the frame, and the picture means match.

The off arm at the tip of the day (a three-scene image, no knob, built with
`image build: YAKOGL_SAMPLE_TREE=<tip>`; the tip then contains `25fa1a96`, so
does the 2026-11-29 on arm). One image, three scenes, one jump; the console
showed all three scenes pass, and the board refused the key after the reset
again (connected's key install was asked for once during the runner's wait
and was not permitted; nothing was persisted), so the run ended not_back and
`INDEX.txt` holds the record decoded from the console's line. Readings: the
three scenes again pass at the tip; **the `gc tiled copy` step is not the
knob's cost** (it is reported with the knob off as well — plan #328's tiled
copies by the RS), so the 2026-11-29 reading of it as the knob's CPU cost
does not hold; the knob's CPU side is the emit and program setup. The crc16
of the two off runs differ from each other, following the frame's time, not
the knob; `target:x2-display` was not read while the scenes ran this turn, so
no picture was compared by eye. Not answered: `verdict=done`, the PERF pages,
the on arm's page 4 fallbacks, gl_test with the knob on.

### Session A, knob on at the tip, 2026-12-02 (plan #355, item x2-session-a-rerun): measured on the Armadillo-X2, from the console

**session A not green: no run ends `verdict=done` (the lent machine's ssh key
is lost at the reset, one jump a turn) and gl_test cases 3, 44 and 169 were
not run with the knob on.** That line is the verdict `w6-default` reads. The
glmark2 half of session A is now complete as console readings at one commit,
and it does not speak against the knob: on minus off is under the spread of
two runs of one arm for every scene, the picture values match by their means,
and the knob-on pictures were seen on HDMI and are right.

The on arm is the off image's build with `-DCONFIG_GLMARK2_GC_TILED_RT=y` at
the same tip commit as 2026-12-01, so the pair is one commit; the console
printed the `gc_tiled_rt=1` line; the scenes pass with no GL errors, no GPU
reset and no refused draw, and the record words equal the off arm's. board.sh
again ended not_back (key lost at the reset; `INDEX.txt` decoded from the
console line; the console shows the login prompt, no second jump). By parts
the signs repeat 2026-11-29: the `gc frame` wait lower with the knob on, the
swap higher, program setup, `gc rest` and emit a little higher CPU; the
early-depth gain is no larger than that, the low end of the model's, and the
PERF pages that would separate the parts were not read. Two on runs and two
off runs of the same arms differ by small fractions of the frame, so the
knob's difference is inside the spread of repeated runs. `x2-scene-table.py`
again finds no pair (one scene a run; the off record went with its turn's
scratch space). Left for session A to be green: gl_test cases 3, 44 and 169
with the knob on (the run sheet's images), and a `verdict=done` with the PERF
pages, which needs ssh after the reset a lent machine does not get.

### Session A, gl_test knob off/on at the tip, 2026-12-03 (plan #355, item x2-gltest-knob-on): measured on the Armadillo-X2; stop after one jump

**session A not green, 2026-12-03: the first run, gl_test case 3 with
`gc_tiled_rt` off, passed on the console and ended `not_back`. The run
sheet's stop rule ends the session at a `not_back`, so no `gc_tiled_rt` on
run was made.** The cause is the one of 2026-11-29 to 2026-12-02: the lent
machine's ssh key lives only in the board's tmpfs `/root`, so it is gone
after the reset, and `board.sh`'s return check cannot log in. That line
replaces the verdict of 2026-12-02 for `w6-default`. W6 stays undecided and
W7 to W9 stay closed.

The four gl_test images (gt0 and gt144, each off and on) built from the tip
of the day from a detached worktree, every image carrying the marker and only
the on images the `gc_tiled_rt=1` line; the loader rebuilt the same way. No
glmark2 image was built: the session stopped before the glmark2 arms. The
tip then contained `44d81e41` (W12a: with the knob on, a depth-only pass gets
a super-tiled depth surface and early depth) and `8ba73f25`
(`gc_tiled_chain`, default off), so the knob-on glmark2 readings of 2026-12-02
do not stand for this tip: shadow's depth pass now takes the knob. Case 44,
case 169 and the glmark2 arms off and on were not run (stop rule); case 3's
off run passed all checks on the console, and no run has `verdict=done`.

### Stop, 2026-12-04 (plan #355, item x2-session-a-c): no jump made, session A not run again

Written stop: no new measurement. This lent machine cannot build an
armadillo_x2 image (it has no Zephyr workspace, no west and no Zephyr SDK:
`ZEPHYR_WS` is unset and the dependency cache holds no Zephyr tree), and a
jump from a lent machine cannot end `verdict=done` either (the board drops
the lent key at the reset). Step 0, reachability: ssh to the leased X2
worked, the board was free and was left as found; the console was not opened.
Previous turns already measured these (console readings, no `verdict=done`):
terrain at the before commit (2026-11-27), and terrain, shadow and refract
with `gc_tiled_rt` off and on at one tip commit (2026-12-01/02). What session
A still needs: a worker that has the Zephyr workspace and SDK
(`tools/setup-gate-host.sh --check`), so that it can build the images, and a
key that the board keeps across the reset (a farm node), so that a run can
end `verdict=done`. Then shadow and refract at the before commit and gl_test
3, 44 and 169 with the knob on can run.

### Before run at the before commit, 2026-12-08 (plan #355, item x2-baseline): measured on the Armadillo-X2, from the console

**All three scenes measured at the before commit in one jump, from the
console; the tip side of the before/after pair is the knob-off reading at the
2026-12-01 tip above. The run ended not_back for the known cause (the lent
machine's key is lost at the reset); the board came back to the login prompt
and needs no person.**

The image was a detached worktree of `72972ba4` built with that commit's own
`tools/cts/zephyr-modules.sh` (three scenes, no knob, the marker present; the
`image build:` line names the commit), the loader and runner from a later tip
(the same command). Console: the three scenes ran and passed — `glmark2:
PASS`, no GPU reset, no GL error, no refused draw — after
`sample: build tree=<before>`. HDMI was **not scanning out** on this run
(`the LCDIF is not scanning: nothing to adopt` on every swap, the display
refusing the window's buffer), so it is not a picture-on-HDMI run, and the
same image at the 2026-11-27 jump had adopted the display; the frame is
still rendered and copied, and two runs of one before image differ inside the
`gc frame` wait — the cause of the difference is not known and the gain
stands either way.

What the before run showed (causes; the ms are in the run's commit message):

- **Shadow and refract:** at the before commit both spend nearly the whole
  frame in glmark2's `textures` step — the CPU depth resolve — and the rest
  of the frame is a small GL side plus the swap. At the tip the GL side of
  each is small and the frame is the swap (the display's pace). The gain is
  plan #328's depth-texture path (wide loads in the resolve, the resolve
  waiting on its own kick, no cache maintenance on the carve-out), measured
  on the board for the first time at the before commit; it is the resolve,
  nothing else moved.
- **Terrain:** the `gc frame` wait (for the GPU's kicks) roughly halves and
  program setup falls; the swap stays. That is plan #328's fence IRQ wait,
  one kick a mip chain and the RS copies; terrain's frame is still the GPU's.
- **Not measured:** the current origin/main tip (one jump a turn: the key is
  lost at the reset). Its image is built and ready with the same command and
  the marker present; no PERF page was read and no run ends `verdict=done`,
  for the reason the next section gives.

## Why no turn from a lent machine can make session A green

Session A is green only when every run ends `verdict=done`
(`gc-tiled-wire.md`, "Green, and a picture match"). That needs ssh after the
reset. A `not_back` stops the session (`gc-tiled-wire.md`, "The stop rules").
A lent task machine's key is put into the board's tmpfs `/root/.ssh` for one
lease and is lost at the first reset, so its first run always ends
`not_back`. This has happened in every turn since 2026-11-29 (2026-11-29,
2026-12-01, 2026-12-02 and 2026-12-03). The rule "persist nothing" forbids
the one remedy the scripts offer (`X2_KEEP_KEY`, `persist_file`). Only these
routes can make session A green, and each needs the planner or the owner:

1. A session from a worker whose key is already persisted on the board (the
   farm nodes' keys, persisted on 2026-11-06), running the whole run sheet
   in one lease: 8 jumps with three-scene glmark2 images, or more with the
   PERF pages.
2. An owner decision allowing `X2_KEEP_KEY` for one session (persist, then
   restore byte for byte, as `tools/cts/imx8mp-gles3-board.sh` does), or
   connected installing the lease key again after each reset.
3. A changed green rule for the X2 that accepts the console's verdict record
   (the `CASE ... status 1 (pass)` line and the `PASS` line) in place of
   `verdict=done`. That rule would belong in `gc-tiled-wire.md`, which this
   item does not touch.

Until then, each turn adds one console reading.

## What is left

Rerun from one of the nodes that log in (see the checks above), with
`target:x2` and `target:x2-console` leased, the commands of "Method": the
tip run of the before/after pair (its image built and marker-checked on
2026-12-08), and session A's gl_test half. The per-scene expectations from
the host profile stay in `imx8mp-glmark2-cpu.md` ("Slow scenes on the board")
and `gc-slow-host-counts.md`. On the host the knob changes terrain's streams
and, since W12a's no-colour arm, shadow's depth pass (a super-tiled depth
surface with early depth, sampled in place;
`tests/gc_scene_kicks_tiled_rt.rs`; `gc-tiled-wire.md`, "Status"). Refract
renders the same streams off and on, so session A's on run of it is a
control, not a gain; shadow's on run is also the first board answer to
W12's question (the texture unit reading a PE-written super-tiled depth
surface with the MMU off).
