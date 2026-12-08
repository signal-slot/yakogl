<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->

# X2 board session: terrain, shadow and refract (plan #328, 2026-11-10)

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `9698dd11`, `9301a7d3`, `0a20645a`, `fe72e2a9`, `f1eb2730`, `1ced3f69`, `af17c0c8aa2a`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Development measurements on the Armadillo-X2 (kexec-dev, never a row of
`5eec24ad5:tools/cts/RESULTS.md`). Tool: `tools/cts/x2-glmark2-scenes.sh`, images
built for `armadillo_x2/mimx8ml8/a53` with the watchdog marker
`gc_wdog_arm: armed` (the dry run found it in the image).

**Latest (2026-12-02): session A not green.** Both arms are now measured at
one commit, origin/main `5ebda616`: terrain 153.335 ms a frame with
`gc_tiled_rt` off and 153.261 on, shadow 33.328 and 33.327, refract 46.586
and 46.520. All figures come from the console. The knob moves no scene by
more than 0.1 ms, the pictures' means match, and the knob-on pictures on
HDMI look right. Not green because no run ends `verdict=done` (the lent
machine's key is lost at the reset, one jump a turn) and gl_test cases 3,
44 and 169 were not run. See "Session A, knob on at the tip, 2026-12-02"
at the end.

## At dfabc888 (plan #413, i.MX8MP stand-in common set)

The Verdin i.MX8MP is off the farm, so the stage-2 i.MX8MP common set at
origin/main `dfabc888` was measured on the Armadillo-X2 (same i.MX8MP SoC
and GC7000UL GPU), with `tools/cts/x2-common.sh`. The slow scenes of issues
#15 and #1106, as run-x2-common (plan #413) reported them:

| scene | ms/frame | source |
|---|---|---|
| terrain | 164.01 | run-x2-common, `dfabc888`, measured on the Armadillo-X2 |
| shadow | 83.44 | run-x2-common, `dfabc888`, measured on the Armadillo-X2 |
| refract | 117.69 | run-x2-common, `dfabc888`, measured on the Armadillo-X2 |

That run reported a score of 46, but its GM row was `not_back`, so these
figures are not from a completed common record. The record
`records/imx8mp/common-dfabc888/` (measured-on: armadillo-x2) was not
readable where this was written. A later run, run-x2-common-2, completed GM
and GT; docs-one-commit replaces the figures above with that completed
run's. They are recorded here, not judged.

## Result: no measurement, no jump was made (2026-11-11)

No row exists, for either commit; nothing here is a ms a frame. The
session that follows the dtpu session checked reachability before any jump
and stopped:

- `ping -c1` by the board's name failed ("Temporary failure in name
  resolution"): the task machine does not reach the board directly.
- ssh to the board worked only through the forward connected makes for one
  turn, with a per-task key kept in a tmpfs, not with the farm node's
  persisted key. That is the same state in which the dtpu session's jump
  ended in `not_back` although the board came back in Linux.
- `tools/board.sh x2 status` ran (no lease, board clock readable); no jump
  and no image was built or run. The board was left as found.

The earlier `rc=5 verdict=not_back` runs (terrain at `de737051`, then the
dtpu session) came from the runner losing the board, not from a measured
hang; they give no ms a frame either.

## Second attempt (plan #355, 2026-11-12): still no measurement

The worker that ran this item (no `target:x2` lease in the
task) could not reach the board either, so no jump was made and no image was
built for the board:

- `getent hosts armadillo` returned nothing (the name does not resolve here).
- `tools/board.sh x2 status` stopped before touching the board:
  `BOARD_HOST: set BOARD_HOST=` (the runner's own message: the variable was unset) (the task carried no
  board access).
- `ask_farm` answered that the board is reached as root over Tailscale and
  accepts logins only from a fixed set of farm nodes, which did not include
  this task's machine; its serial console (CP2102N) is plugged into another
  farm node and is read-only.

The board was not touched. The work that did not need it is on the host:
`docs/notes/gc-tiled-wire.md` W1 to W5 behind the `gc_tiled_rt` knob
(`gc_debug_set_tiled_rt`, default off), see its "Status" section. The
off/on pair of its "session A" is what the board still has to run.

## Third attempt (plan #355, 2026-11-13): still no measurement

Same worker, same state: `getent hosts armadillo` returned
nothing and `tools/board.sh x2 status` stopped at `BOARD_HOST` unset (no
`target:x2` lease reached the task). No jump was made, no image built, the
board was not touched. W1 to W5 were already on main (`9cdeff6d`), so there
was nothing left to build on the host for this item. A rerun of the item on
the same worker later that day (main at `2aee4c92`) found the same three
facts and did nothing else.

## Fourth attempt (plan #355, 2026-11-13): still no measurement

The same worker again: `getent hosts armadillo` returned nothing and
`tools/board.sh x2 status` stopped at `BOARD_HOST` unset (no `target:x2` or
`target:x2-console` lease reached the task). No jump, no image, the board was
not touched. W1 to W5 are on main (`9cdeff6d`); the earlier closed pull
request for this item only added case 243 probe helpers to `ts.rs` and failed
CI, and was not reused.

## Fifth attempt (plan #355, 2026-11-13): still no measurement

The same worker again, no `target:x2` or `target:x2-console` lease in the task:
`getent hosts armadillo` returned nothing and `tools/board.sh x2 status`
stopped at `BOARD_HOST` unset. No jump, no image, the board was not touched.
W1 to W5 are on main; the earlier closed pull request (`9698dd11`, a tiled
chain layout in `tex_layout.rs` with no caller) failed CI and was not reused.

## Sixth attempt (plan #355, 2026-11-13): still no measurement

The same worker again, no `target:x2` or `target:x2-console` lease in the task:
`getent hosts armadillo` returned nothing, `tools/board.sh x2 status` stopped
at `BOARD_HOST` unset, and `ask_farm` for the board's login timed out. No
jump, no image, the board was not touched. `gc_tiled_rt` (W1 to W5) is already
on main, so no host change was made.

## Seventh attempt (plan #355, 2026-11-15): still no measurement

The same worker again, no `target:x2` or `target:x2-console` lease in the task:
`getent hosts armadillo` returned nothing and `tools/board.sh x2 status`
stopped at `BOARD_HOST` unset. No jump, no image, the board was not touched.
`gc_tiled_rt` (W1 to W5) is on main, so no host change was made. The earlier
closed pull request (`cf0709ff`, the W8/W9 fast-clear word builders in
`rs_clear.rs` with no caller) failed CI and was not reused: W7 to W9 wait for
session A.

## Eighth attempt (plan #355, 2026-11-16): still no measurement

The same worker again, no `target:x2` or `target:x2-console` lease in the task:
`getent hosts armadillo` returned nothing and `tools/board.sh x2 status`
stopped at `BOARD_HOST` unset. No jump, no image, the board was not touched.
`gc_tiled_rt` (W1 to W5) is on main, so no host change was made. The earlier
closed pull request (`9301a7d3`, `depth_dump.rs`, a pure module with no
caller) failed CI and was not reused.

## What is left

Rerun from one of the nodes that log in (see the checks above), with
`target:x2` and `target:x2-console` leased:

```sh
tools/cts/x2-glmark2-scenes.sh --commit 72972ba4 <outdir> terrain shadow refract
tools/cts/x2-glmark2-scenes.sh --commit origin/main <outdir> terrain shadow refract
# session A, on the commit that has gc_tiled_rt: the same, off and then on
tools/cts/x2-glmark2-scenes.sh --commit origin/main --conf CONFIG_GLMARK2_GC_TILED_RT=y <outdir> terrain shadow refract
```

The per-scene expectations from the host profile stay in
`imx8mp-glmark2-cpu.md` ("Slow scenes on the board"). On the host the knob
changes terrain's streams and, since W12a's no-colour arm, shadow's depth
pass (a super-tiled depth surface with early depth, sampled in place;
`tests/gc_scene_kicks_tiled_rt.rs`; `gc-tiled-wire.md`, "Status"). Refract
renders the same streams off and on, so session A's on run of it is a
control, not a gain; shadow's on run is also the first board answer to
W12's question (the texture unit reading a PE-written super-tiled depth
surface with the MMU off).

## Stop, 2026-11-21 (plan #355)

**No X2 measurement was made. The rows below are stop rows, not
measurements: no run, no image, no jump, the board was not touched.**

Cause: the X2 (farm resource `armadillo-x2`) has been turned off on the farm
since 2026-11-17, so no session could lease or reach it. Behind that stands
the earlier cause of the 2026-11-11 stop, which also still holds until it is
checked again from a leased worker: the task machine could not reach the board
by name and had no persisted key (see above). Plan #355's acceptance c5
accepts this written stop.

Commits that would be measured:

- before: `72972ba4`;
- tip of the day: `c3122ede` (`git rev-parse origin/main` as the refs of this
  task's clone show it; the integration tip the work started from is
  `e07d066a`). Session A uses one commit of `origin/main` that carries
  `gc_tiled_rt`, knob off and on.

Commands to run when the board returns (the order and checks of
`gc-tiled-wire.md`, "Session A: the run sheet": reachability from the leased
worker first, then `tools/board.sh x2 status`):

```sh
tools/cts/x2-glmark2-scenes.sh --commit 72972ba4 <outdir> terrain shadow refract
tools/cts/x2-glmark2-scenes.sh --commit origin/main <outdir> terrain shadow refract
# session A: the same commit, knob on
tools/cts/x2-glmark2-scenes.sh --commit origin/main --conf CONFIG_GLMARK2_GC_TILED_RT=y <outdir> terrain shadow refract
tools/cts/x2-scene-table.py <outdir>
```

`x2-glmark2-scenes.sh` runs `tools/board.sh x2 run` (kexec-dev) per scene.

Stop rows (ms a frame `-`; the form of the stop rows of `x2-scene-table.py`,
no `gc_tiled_rt` knob in the older image):

| commit | gc_tiled_rt | scene | ms a frame | FPS | verdict line |
|---|---|---|---|---|---|
| 72972ba4 | - | terrain | - | - | verdict= stop: board turned off, no verdict line |
| 72972ba4 | - | shadow | - | - | verdict= stop: board turned off, no verdict line |
| 72972ba4 | - | refract | - | - | verdict= stop: board turned off, no verdict line |
| c3122ede | off | terrain | - | - | verdict= stop: board turned off, no verdict line |
| c3122ede | off | shadow | - | - | verdict= stop: board turned off, no verdict line |
| c3122ede | off | refract | - | - | verdict= stop: board turned off, no verdict line |

## Stop, 2026-11-24 (plan #355, item x2-before-now)

**No X2 measurement was made. No jump, nothing was staged or copied to the
board, the board was left as found, up on Linux.** The rows below are stop
rows, not measurements.

This session held `target:x2` only (no console, as `x2-glmark2-scenes.sh`
needs none). Commits: before `72972ba4`, tip `ecd9743e` (`origin/main` as
this task's clone shows it; `git fetch origin` failed here, access denied).

What held:

- Reachability, the cause of the 2026-11-11 stop, is cleared: from the
  leased worker, ssh as root logs in, and `tools/board.sh x2 status` (with
  `BOARD_HOST` from the lease) reads `board lease: none`, the runlevel
  `default`, `kexec_loaded 0`, `kexec_crash_loaded 0`, crash window
  `268435456`, uptime about 80 450 s.
- The 72972ba4 terrain image built (`armadillo_x2/mimx8ml8/a53`, sha256
  `0a20645a...`, the marker `gc_wdog_arm: armed` present, footprint
  157057024 bytes).

What stopped it: **an application container runs on the board.** The
status read counts one podman container: `slint-launcher` (image
`at-debian-image`), started at boot and up for 22 h. Its config on the board
sets `set_autostart yes`, so it comes back at every boot. `board.sh x2 run`'s
readiness check (`x2_kexec_ready`, "nobody's application running": a
crash-route jump ends a container without a shutdown) refuses the jump.
Stopping the container or changing its autostart was not this item's to do
(leave the board as found, persist nothing), so the board cannot take a
kexec-dev run until its owner decides.

The run, `tools/cts/x2-glmark2-scenes.sh --commit 72972ba4
records/x2/20261124-1035-before-72972ba4 terrain shadow refract`, built the
terrain image and stopped at its first `board.sh x2 run` (no selector), in
the readiness read, before the tools, the record or the image were copied:

```
board.sh x2: something is running (containers 1)
scene	commit	selector	verdict line	record words	decoded	ms/frame
terrain	72972ba4	none	no verdict line, rc=3	-	-	-
x2-glmark2-scenes: a run was refused, stopped (nothing was retried)
```

The run directory's `meta.txt` (redacted):
`board_state=openrc settled uptime 82110s kexec=0 containers=1 crash_window=268435456 crash_loaded=0`,
`refused_rc=3`, `refused=something is running (containers 1)`. After it,
`board.sh x2 status` read `board lease: none`, runlevel `default`,
`kexec_loaded 0`, `kexec_crash_loaded 0`, uptime 82118 s (no reboot): the
board as found.

On the way (not causes of the stop): `kexec_zephyr` and `snvs_lpgpr`, which
`board.sh` refuses to run without, are gitignored and must be built on the
worker first (README, "freestanding, so any aarch64 GCC works"). Here they
were built with `clang --target=aarch64-none-elf -O2 -static -nostdlib
-ffreestanding -fno-stack-protector` and the Zephyr SDK's `ld.bfd`.
`board.sh`'s ssh must also be the connected ssh on `PATH`: a run with `PATH`
reset to the system ssh got `rc 255` from the lease step and never reached
the board. That run was stopped by hand before any lease.

The tip run was not started: it would stop at the same readiness check.

Stop rows (ms a frame `-`):

| commit | gc_tiled_rt | scene | ms a frame | FPS | verdict line |
|---|---|---|---|---|---|
| 72972ba4 | - | terrain | - | - | verdict= stop: no verdict line, rc=3 (`something is running (containers 1)`) |
| 72972ba4 | - | shadow | - | - | verdict= stop: not run (the command stopped at terrain) |
| 72972ba4 | - | refract | - | - | verdict= stop: not run (the command stopped at terrain) |
| ecd9743e | off | terrain | - | - | verdict= stop: not run |
| ecd9743e | off | shadow | - | - | verdict= stop: not run |
| ecd9743e | off | refract | - | - | verdict= stop: not run |

To run it next time: the board with no container running. Every run ends
with a reset and the launcher autostarts at each boot, so stopping it once
is not enough. A session (4 or 5 runs a scene, 3 scenes, 2 commits) needs
the launcher's autostart off for the session, the owner's decision. Then
build the two helpers and run the commands of "What is left" above, without
the console lease.

## Session A: stop, 2026-11-25 (plan #355, item x2-session-a)

**No X2 measurement was made. No image was built for the board, nothing was
staged or copied to it, no jump was made, the board was left as found, up on
Linux.** The rows below are stop rows, not measurements, and carry no trust
mark because they hold no number.

Commit: `3c3fe33b` (`origin/main` as this task's clone shows it,
`refs/connected/origin/remotes/origin/main`; `git fetch origin` failed here,
access denied). It carries W1-W5 (`9cdeff6d` is its ancestor). The work
started from the integration tip `ab919063`.

Leases held: `target:x2`, `target:x2-console` and `target:x2-display`, the
full set the run sheet names (`gc-tiled-wire.md`, "Session A: the run sheet").

What held, run sheet step 2 (reachability from the leased worker, first):

- ssh as root logs in from the leased worker (`uptime`: up 2 days 7 h).
- `tools/board.sh x2 status` (with `BOARD_HOST` from the lease) read:
  `board lease: none`, uptime 198066 s, runlevel `default`, `kexec_loaded 0`,
  `kexec_crash_loaded 0`, crash window `268435456`, containers `1`.
- The console resource opened (connected, 115200 8N1, read only; no character
  was sent to it).

What stopped it, unchanged since "Stop, 2026-11-24" above: **the podman
container `slint-launcher` still runs on the board** (`podman ps`: `Up 2
days`). `board.sh x2 run`'s readiness check (`x2_kexec_ready`,
`tools/board.sh:2518-2526`) refuses a jump while a container runs
(`something is running (containers 1)`, rc 3), and the status read's
`containers 1` is that check's input. Stopping the container or turning its
autostart off is the board owner's decision (leave the board as found,
persist nothing), so no run was started: it would end at rc 3 before staging,
as the 2026-11-24 terrain run did.

Not run, and so not answered: the knob-on picture match (the trust rule),
gl_test cases 3, 44 and 169, the RS rate for an 800x600 tiled to linear copy,
early depth under a TILED colour target, and whether TS works with the MMU
off (the W7-W9 gate stays closed). Case 243 was not run (a later session).

Stop rows (ms a frame `-`):

| commit | gc_tiled_rt | scene | ms a frame | FPS | verdict line | trust |
|---|---|---|---|---|---|---|
| 3c3fe33b | gc_tiled_rt off | terrain | - | - | verdict= stop: not run (`something is running (containers 1)`, board.sh x2 status) | no number |
| 3c3fe33b | gc_tiled_rt off | shadow | - | - | verdict= stop: not run (same cause) | no number |
| 3c3fe33b | gc_tiled_rt off | refract | - | - | verdict= stop: not run (same cause) | no number |
| 3c3fe33b | gc_tiled_rt on | terrain | - | - | verdict= stop: not run (same cause) | no number |
| 3c3fe33b | gc_tiled_rt on | shadow | - | - | verdict= stop: not run (same cause) | no number |
| 3c3fe33b | gc_tiled_rt on | refract | - | - | verdict= stop: not run (same cause) | no number |
| 3c3fe33b | gc_tiled_rt on | gl_test 3, 44, 169 | - | - | verdict= stop: not run (same cause) | no CASE record |

Re-check, same day, from a second leased worker (the task moved machines;
`origin/main` there reads `d4f95c29`): ssh as root logs in, `uptime` up 2
days 7 h 24 min, runlevel `default`, and `podman ps` still lists
`slint-launcher  Up 2 days`. The stop holds unchanged; again no image was
built, nothing was staged and no jump was made.

Third re-check, same day, from a third leased worker (`origin/main` there
also reads `d4f95c29`): ssh as root logs in, `uptime` up 2 days 7 h 41 min,
runlevel `default`, `podman ps` still lists `slint-launcher Up 2 days`.
`tools/board.sh x2 status` was not approved on that worker, so the ssh read
is the evidence. The stop holds; no image, no staging, no jump.

Fourth re-check, same day, from a fourth leased worker (`origin/main` there
reads `3454235c`): ssh as root logs in, `uptime` up 2 days 7 h 58 min,
runlevel `default`, `podman ps` still lists `slint-launcher Up 2 days`.
`tools/board.sh` was refused by the tool layer on that worker, so the ssh
read is the evidence. The stop holds; no image, no staging, no jump.

To run it: the board with no container running for the whole session (each
run ends with a SoC reset and the launcher autostarts at boot), then the run
sheet in `gc-tiled-wire.md` from step 1.

## Stop, 2026-11-25: session A not run (slint-launcher container)

**Session A did not run, and there is no measurement.** Three task machines
found the board up over ssh on 2026-11-25 (not rebooted, kexec not loaded)
with the podman container `slint-launcher` running and set to autostart.
`tools/board.sh x2 run` refuses a jump while any container runs
(`something is running (containers 1)`), and the plan's rules forbid an agent
from stopping it or changing its autostart. The owner did not answer. It is
the same stop as 2026-11-24 (record
`records/x2/20261124-1035-before-72972ba4`, no measurement) and the same cause
that stopped the look by eye (`x2-glmark2-pictures-by-eye.md`, commit
`fe72e2a9`). The 2026-11-25 attempts left no record, because no run started.
The "Session A: stop, 2026-11-25" section above holds its ssh reads; its
readiness-check citation is now `tools/board.sh:2518-2526`.

Commits that would have been measured, ms per frame for terrain, shadow and
refract: `72972ba4` (before), and `3c3fe33b` (`9cdeff6d`, W1 to W5, is its
ancestor) with `gc_tiled_rt` off and with `CONFIG_GLMARK2_GC_TILED_RT=y`. All
cells stay `-`.

The host prediction it would have been compared with
(`gc-slow-host-counts.md`, "Predicted effect of gc_tiled_rt"):

- terrain: about -14 to +3 ms of about 250. At current main the host counts
  51 terrain draws, not 71 (RS jobs per frame off/on: terrain 11/14, shadow
  3/3, refract 4/4).
- shadow and refract: unchanged. The depth-resolve cause is **unconfirmed**:
  it rests on a 350 to 1000 ms estimate taken from an AM62P figure, and the
  resolve takes about 1 ms on the host, so the host cannot decide whether it
  dominates. See `gc-slow-shadow-refract.md` (`gc-shadow-refract-cause.md`
  does not exist). A session should note whether its commit includes
  `25fa1a96` (wide loads in the resolve).

The X2 is the same SoC (i.MX8MP) and GPU (GC7000UL) as the Verdin iMX8MP and
now stands in for it (owner's rule of 2026-11-27, below). How to run it: the
update below; the owner's decision this stop waited on is no longer needed.

## Update, 2026-11-27 (plan #417, item x2-runner-app): the runner stops the containers for a run

**The stop above is lifted in `tools/board.sh` (`c10c1936`): an x2 run can
stop the board's application containers for the run, prints the undo first,
starts them again afterwards, and leaves autostart alone. The X2 stands in
for the Verdin iMX8MP for the GC7000UL depth-sample and slow-scene sessions
(owner's rule of 2026-11-27: the Verdin is away; same SoC, same GPU),
recorded rows included. Every x2 record now carries
`board_measured=Armadillo-X2 (i.MX 8M Plus, GC7000UL), stands in for the
Verdin iMX8MP` in its `meta.txt`.**

The behaviour as implemented (`tools/board.sh`, usage header; x2 `run` and
`stage`):

- `X2_STOP_APPS=1` is the opt-in. Unset or `0` keeps the old behaviour
  exactly: while a container runs, the readiness read refuses the jump
  (`something is running (containers N)`, rc 3).
- With `1`, once every other readiness word holds (OpenRC settled, kexec
  not loaded, crash window; nothing is stopped on a board refused for
  another reason), step 2 lists the running containers
  (`podman ps --format '{{.Names}}'`), validates each name, prints one
  `X2_STOP_APPS: undo: podman start <name>` line per container and records
  `undo=podman start <name>` in `meta.txt` before anything changes, then
  runs `podman stop -t 5 <name>` for each (recording `app_stop=`) and reads
  the readiness again; that second read (`board_state_stopped=`) must say
  `containers 0` before anything is staged.
- After the jump, once ssh is back — and likewise for a refusal after the
  stop and before the jump, and at the end of `stage` (which never jumps) —
  the runner reads the containers again and records `app_back=` per
  container: running again on its own, or not running with the recorded
  undo run once (`podman start <name>`) and what it left. If Linux does not
  come back, the `undo=` lines in `meta.txt` stand as the way to restore
  them.
- Autostart (`/etc/atmark/containers/*.conf`, podman-atmark), the container
  config and the rootfs are never touched.
- `tools/board_selftest.sh` pins all of this against a fake board (its
  section 6; 553 checks, 0 failed as it landed): the refusal without the
  opt-in, the undo recorded before the board's `podman stop`, `containers
  0` on the second read, the return check with and without autostart, two
  containers, nothing running, a refusal before and after the stop,
  `stage`, `SEL`.
- `kexec_zephyr` and `snvs_lpgpr` stay prerequisites: built on the worker,
  in `X2_TOOLS` (default `driver/tools/kexec-zephyr`;
  `driver/tools/kexec-zephyr/README.md`).

The read-only probe of 2026-11-27 found the board with no container running
and the containers' autostart off (`set_autostart no`), so the sessions can
run as the board is; with nothing running, `X2_STOP_APPS=1` does nothing but
one extra readiness read. With a container up, prefixing the script carries
the opt-in to every `board.sh` call it makes (it unsets only
`NETBOOT_NO_WATCHDOG`, `BOARD_UART` and `SEL`):

```sh
X2_STOP_APPS=1 tools/cts/x2-glmark2-scenes.sh --commit origin/main <outdir> terrain shadow refract
```

In each record, check `board_measured=`, and when the opt-in acted, the
`undo=`, `app_stop=` and `app_back=` lines of `meta.txt`.

## The crash route's interrupt check refused the jumps, 2026-11-27 (plan #417, items dtpu-x2 and gm-before-x2)

Plan #417's first two X2 sessions — case 222 `dtpu` (item dtpu-x2) and the
glmark2 before run (item gm-before-x2) — reached the board and were refused
at the jump by the crash route's interrupt check: `crash_irq_check` and its
measured-chip list `crash_irq_chips` in
`driver/tools/kexec-zephyr/crash_irq.h` (`84e7adff`, wired into
`kexec_zephyr --crash` by `4c0626d1`, both 2026-11-15, measured on the
NanoPC-T6). The X2 keeps handlers on two chips the T6 does not: `gpio-mxc`
(PWROFF, pca9450, REBOOT, rv8803, SW1, mmc cd) and `irqsteer` (dw-hdmi-cec,
imx-lcdifv3-crtc.1), so those rows of its `/proc/interrupts` were outside the
list. Readiness was fine (`containers 0`), the images built and the dry runs
read right; then the loader on the board printed "an interrupt is left on a chip
the crash route was not measured with ... not triggering", brought the CPUs
back and unloaded the crash image. Linux never went down, so the runner's
`not_back` line (rc 5) reports a jump that never happened: no verdict page,
no `gc_wdog_arm: armed` on the console, no ms a frame. The glmark2 run
stopped at its first scene (shadow); refract and terrain were not reached.
The full session records are `gc-depth-sample.md` ("The X2 session of
2026-11-27") and `gc-slow-shadow-refract.md` (its before table); until the
loader accepts the X2, no cell of those tables could fill.

**Fixed in `fa8dcf85`: `crash_irq.h` takes a per-board chip list.** The list
is picked at run time from the device tree's compatible string
(`crash_irq_board_imx8mp`): `fsl,imx8mp` adds `gpio-mxc` and `irqsteer` to
the measured chips; any other board, and an unreadable compatible, keeps the
T6 list alone. The two chips are MMIO chips that set no irq bus lock, so the
chip bus lock the panic path takes is the kernel's no-op and never sleeps;
the evidence for them is the X2's own crash-route jumps of 2026-11-06 and
2026-11-11, made with loaders from before the check existed. `crash_irq_test.c`
covers the parsing on the host. With the X2 list picked, the loader prints
`crash: i.MX 8M Plus (fsl,imx8mp): gpio-mxc and irqsteer rows are let
through`, and the first jump with it is watched on the X2 console: that line
is what shows the X2 list was in use. The next X2 sessions run with it: the
dtpu rerun of `gc-depth-sample.md` unchanged, and the glmark2 before rerun
can reuse its three images (built from `02c5c9af`).

## Stop, 2026-11-27 (plan #355, item x2-before-rerun): the board came back, but not to this worker's ssh key

**No board.sh row was measured: the first run ended `verdict=not_back` and
the command stopped with no retry.** Measured on the Armadillo-X2 (i.MX 8M
Plus, GC7000UL), standing in for the Verdin iMX8MP; the record's `meta.txt`
says `board_measured=Armadillo-X2 (i.MX 8M Plus, GC7000UL), stands in for the
Verdin iMX8MP`. Record: `records/x2/20261127-0954-before-72972ba4/`
(gitignored, redacted).

Commits: before `72972ba4`; tip `b947cc22` (`origin/main` as this task's
clone shows it, `refs/connected/origin/remotes/origin/main`; `git fetch
origin` failed here, access denied). The tip run was not started. Leases:
`target:x2` and `target:x2-console` (read only, no character sent).

What held this time:

- Reachability: ssh as root from the leased worker logged in, and
  `tools/board.sh x2 status` read `board lease: none`, runlevel `default`,
  `kexec_loaded 0`, `kexec_crash_loaded 0`, crash window `268435456`.
- `kexec_zephyr` and `snvs_lpgpr` built from the tip (`b947cc22`, which has
  `fa8dcf85` and `c10c1936`) with `clang --target=aarch64-none-elf -O2 -static
  -nostdlib -ffreestanding -fno-stack-protector` and the Zephyr SDK's
  `ld.bfd` (the SDK's `aarch64-zephyr-elf-gcc` fails the link: its default
  script's `ram` region overflows by 47648 bytes).
- The command was `X2_STOP_APPS=1 tools/cts/x2-glmark2-scenes.sh --commit
  72972ba4 records/x2/20261127-0954-before-72972ba4 terrain shadow refract`.
  A dry run of the terrain image first returned rc 0 for all four runs. The
  terrain image (sha256 `0a20645ad2108716...`, footprint 157057024, marker
  `gc_wdog_arm: armed` present) ran with `board_state=openrc settled uptime
  3498s kexec=0 containers=0`, so `X2_STOP_APPS=1` stopped nothing (no `undo=`,
  `app_stop=` or `app_back=` line in `meta.txt`).
- **The crash list held.** The loader printed (`kexec.log`):
  `crash: i.MX 8M Plus (fsl,imx8mp): gpio-mxc and irqsteer rows are let through`
  and `crash: /proc/interrupts: every row with a handler is on a measured chip
  (...; i.MX 8M Plus also gpio-mxc, irqsteer)`. `jump=ok`: this is the first
  jump with `fa8dcf85`'s loader.
- **The image ran terrain to the end.** The console (read only) showed the
  crashdump kernel start, `sample: build tree=72972ba4`, glmark2
  `[terrain] <default>: FPS: 5 FrameTime: 247.588 ms`, `glmark2-frame: ... 41
  frames; us per frame: gl 224580, swap 22081, show 136, other 0, frame
  246797`, `glmark2-steps: ... gc frame 213117 ...`, `yk-record: 594b120e
  fc3f0004 6104003f 00258320`, `glmark2: PASS`, then `board: resetting the
  SoC`, U-Boot's `reset cause: watchdog` and Linux to `armadillo login:`
  about a minute after the jump. The image adopted the LCDIF at 1920x1080.
  `gc_wdog_arm: armed` does not show on the console (printed before the
  console starts, as the resource notes say); the build check found it in
  the image.

What stopped it: **after the reboot, the board refused this task machine's
ssh key** (`Permission denied (publickey,...)`). The key connected installs
for a task machine goes into `/root/.ssh` on the board's tmpfs overlay; only
the farm nodes' keys are persisted, so every reboot drops it. `board.sh`
waited its 1500 s for ssh, then wrote:

```
board.sh x2 terrain-nosel rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=absent record=absent back_after=?s (kexec-dev: a development run, never a row)
x2-glmark2-scenes: the board did not come back (rc 5): stopped, no retry; it needs a person
```

(`meta.txt`: `jump=ok`, `lost=10`, `timeline=jump 0s, ping lost 10s, ping
back ?s, ssh back ?s, route --crash`, `rc_cycle=5`.) Under the session rule,
there was no retry. The tip run and the selector runs (`0x1000`, `0x1001`,
`0x1003`) were not started, so no PERF page was read and no record words
came from LPGPR. The board does **not** need a power cycle. Its console shows
Linux at the login prompt. What it needs is a login after the reboot:
either a session from a worker whose key survives a reboot (a farm node), or
the task machine's key kept across the run's reboot. Both are owner
decisions, and this item persists nothing. The board was found and left with
no container running. The staged files in `/tmp/yakogl-kexec` went with the
reboot. LPGPR1..3 hold what the run wrote. After the stop, an ssh login could
not check anything.

Rows (`x2-scene-table.py --before 72972ba4` on the record prints the
not_back row, with the image sha8 in its commit column, and no pair). The
console figure is an observation, not a board.sh row:

| commit | gc_tiled_rt | scene | ms a frame | FPS | verdict line | record words |
|---|---|---|---|---|---|---|
| 72972ba4 | - | terrain | - (console only: FrameTime 247.588, frame 246.797 us/1000) | - (console: 5) | verdict= `board.sh x2 terrain-nosel rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=absent record=absent back_after=?s` | record=absent (console: `yk-record: 594b120e fc3f0004 6104003f 00258320`) |
| 72972ba4 | - | shadow | - | - | verdict= stop: not run (the command stopped after terrain's not_back) | - |
| 72972ba4 | - | refract | - | - | verdict= stop: not run (same) | - |
| b947cc22 | off | terrain | - | - | verdict= stop: not run (same) | - |
| b947cc22 | off | shadow | - | - | verdict= stop: not run (same) | - |
| b947cc22 | off | refract | - | - | verdict= stop: not run (same) | - |

Board checked afterwards, same day, from the same worker at its next turn.
connected installs the key again when a turn starts, so ssh logged in:
uptime 5116 s (the boot after this run's reset), `podman ps` 0 containers,
`kexec_crash_loaded 0`. The board is as found. No further jump was made: it
would lose the key the same way and end `not_back` again, a retry under the
stop rule. With the key installed once a turn, a task machine gets at most
one jump a turn, and board.sh can never read that jump's record.

To run it next time: the same commands, with ssh that survives the run's
reboot. The loader and the readiness checks no longer stop it.

## At dfabc888 (2026-11-27, plan #413, item x2-slow-dfabc888): the slow scenes of the i.MX8MP stand-in run (measured on the Armadillo-X2)

The Verdin i.MX8MP is off the farm (farm rule of 2026-11-27), so the
stage-2 i.MX8MP common set (GM: glmark2-es2 800x600, 33 scenes; GT:
gl_test) at origin/main `dfabc888` ran in its place, **measured on the
Armadillo-X2** (the same i.MX8MP SoC and GC7000UL GPU), through
`tools/cts/x2-common.sh`, which writes the marker `measured-on:
armadillo-x2` into every record it makes. The scenes' issues: #15 and
#1106. The figures are recorded here, not judged.

The staged record `records/imx8mp/common-dfabc888/` (gitignored,
redacted, with that marker) is not readable on the machine that wrote
this section, so the figures are quoted from what plan #413 reported of
run-x2-common, not read from the record:

| commit | board | glmark2 score | terrain ms a frame | shadow ms a frame | refract ms a frame |
|---|---|---|---|---|---|
| dfabc888 | Armadillo-X2 | 46 | 164.01 | 83.44 | 117.69 |

That run's GM row was `not_back`: `board.sh`'s return check after the
kexec jump pings the board host, which is an ssh alias no ping answers
under a lease, so the 1500 s bound passed and the tree stopped before GT
(the cause and the ssh ping shim that answers in its place are recorded
in the messages of `5b88ff782` and `3dbc4ac9f`). A later run
(run-x2-common-2, with those fixes already on main) completed GM and GT;
plan #413's docs-one-commit replaces the figures above with that
completed run's.

## Stop, 2026-11-29 (plan #355, third try): the board was not reachable, no jump

Checked at main `e921c875`, before any jump, as the plan's rule asks:

- `getent hosts armadillo` returned nothing, and `ssh armadillo` failed with
  "Could not resolve hostname"; `BOARD_HOST` was unset (no `target:x2` or
  `target:x2-console` lease reached this task); the worker has no ssh key
  for the board.
- No jump was made, no image was built, nothing was installed or persisted.
  The board was not touched and is as found. No ms a frame exists for
  `72972ba4`, the tip, or `gc_tiled_rt` on, from this task.

Host side: W1 to W5 of `gc-tiled-wire.md` (and W10) are already on main behind
`gc_tiled_rt` (default off), with tests (`src/vivante/tiled_rt.rs`,
`backend_tests_tiled_rt.rs`, `tests/gc_tiled_rt.rs`, listed in
`tools/check.sh`); nothing new was added here. What is left is the board
session, from a worker holding a `target:x2` lease.

## Session A, knob on, 2026-11-29 (plan #355): measured on the Armadillo-X2, from the console

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), standing in for the
Verdin iMX8MP. This is a kexec-dev development run, never a row of
`c583051a3:tools/cts/RESULTS.md`. The record's `meta.txt` says `board_measured=Armadillo-X2
(i.MX 8M Plus, GC7000UL), stands in for the Verdin iMX8MP`. Record:
`records/x2/20261129-1816-srt-on-0951039c-bd19be6e/` (gitignored, redacted;
`console-excerpt.txt` holds the image's console lines).

- Leases: `target:x2`, `target:x2-console` (read only, no character sent) and
  `target:x2-display`. Reachability was checked first, from the leased
  worker. ssh as root logged in. The board had been up 1 h 24 min, with
  `kexec_crash_loaded 0`, no container and HDMI-A-1 at 1920x1080.
- Image: origin/main `0951039c` (`image build: YAKOGL_SAMPLE_TREE=0951039c9`),
  `armadillo_x2/mimx8ml8/a53`, `CONFIG_GLMARK2_ARGS="-b terrain -b shadow -b
  refract"`, `CONFIG_GLMARK2_GC_TILED_RT=y`. The sha256 is
  `bd19be6e187ed68f...`, the footprint 168923136, and the marker
  `gc_wdog_arm: armed` is present. The console printed `glmark2:
  gc_tiled_rt=1 (tiled render targets; a measurement, not a score)`.
- Command: `X2_STOP_APPS=1 tools/board.sh x2 run <image> records/x2
  srt-on-0951039c`, with `tools/cts/x2-ping` first in `PATH` and
  `BOARD_HOST` taken from the lease. The dry run printed every step first.
  Readiness: `board_state=openrc settled uptime 5243s kexec=0 containers=0
  crash_window=268435456 crash_loaded=0`, so nothing was stopped. Result:
  `jump=ok`.
- **One image, three scenes, one jump**, as at `7183f671` (below). The
  lent machine's key is only in the board's tmpfs and goes with the reset,
  so the turn has one jump. `X2_KEEP_KEY` would persist the key for the
  session, and this plan's rule is to persist nothing on the board.
- Console: `glmark2: score 19: 3 scenes ran, 0 failed`, `GPU resets 0, GL
  errors recorded 0`, `yakogl: draws refused 0`, `glmark2: PASS`, then
  `board: resetting the SoC`, U-Boot `reset cause: watchdog` and Linux at
  `armadillo login:`. The KVM showed the OpenRC boot at 1920x1080. Record
  words: `yk-record: 594b120e fc3f0013 610c003f 00258320`. These are the
  same words as the knob-off run (`GLMARK2 (18) seq 14: score 19 status 1
  (pass) scenes ran 3 failed 0 unsupported 0 size 800x600 on-screen`).
- board.sh: after the reset the board refused the lease's key, so the run
  ended `not_back` after the runner's wait:
  `board.sh x2 srt-on-0951039c rc=5 verdict=not_back boot=kexec-dev DEV
  boot_verdict=not_back result=none resets=absent record=absent
  back_after=?s (kexec-dev: a development run, never a row)`.
  The board does not need a person. It came back to Linux (console login
  prompt, KVM) and no second jump was made.

The off column is the knob-off run of 2026-11-28 at origin/main `7183f671`
(the same three-scene image without the knob, sha256 `4f4be113c48274eb...`,
record `records/x2/20261128-2146-srt-off-7183f671-4f4be113/`, console
figures). That run is recorded in commit `f1eb2730`, which is not on main.
The two arms differ by commit as well as by knob. Between `7183f671` and
`0951039c` the Vivante changes are `b83a1add` (the chain in the open kick,
behind its own knob, default off), `00968d2e` (cube maps in ES 2.0
contexts; none of the three scenes uses a cube map) and `71f861de` (a tiled
chain layout with no caller). No GC compiler commit falls between them.

| scene | gc_tiled_rt | commit | ms a frame (FrameTime) | FPS | frames | us a frame: gl / swap / frame | GL steps | picture (crc16, crc16q, mean) |
|---|---|---|---:|---:|---:|---|---|---|
| terrain | off | 7183f671 | 153.233 | 7 | 66 | 130162 / 22413 / 152661 | gc frame 122527, program 6473, gc emit 524 | 20e3, -, 119 129 45 |
| terrain | **on** | 0951039c | **153.017** | 7 | 66 | 128898 / 23454 / 152438 | gc frame 121080, program 6565, gc tiled copy 98, gc emit 584 | b96d, 2c83, 119 129 45 |
| shadow | off | 7183f671 | 33.329 | 31 | 302 | 176 / 33116 / 33293 | sum 124 | 2e38, -, 34 34 34 |
| shadow | **on** | 0951039c | **33.328** | 31 | 302 | 181 / 33110 / 33292 | sum 129 | c596, bba0, 34 34 34 |
| refract | off | 7183f671 | 46.602 | 22 | 217 | 793 / 45479 / 46273 | sum 295 | fb81, -, 25 20 32 |
| refract | **on** | 0951039c | **46.545** | 22 | 218 | 811 / 45459 / 46270 | sum 313 | 70e1, 31fb, 24 20 33 |

What it shows:

- **Terrain: on minus off is -0.2 ms (153.2 to 153.0).** That is inside one
  run's spread. The `gc frame` wait is 1.4 ms lower, the RS round trip
  (`gc tiled copy`) costs 0.1 ms of CPU, and program setup and emit are about
  0.2 ms higher. W4 and W5 neither win nor lose on the board. This is the
  host prediction's range (about -14 to +3 ms, `gc-slow-host-counts.md`) and
  at the small end of `gc-terrain-overdraw.md`'s 0.75 to 1.6 ms. The early
  depth that W5 turns on removes almost nothing, as that note's model said:
  `make_grid`'s draw order already has almost no overdraw. Terrain's 153 ms
  stays GPU shading (`gc-slow-terrain.md`, rank 1), not the target layout.
- **Shadow and refract: unchanged (0.00 and -0.06 ms).** The host said so:
  no draw of theirs qualifies for a tiled shadow (`gc-tiled-wire.md`,
  "Status"). These two rows are the control. Each frame is still the swap's
  fence wait, the GPU.
- **Pictures:** the crc16 differ between the arms, and the means match to
  within one level per channel. The crc16 cannot be compared here: the two
  runs are different commits, and each scene's last frame depends on the
  time at which it was drawn (glmark2 animates by time). By the picture
  value's rule (`driver/docs/glmark2.md`, "The picture value"), the mean
  decides, and it matches. Neither arm is black. Both runs pass with 0 GL
  errors, 0 GPU resets and 0 refused draws.
- **What it does not show:** this is not a green session A by the run
  sheet's rule (`gc-tiled-wire.md`, "Green, and a picture match"). No
  `verdict=done` was possible, no PERF page was read, gl_test cases 3, 44
  and 169 were not run, and the off arm is from another commit. Whether TS
  works with the MMU off is still unanswered, so W7 to W9 stay closed.

Left for later turns (one jump a turn from a lent machine):

1. The off arm at the same commit as the on arm (the same command without
   `-DCONFIG_GLMARK2_GC_TILED_RT=y`). This gives a same-commit pair and
   picture lines.
2. Shadow and refract before (`72972ba4`, one three-scene image). Terrain
   before is 247.588 ms (2026-11-27, above).
3. gl_test cases 3, 44 and 169, off and on (the run sheet's gl_test
   images). These, with item 1, decide whether session A is green.

## Session A, knob off at the tip, 2026-12-01 (plan #355, item x2-session-a-rerun): measured on the Armadillo-X2, from the console

Verdict of this section, replaced by the one of "Session A, knob on at the
tip, 2026-12-02" below (the line `w6-default` reads is there): not green on
2026-12-01, because of one jump a turn (the lent machine's ssh key is lost
at the reset, so no run ends `verdict=done`), the off and on arms being
from different origin/main commits, and gl_test cases 3, 44 and 169 not
run.

What was measured does not
speak against the knob: with `gc_tiled_rt` on, no scene moves by more than
0.4 ms, and the picture means match. What is missing is the proof the run
sheet asks for (`gc-tiled-wire.md`, "Green, and a picture match").

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), standing in for the
Verdin iMX8MP. This is a kexec-dev development run, never a row of
`572c04bf0:tools/cts/RESULTS.md`. The record's `meta.txt` says
`board_measured=Armadillo-X2 (i.MX 8M Plus, GC7000UL), stands in for the
Verdin iMX8MP`. Record: `records/x2/20261130-2358-srt-off-1ced3f69/`
(gitignored, redacted; the directory's stamp is the worker's UTC clock and
its `<sha8>` is the image's, as `board.sh` names it).

- Leases: `target:x2`, `target:x2-console` (read only, no character sent)
  and `target:x2-display` (observation only, nothing typed). Reachability
  first, from the leased worker: `tools/board.sh x2 status` read `board
  lease: none`, uptime 983 s, runlevel `default`, `kexec_loaded 0`,
  `kexec_crash_loaded 0`, crash window `268435456`; `podman ps` listed no
  container and HDMI-A-1 ran 1920x1080.
- Commit: origin/main `5ebda616` (fetched over HTTPS; the ssh `origin` is
  refused here). It is not the tip x2-before-rerun used (`b947cc22`): that
  one is no longer the tip, so the tip of the day was taken. **It contains
  `25fa1a96`** (so does `0951039c`, the on arm's commit).
- Loader: `kexec_zephyr` and `snvs_lpgpr` built from the same commit with
  `clang --target=aarch64-none-elf` and the Zephyr SDK's `ld.bfd`.
- Image: `armadillo_x2/mimx8ml8/a53`, `CONFIG_GLMARK2_ARGS="-b terrain -b
  shadow -b refract"`, no knob (`image build: YAKOGL_SAMPLE_TREE=v0.1.0-5099-g5ebda6168`).
  sha256 `1ced3f695b015881...`, footprint 168919040, marker `gc_wdog_arm:
  armed` present. The console printed no `glmark2: gc_tiled_rt=1` line: an
  off arm.
- Command: `X2_STOP_APPS=1 tools/board.sh x2 run <image> records/x2
  srt-off`, with `BOARD_HOST` from the lease and `X2_CONSOLE_LOG` naming a
  file filled from the lease's serial tool; the dry run printed every step
  first. Readiness: `board_state=openrc settled uptime 1348s kexec=0
  containers=0 crash_window=268435456 crash_loaded=0`, so `X2_STOP_APPS=1`
  stopped nothing. `jump=ok`.
- **One image, three scenes, one jump**, as on 2026-11-28 and 2026-11-29,
  and not `x2-glmark2-scenes.sh`'s one image a scene with its PERF page
  runs (15 jumps an arm): a lent machine has one jump a turn. After the
  reset the board refused the lease's key (`Permission denied
  (publickey,...)`). connected's key install was asked for once during the
  runner's wait and was not permitted to this task, and nothing was
  persisted on the board (`X2_KEEP_KEY` is `persist_file`).
- Console: `glmark2: score 19: 3 scenes ran, 0 failed, 0 unsupported`,
  `GPU resets 0, GL errors recorded 0`, `GL errors raised 0`, `yakogl:
  draws refused 0`, `glmark2: PASS`, `board: resetting the SoC`, U-Boot
  `reset cause: watchdog`, then Linux at `armadillo login:`. Record words:
  `yk-record: 594b120e fc3f0013 610c003f 00258320`, the same words as both
  earlier three-scene runs (`GLMARK2 (18) seq 14: score 19 status 1 (pass)
  scenes ran 3 failed 0 unsupported 0 size 800x600 on-screen`). `gc_wdog_arm:
  armed` does not show on the console (printed before the console starts);
  the image carries it.
- board.sh, after the runner's 1500 s wait:
  `board.sh x2 srt-off rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=absent record=absent back_after=?s (kexec-dev: a development run, never a row)`
  `INDEX.txt` holds the record all the same, decoded from the console's
  line: `record 1/1: 594b120e fc3f0013 610c003f 00258320`.
  `tools/board.sh x2 status` afterwards: `Permission denied (publickey,...)`,
  the key again.
  The board does not need a person: it is at the login prompt, and no
  second jump was made.

### Session A table (console readings; `gc_tiled_rt` off and on)

| scene | gc_tiled_rt | commit | ms a frame (FrameTime) | FPS | frames | us a frame: gl / swap / frame | GL steps | picture (crc16, crc16q, mean, black) | verdict line | trust |
|---|---|---|---:|---:|---:|---|---|---|---|---|
| terrain | gc_tiled_rt off | 5ebda616 | **153.335** | 7 | 66 | 129907 / 22762 / 152755 | gc frame 122278, program 6469, gc tiled copy 98, gc emit 529; sum 129672 | 5451, 5b8f, 120 130 45, no | verdict= `board.sh x2 srt-off rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=absent record=absent back_after=?s` | console only: PASS, 0 resets, 0 GL errors, 0 refused draws; no `verdict=done`, no PERF page |
| terrain | gc_tiled_rt on | 0951039c | **153.017** | 7 | 66 | 128898 / 23454 / 152438 | gc frame 121080, program 6565, gc tiled copy 98, gc emit 584 | b96d, 2c83, 119 129 45, no | verdict= `board.sh x2 srt-on-0951039c rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=absent record=absent back_after=?s` | console only, and another commit than the off arm; picture mean within one level of off, crc16 not comparable |
| shadow | gc_tiled_rt off | 5ebda616 | **33.328** | 31 | 302 | 177 / 33115 / 33293 | sum 124 (gc emit 67) | a444, 1f17, 34 34 34, no | verdict= the off run's line above (one image, one jump) | as terrain off |
| shadow | gc_tiled_rt on | 0951039c | **33.328** | 31 | 302 | 181 / 33110 / 33292 | sum 129 | c596, bba0, 34 34 34, no | verdict= the on run's line above | as terrain on; picture mean equal |
| refract | gc_tiled_rt off | 5ebda616 | **46.586** | 22 | 217 | 797 / 45496 / 46294 | sum 308 (gc frame 103, gc emit 127) | a1d3, d74a, 24 20 32, no | verdict= the off run's line above | as terrain off |
| refract | gc_tiled_rt on | 0951039c | **46.545** | 22 | 218 | 811 / 45459 / 46270 | sum 313 | 70e1, 31fb, 24 20 33, no | verdict= the on run's line above | as terrain on; picture mean within one level |

The on rows are the run of 2026-11-29 (the section above), not repeated
here: this turn had one jump and it went to the off arm at the tip. No row
is trusted as a session A row, because none has `verdict=done`; each is
trusted as a console reading of a run that passed.

Gain or loss, `gc_tiled_rt` on minus off (D), with the off arm's own
drift between `7183f671` (2026-11-28: 153.233, 33.329, 46.602) and
`5ebda616` beside it:

| scene | D, on `0951039c` minus off `5ebda616` | off `5ebda616` minus off `7183f671` | predicted (`gc-slow-host-counts.md`, "Predicted effect of gc_tiled_rt") | reading |
|---|---:|---:|---|---|
| terrain | -0.318 ms | +0.102 ms | net -0.9 to +2.3 ms; "does nothing" for -3 < D < +0.7 | no net effect: D is three times the off arm's drift and 0.2 % of the frame |
| shadow | 0.000 ms | -0.001 ms | 0 (no draw takes a tiled shadow) | unchanged, the control holds |
| refract | -0.041 ms | -0.016 ms | 0 | unchanged, the control holds |

What it shows:

- **The on arm lies between nothing and 0.3 ms under two off arms** that
  bracket it in time and in commits (`7183f671`, `0951039c`, `5ebda616`).
  The vivante changes between the on commit and the tip are `a9653e46`
  (`gc_chain_open_kick` as a C knob, default off), `64117b9d` and
  `5ebda616` (depth/stencil blits and 1x/4x planes, which none of the
  three scenes uses); `169e6d2d` is V3D's compiler only. Shadow's and
  refract's frames agree to 0.06 ms across all three runs, so the pair is
  as good as the commits allow; it is still not the one-commit pair.
- **`gc tiled copy 98` us is not the knob's cost.** The knob-off run at
  the tip reports the same step (terrain 98, shadow 1, refract 5 us a
  frame), so the 2026-11-29 reading "the RS round trip costs 0.1 ms of
  CPU" does not hold: the step is there with the knob off (plan #328's
  tiled copies by the RS). The knob's CPU side is the emit and program setup,
  about 0.06 and 0.1 ms.
- **Pictures:** the crc16 differ between every pair of runs, the two off
  runs included (terrain `20e3` at `7183f671`, `5451` at the tip), so the
  crc16 follows the frame's time and not the knob. The means agree within
  one level a channel for each scene, and no arm is black. By the picture
  value's rule the mean decides, and it matches. `target:x2-display` was
  not read while the scenes ran this turn (the one screenshot shows
  Linux's boot console at 1920x1080 before the jump), so no picture was
  compared by eye.
- **Not answered:** `verdict=done` for either arm, the PERF pages, the
  on arm's page 4 fallbacks against off's, gl_test cases 3, 44 and 169
  with the knob on, and so the run sheet's green. W6 stays undecided and
  W7 to W9 stay closed.

`python3 tools/cts/x2-scene-table.py records/x2 --before 1ced3f69` on this
turn's record (the tool at `5ebda616` has no `--gain` option, `--before`
prints the gain table; it reads one scene a run, so a three-scene image
gives its first scene only, the image's sha8 stands in the commit column,
and with one record there is no pair):

```
| commit | gc_tiled_rt | scene | ms a frame | FPS | verdict line |
|---|---|---|---|---|---|
| 1ced3f69 | absent | terrain | 153.335 | 7 | board.sh x2 srt-off rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=absent record=absent back_after=?s (kexec-dev: a development run, never a row) |

| scene | before commit | after commit | gc_tiled_rt | before ms | after ms | before / after |
|---|---|---|---|---|---|---|

x2-scene-table: no pair for: terrain (a measured row of 1ced3f69 and of another commit are both needed).
```

Left, one jump a turn from a lent machine (or all in one session from a
worker whose key the board keeps):

1. The on arm at `5ebda616`: the image is the off image's build with
   `-DCONFIG_GLMARK2_GC_TILED_RT=y`. With it the pair is one commit.
2. gl_test cases 3, 44 and 169 with the knob on: `IMX8MP_BOARD=x2
   tools/cts/imx8mp-gltest-build.sh gt0-on 0 -DCONFIG_GL_TEST_GC_TILED_RT=y`
   (`SEL=3`, `SEL=44`) and `gt144-on 144` (`SEL=25`), one jump each, the
   CASE record read from the console's `yk-record:` line.
3. A `verdict=done` needs ssh after the reset. A lent machine does not get
   it; a farm node whose key is persisted on the board does.

## Session A, knob on at the tip, 2026-12-02 (plan #355, item x2-session-a-rerun): measured on the Armadillo-X2, from the console

**session A not green: no run ends `verdict=done` (the lent machine's ssh key is lost at the reset, one jump a turn) and gl_test cases 3, 44 and 169 were not run with the knob on.**

That line is the verdict `w6-default` reads. The glmark2 half of session A
is now complete as console readings at one commit, and it does not speak
against the knob: on minus off is under 0.1 ms for every scene, the picture
values match by their means, and the knob-on pictures were seen on HDMI.

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), standing in for the
Verdin iMX8MP; a kexec-dev development run, never a row of
`02107b962:tools/cts/RESULTS.md`. `meta.txt`: `board_measured=Armadillo-X2 (i.MX 8M
Plus, GC7000UL), stands in for the Verdin iMX8MP`. Record:
`records/x2/20261202-0127-srt-on-98912efd/` (gitignored, redacted; the
`<sha8>` is the image's).

- The next turn of the same item, with the same leases; the console was
  only read and nothing was typed on the KVM. connected's key install was
  denied to the task, so this turn again had one jump. Reachability first:
  `tools/board.sh x2 status` read `board lease: none`, uptime 1410 s,
  runlevel `default`, `kexec_loaded 0`, `kexec_crash_loaded 0`, crash window
  `268435456`; no container, HDMI-A-1 at 1920x1080.
- Commit: origin/main `5ebda616`, the off arm's commit of 2026-12-01 (it
  contains `25fa1a96`); loader rebuilt from it the same way.
- Image: the off arm's build plus `-DCONFIG_GLMARK2_GC_TILED_RT=y`, sha256
  `98912efd294ec3b6...` (the same bytes as the build of 2026-12-01), marker
  `gc_wdog_arm: armed` present. The console printed `glmark2: gc_tiled_rt=1
  (tiled render targets; a measurement, not a score)`: an on arm.
- Command: `X2_STOP_APPS=1 tools/board.sh x2 run <image> records/x2 srt-on`
  after its dry run. `board_state=openrc settled uptime 1592s kexec=0
  containers=0 crash_window=268435456 crash_loaded=0`; nothing was stopped;
  `jump=ok`.
- Console: `glmark2: score 19: 3 scenes ran, 0 failed, 0 unsupported`,
  `GPU resets 0, GL errors recorded 0`, `GL errors raised 0`, `yakogl: draws
  refused 0`, `glmark2: PASS`, `board: resetting the SoC`, U-Boot `reset
  cause: watchdog`. Record words: `yk-record: 594b120e fc3f0013 610c003f
  00258320` (`GLMARK2 (18) seq 14: score 19 status 1 (pass) scenes ran 3
  failed 0 unsupported 0 size 800x600 on-screen`), the off arm's words.
- board.sh, after the runner's 1500 s wait:
  `board.sh x2 srt-on rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=absent record=absent back_after=?s (kexec-dev: a development run, never a row)`
  The key was lost at the reset again; `INDEX.txt` holds `record 1/1:
  594b120e fc3f0013 610c003f 00258320` from the console's line, and
  `tools/board.sh x2 status` afterwards got `Permission denied
  (publickey,...)`. The board does not need a person: the console shows
  `armadillo login:`, and no second jump was made.

### Session A table at `5ebda616` (console readings, one commit)

| scene | gc_tiled_rt | commit | ms a frame (FrameTime) | FPS | frames | us a frame: gl / swap / frame | GL steps | picture (crc16, crc16q, mean, black) | verdict line | trust |
|---|---|---|---:|---:|---:|---|---|---|---|---|
| terrain | gc_tiled_rt off | 5ebda616 | **153.335** | 7 | 66 | 129907 / 22762 / 152755 | gc frame 122278, program 6469, gc rest 54, gc tiled copy 98, gc emit 529; sum 129672 | 5451, 5b8f, 120 130 45, no | verdict= `board.sh x2 srt-off rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=absent record=absent back_after=?s` | console only: PASS, 0 resets, 0 GL errors, 0 refused draws; no `verdict=done`, no PERF page |
| terrain | gc_tiled_rt on | 5ebda616 | **153.261** | 7 | 66 | 129317 / 23278 / 152681 | gc frame 121500, program 6564, gc rest 91, gc tiled copy 99, gc emit 577; sum 129078 | e188, 8e4c, 119 129 45, no | verdict= `board.sh x2 srt-on rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=absent record=absent back_after=?s` | console only, as off; picture mean within one level of off, and the picture on HDMI is the terrain, whole |
| shadow | gc_tiled_rt off | 5ebda616 | **33.328** | 31 | 302 | 177 / 33115 / 33293 | sum 124 (gc emit 67) | a444, 1f17, 34 34 34, no | verdict= the off run's line (one image, one jump) | as terrain off |
| shadow | gc_tiled_rt on | 5ebda616 | **33.327** | 31 | 302 | 182 / 33108 / 33291 | sum 130 (gc emit 69) | 6eb0, afab, 34 34 34, no | verdict= the on run's line | as terrain on; mean equal, the five probes equal to off's; the horse and its shadow on HDMI |
| refract | gc_tiled_rt off | 5ebda616 | **46.586** | 22 | 217 | 797 / 45496 / 46294 | sum 308 (gc frame 103, gc emit 127) | a1d3, d74a, 24 20 32, no | verdict= the off run's line | as terrain off |
| refract | gc_tiled_rt on | 5ebda616 | **46.520** | 22 | 218 | 803 / 45443 / 46248 | sum 304 (gc frame 79, gc emit 137) | 0b01, a1e5, 24 20 33, no | verdict= the on run's line | as terrain on; mean within one level; the refracting bunny on HDMI |

No row has `verdict=done`, so none is a session A row by the run sheet;
each is a console reading of a run that passed.

Gain or loss at one commit, `gc_tiled_rt` on minus off (D):

| scene | D at `5ebda616` | D of 2026-11-29 (on `0951039c`) against this off | predicted (`gc-slow-host-counts.md`, "Predicted effect of gc_tiled_rt") | reading |
|---|---:|---:|---|---|
| terrain | -0.074 ms | -0.318 ms | net -0.9 to +2.3 ms; "does nothing" for -3 < D < +0.7 | no net effect; 0.05 % of the frame, under the 0.1 to 0.25 ms two runs of one arm differ by |
| shadow | -0.001 ms | 0.000 ms | 0 (no draw takes a tiled shadow) | unchanged, the control holds |
| refract | -0.066 ms | -0.041 ms | 0 | unchanged, the control holds |

What it shows:

- **Terrain, by parts:** the `gc frame` wait is 0.78 ms lower with the knob
  on (121.5 against 122.3 ms) and the swap 0.52 ms higher (23.3 against
  22.8 ms); program setup, `gc rest` and emit cost 0.18 ms more CPU. The
  same signs as on 2026-11-29 (-1.2 and +0.7 ms). The early-depth gain is
  no larger than that 0.8 ms, the low end of the model's 0.75 to 1.6 ms,
  and what the swap gains back is of the size of the RS copies; the PERF
  pages that would separate them were not read. `gc tiled copy` is 98 and
  99 us, the same with the knob off and on.
- **The two on runs differ by 0.24 ms on terrain** (153.017 at `0951039c`,
  153.261 here) and the two off runs by 0.10 ms: the knob's D is inside
  the spread of repeated runs.
- **Pictures, by value:** means equal within one level a channel for every
  scene, no arm black; shadow's five probes are equal off and on. The crc16
  differ in every pair of runs, on against on and off against off as well,
  so they follow the frame's time, not the knob; the mean decides
  (`driver/docs/glmark2.md`, "The picture value"), and it matches.
- **Pictures, by eye** (`target:x2-display`, five screenshots during the on
  run, nothing typed): terrain is the green and brown hills under a pale
  sky across the whole 800x600 window, with no tile pattern, band or
  misplaced block; shadow is the lit horse with its shadow on the grey
  floor; refract is the blue refracting bunny on black. The window sits at
  the top left of the 1920x1080 screen, as `board_show` copies it. The off
  arm was not seen on HDMI (its turn took no screenshot during the
  scenes), so by eye this is "the on pictures are right", not a
  side-by-side match.
- **Not answered:** `verdict=done` for either arm, the PERF pages (so the
  on arm's page 4 fallbacks against off's), and gl_test cases 3, 44 and
  169 with the knob on. Whether TS works with the MMU off is
  x2-ts-probe-rerun's; W7 to W9 stay closed.

`python3 tools/cts/x2-scene-table.py records/x2 --before <off image sha8>`
on this turn's record (the off record of 2026-12-01 went with that turn's
scratch space, so there is again no pair; one scene a run, the image's
sha8 in the commit column):

```
| commit | gc_tiled_rt | scene | ms a frame | FPS | verdict line |
|---|---|---|---|---|---|
| 98912efd | on | terrain | 153.261 | 7 | board.sh x2 srt-on rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=absent record=absent back_after=?s (kexec-dev: a development run, never a row) |

| scene | before commit | after commit | gc_tiled_rt | before ms | after ms | before / after |
|---|---|---|---|---|---|---|

x2-scene-table: no pair for: terrain (a measured row of 1ced3f69 and of another commit are both needed).
```

Left for session A to be green:

1. gl_test cases 3, 44 and 169 with the knob on: `IMX8MP_BOARD=x2
   tools/cts/imx8mp-gltest-build.sh gt0-on 0 -DCONFIG_GL_TEST_GC_TILED_RT=y`
   (`SEL=3`, `SEL=44`) and `gt144-on 144 -DCONFIG_GL_TEST_GC_TILED_RT=y`
   (`SEL=25`), one jump each; both images built at `5ebda616` on
   2026-12-01 with the marker.
2. A `verdict=done` for each run, and the PERF pages: both need ssh after
   the reset, which a lent machine does not get. A farm node whose key the
   board keeps runs the whole run sheet in one session.

## Session A, gl_test knob off/on at the tip, 2026-12-03 (plan #355, item x2-gltest-knob-on): measured on the Armadillo-X2; stop after one jump

**session A not green, 2026-12-03: the first run, gl_test case 3 with
`gc_tiled_rt` off, passed on the console and ended `verdict=not_back`. The
run sheet's stop rule ends the session at a `not_back`, so no `gc_tiled_rt`
on run was made. The cause is the one of 2026-11-29 to 2026-12-02: the lent
machine's ssh key lives only in the board's tmpfs `/root`, so it is gone after
the reset. `board.sh`'s return check then cannot log in.**

That line replaces the verdict of 2026-12-02 for `w6-default`. W6 stays
undecided and W7 to W9 stay closed.

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), standing in for the
Verdin iMX8MP. This is a kexec-dev development run, never a row of
`8ebe4fc8e:tools/cts/RESULTS.md`. `meta.txt`: `board_measured=Armadillo-X2 (i.MX 8M
Plus, GC7000UL), stands in for the Verdin iMX8MP`. Record:
`records/x2/20261203-0925-gt-case3-off-caf96099/` (gitignored, redacted; the
stamp is the worker's UTC clock and the `<sha8>` is the image's).

- Leases: `target:x2` and `target:x2-console`. The console was only read: no
  character was sent, and no break or line pulse. `target:x2-display` was
  not taken. Reachability was checked first, from the leased worker:
  `ssh -o BatchMode=yes` ran `true` and answered `up 27 min`. Before the jump
  the board read runlevel `default`, `kexec_crash_loaded 0`, crash window
  `268435456`, no container, and HDMI-A-1 at 1920x1080. It was not mid-boot.
- Commit: origin/main `9cb29324` (the tip of 2026-12-03, fetched over HTTPS).
  It contains `44d81e41` (W12a: with the knob on, a depth-only pass gets a
  super-tiled depth surface and early depth) and `8ba73f25`
  (`gc_tiled_chain`, default off), so the knob-on glmark2 rows of 2026-12-02
  at `5ebda616` do not stand for this tip. Shadow's depth pass now takes the
  knob.
- Images, built from a `git worktree add --detach` of `9cb29324` with
  `IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh` (`armadillo_x2/mimx8ml8/a53`,
  Zephyr `af17c0c8aa2a`). Every image carries `gc_wdog_arm: armed`, and only
  the on images carry the `gc_tiled_rt=1` line:

  | image | first case | knob | sha256 (16) | marker | `gc_tiled_rt=1` string |
  |---|---:|---|---|---|---|
  | gt0-off | 0 | off | `caf960992b8dc834` | yes | no |
  | gt0-on | 0 | `-DCONFIG_GL_TEST_GC_TILED_RT=y` | `f24a71eb29c2a257` | yes | yes |
  | gt144-off | 144 | off | `ab39f272677f8a0a` | yes | no |
  | gt144-on | 144 | `-DCONFIG_GL_TEST_GC_TILED_RT=y` | `712fd3042bb4aa2b` | yes | yes |

  The loader (`kexec_zephyr`, `snvs_lpgpr`) was built from the same commit
  with `clang --target=aarch64-none-elf` and the Zephyr SDK's `ld.bfd`. No
  glmark2 image was built: the session stopped before the glmark2 arms.
- Command: `env -u NETBOOT_NO_WATCHDOG -u BOARD_UART SEL=3 X2_CONSOLE_LOG=<file>
  tools/board.sh x2 run <gt0-off image> <logdir> gt-case3-off`. `tools/cts/x2-ping`
  was first in `PATH` and `BOARD_HOST` came from the lease. The dry run
  printed every step first. The console file was filled from the lease's
  serial tool after the image's lines had arrived and before the runner's
  wait ended. Readiness: `board_state=openrc settled uptime 2203s kexec=0
  containers=0 crash_window=268435456 crash_loaded=0`, `rec0=00000000
  53450003 00000000`, `sel=3`, `jump=ok`.
- Console: `gl_test: case 3 depth: PASS`, all 11 checks `ok`, `I:
  gc_gl_test: 1 of 1 cases passed`, `I: gc_gl_test: PASS`, `I: resetting the
  SoC`, then U-Boot `reset cause: watchdog` and Linux at `armadillo login:`.
  The console showed no `gc_tiled_rt=1` line, as expected for an off arm.
  Record words, as decoded by `board.sh` from the console:
  `594b0502 000000a1 0000003f 00000002` (PROGRESS, kernel_up),
  `594b0701 00000040 00000000 00000000` (SWEEP, 1 case finished), and
  `594b010e 0003ff01 0000000b 00000000`
  (`CASE (1) seq 14: case 3 check 255 status 1 (pass) got 0x0000000b want 0x00000000`).
- board.sh, after the runner's 1500 s wait:
  `board.sh x2 gt-case3-off rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=absent record=absent back_after=?s (kexec-dev: a development run, never a row)`
  ssh after the reset first closed during the key exchange and then said
  `Permission denied (publickey,password,keyboard-interactive)`.
  `tools/board.sh x2 status` afterwards gave the same `Permission denied`.
  The board does not need a person: the console shows it booted back to
  `armadillo login:`. Nothing was installed or persisted, and no second
  jump was made.

### Session A gl_test and glmark2 rows at `9cb29324` (`gc_tiled_rt` off and on)

| run | gc_tiled_rt | commit | result | record words | verdict= line | trust |
|---|---|---|---|---|---|---|
| gl_test case 3 (`SEL=3`, gt0) | gc_tiled_rt off | 9cb29324 | PASS, 11/11 checks | `594b010e 0003ff01 0000000b` (CASE case 3 pass) | `board.sh x2 gt-case3-off rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=absent record=absent back_after=?s` | console only, no `verdict=done` |
| gl_test case 3 (`SEL=3`, gt0) | gc_tiled_rt on | 9cb29324 | not run (stop rule after `not_back`) | - | verdict= none, no jump | - |
| gl_test case 44 (`SEL=44`, gt0) | gc_tiled_rt off | 9cb29324 | not run | - | verdict= none, no jump | - |
| gl_test case 44 (`SEL=44`, gt0) | gc_tiled_rt on | 9cb29324 | not run | - | verdict= none, no jump | - |
| gl_test case 169 (`SEL=25`, gt144) | gc_tiled_rt off | 9cb29324 | not run | - | verdict= none, no jump | - |
| gl_test case 169 (`SEL=25`, gt144) | gc_tiled_rt on | 9cb29324 | not run | - | verdict= none, no jump | - |
| glmark2 terrain, shadow, refract | gc_tiled_rt off | 9cb29324 | not run | - | verdict= none, no jump | - |
| glmark2 terrain, shadow, refract | gc_tiled_rt on | 9cb29324 | not run | - | verdict= none, no jump | - |

The last one-commit glmark2 pair is the console reading at `5ebda616`
(2026-12-02, above): on minus off is -0.074, -0.001 and -0.066 ms for
terrain, shadow and refract. All of its runs ended `verdict=not_back`, and
it predates `44d81e41`.

### Why no turn from a lent machine can make session A green

Session A is green only when every run ends `verdict=done`
(`gc-tiled-wire.md`, "Green, and a picture match"). That needs ssh after the
reset. A `not_back` stops the session (`gc-tiled-wire.md`, "The stop rules").
A lent task machine's key is put into the board's tmpfs `/root/.ssh` for one
lease and is lost at the first reset, so its first run always ends
`not_back`. This has happened in every turn since 2026-11-29 (2026-11-29,
2026-12-01, 2026-12-02 and this one). The rule "persist nothing" forbids the one remedy
the scripts offer (`X2_KEEP_KEY`, `persist_file`). Only these routes can
make session A green, and each needs the planner or the owner:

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

## Stop, 2026-12-04 (plan #355, item x2-session-a-c): no jump made, session A not run again

**Written stop: no new measurement. This lent machine cannot build an
armadillo_x2 image (it has no Zephyr workspace, no west and no Zephyr SDK:
`ZEPHYR_WS` is unset and the dependency cache holds no Zephyr tree). A jump
from a lent machine also cannot end `verdict=done`: the board drops the
lent key at the reset (the 2026-12-01 and 2026-12-02 turns above).**

These are checks on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), standing in
for the Verdin iMX8MP. Nothing in this section is a row of
`tools/cts/RESULTS.md`.

- Step 0, reachability: ssh to the leased X2 works from this worker.
  `tools/board.sh x2 status` (read only, no jump) printed `board lease:
  none`, uptime 15568 s, runlevel `default`, `kexec_loaded 0`,
  `kexec_crash_loaded 0`, crash window `268435456`, no container. The board
  is free and was left as found. The console was not opened, and nothing was
  typed on it.
- origin/main tip at the stop: `b00b303b`. The integration tip was `83e724b3`.
- Previous turns already measured these (console readings, no `verdict=done`):
  terrain at `72972ba4` (2026-11-27, 247.588 ms), and terrain, shadow and
  refract with `gc_tiled_rt` off and on at `5ebda616` (2026-12-01/02, the
  table "Session A table at `5ebda616`" above). This turn has nothing new to
  add to them.
- No image was built and no jump was made, so this turn has no verdict line:
  `verdict= stop: not run (no Zephyr workspace or SDK on the lent machine; one not_back jump a turn at most)`.

| commit | gc_tiled_rt | scene | ms a frame | verdict line | record words |
|---|---|---|---|---|---|
| 72972ba4 | - | terrain | - (console of 2026-11-27: 247.588) | verdict= stop: not run (no image could be built here) | - |
| 72972ba4 | - | shadow | - | verdict= stop: not run (same cause) | - |
| 72972ba4 | - | refract | - | verdict= stop: not run (same cause) | - |
| b00b303b | gc_tiled_rt off | terrain, shadow, refract | - (at `5ebda616`: 153.335, 33.328, 46.586) | verdict= stop: not run (same cause) | - |
| b00b303b | gc_tiled_rt on | terrain, shadow, refract | - (at `5ebda616`: 153.261, 33.327, 46.520) | verdict= stop: not run (same cause) | - |

The `gc_tiled_rt` cause and its gain or loss per scene are unchanged from
the `5ebda616` table. Terrain is -0.074 ms, which is inside the 0.1 to 0.25 ms
spread between repeated runs. Shadow is -0.001 ms and refract is -0.066 ms:
the knob takes no draw in either scene.

What session A still needs: a worker that has the Zephyr workspace and SDK
(`tools/setup-gate-host.sh --check`), so that it can build the images, and a
key that the board keeps across the reset (a farm node), so that a run can
end `verdict=done`. Then shadow and refract at `72972ba4` and gl_test 3, 44
and 169 with the knob on can run.

## Before at `72972ba4`, 2026-12-08 (plan #355, item x2-baseline): measured on the Armadillo-X2, from the console

**All three scenes measured at `72972ba4` in one jump, from the console;
the tip side of the before/after pair is the knob-off reading at
`5ebda616` (origin/main's tip on 2026-12-01, above). The run ended
`verdict=not_back` for the known cause (the lent machine's key is lost at
the reset); the board came back to `armadillo login:` and needs no person.**

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), standing in for the
Verdin iMX8MP. This is a kexec-dev development run, never a row of
`tools/cts/RESULTS.md`. `meta.txt`: `board_measured=Armadillo-X2 (i.MX 8M
Plus, GC7000UL), stands in for the Verdin iMX8MP`. Record:
`records/x2/20261208-0937-before3s-29bdfb53/` (gitignored, redacted; the
stamp is the worker's UTC clock and the `<sha8>` is the image's).

- Leases: `target:x2` and `target:x2-console`. The console was only read:
  no character, break or line pulse was sent. `target:x2-display` was not
  taken. Reachability first, from the leased worker: ssh with
  `BatchMode=yes` answered `up 1:02`, runlevel `default`,
  `kexec_crash_loaded 0`, crash window `268435456`, no container.
- Image: a `git worktree add --detach` of `72972ba4`, built with that
  commit's own `tools/cts/zephyr-modules.sh` (`armadillo_x2/mimx8ml8/a53`,
  Zephyr `af17c0c8aa2a`, `CONFIG_GLMARK2_ARGS="-b terrain -b shadow -b
  refract"`, no knob): sha256 `29bdfb5319d3e470...`, footprint 157057024,
  marker `gc_wdog_arm: armed` present, `image build: YAKOGL_SAMPLE_TREE=72972ba4f`.
  The loader (`kexec_zephyr`, `snvs_lpgpr`) was built from origin/main
  `93f53b58` with `clang --target=aarch64-none-elf` and the Zephyr SDK's
  `ld.bfd`; board.sh is that commit's.
- Command: `env -u NETBOOT_NO_WATCHDOG -u BOARD_UART X2_STOP_APPS=1
  X2_CONSOLE_LOG=<file> tools/board.sh x2 run <image> records/x2 before3s`,
  `BOARD_HOST` from the lease, after its dry run. No container was running,
  so nothing was stopped. The jump was made at 09:37:52 UTC; the ssh that
  started the loader ended at the panic (`kexec-jump fail rc=255`, as in
  every crash-route jump).
- Console: `sample: build tree=72972ba4f`, `glmark2: score 1: 3 scenes ran,
  0 failed, 0 unsupported`, `GPU resets 0`, `GL errors raised 0`, `yakogl:
  draws refused 0`, `glmark2: PASS`, `board: holding 20 s, then the reset`,
  then U-Boot and Linux to `armadillo login:`. Record words:
  `yk-record: 594b120e fc3f0001 610c003f 00258320` (GLMARK2 seq 14, score 1,
  status 1 (pass), scenes ran 3, failed 0, unsupported 0, 800x600; the same
  words as the tip's runs but for the score, 1 against 19).
- Display: this time the image printed `E: the LCDIF is not scanning:
  nothing to adopt` on every swap and `eglSwapBuffers: the display refused
  the window's buffer: -19`: HDMI was not scanning when the jump was made
  (on 2026-11-27 the same commit adopted the LCDIF at 1920x1080). The frame
  is still rendered and copied (`show 146` us for terrain), so the swap
  column does not change much, but this run is not a picture-on-HDMI run.
- board.sh, after the runner's 1500 s wait:
  `board.sh x2 before3s rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=absent record=absent back_after=?s (kexec-dev: a development run, never a row)`

### Before and after (console readings, `gc_tiled_rt` absent at `72972ba4`, off at `5ebda616`)

| scene | commit | ms a frame (FrameTime) | FPS | frames | us a frame: gl / swap / frame | the largest GL steps | picture (crc16, mean, black) | verdict line | record words |
|---|---|---:|---:|---:|---|---|---|---|---|
| terrain | 72972ba4 | **267.829** | 4 | 38 | 244819 / 22007 / 266973 | gc frame 232552, program 11145, gc emit 540, gc tiled copy 192 | 0541, 119 129 45, no | verdict= `board.sh x2 before3s rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=absent record=absent back_after=?s` | `594b120e fc3f0001 610c003f 00258320` |
| shadow | 72972ba4 | **855.858** | 2 | 12 | 833898 / 21090 / 854989 | textures 833643, gc ds 84, gc emit 48 | daec, 34 34 34, no | verdict= the same run's line (one image, one jump) | the same words |
| refract | 72972ba4 | **891.025** | 2 | 12 | 861064 / 27523 / 888588 | textures 823793, gc frame 28921, gc emit 136 | 3a49, 23 19 31, no | verdict= the same run's line | the same words |
| terrain | 5ebda616 (tip of 2026-12-01) | **153.335** | 7 | 66 | 129907 / 22762 / 152755 | gc frame 122278, program 6469, gc emit 529 | 5451, 120 130 45, no | verdict= `board.sh x2 srt-off rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=absent record=absent back_after=?s` | `594b120e fc3f0013 610c003f 00258320` |
| shadow | 5ebda616 | **33.328** | 31 | 302 | 177 / 33115 / 33293 | sum 124 (gc emit 67) | a444, 34 34 34, no | verdict= the srt-off line | the same words |
| refract | 5ebda616 | **46.586** | 22 | 217 | 797 / 45496 / 46294 | sum 308 (gc frame 103, gc emit 127) | a1d3, 24 20 32, no | verdict= the srt-off line | the same words |

Gain, before over after: terrain 267.8 to 153.3 ms (1.75x, -114.5 ms),
shadow 855.9 to 33.3 ms (25.7x, -822.5 ms), refract 891.0 to 46.6 ms
(19.1x, -844.4 ms). The picture means agree within one level a channel for
each scene; the crc16 differ, as they do between any two runs.

What it shows:

- **Shadow and refract, cause and gain:** at `72972ba4` both spend about
  0.83 s a frame in glmark2's `textures` step (833.6 and 823.8 ms), the
  rest of the frame being under 30 ms of GL plus the swap. At `5ebda616`
  the whole GL side is 0.2 and 0.8 ms, and the frame is the swap (33.1 and
  45.5 ms, the display's pace). So the gain is plan #328's depth-texture
  path (the depth resolve with wide loads, waiting on its own kick, and no
  cache maintenance on the carve-out), measured on the board for the
  first time at the before commit; it is the 0.83 s, nothing else moved.
- **Terrain, cause and gain:** `gc frame` (the wait for the GPU's kicks)
  falls from 232.6 to 122.3 ms and program setup from 11.1 to 6.5 ms;
  swap stays at 22 ms. That is plan #328's fence IRQ wait, one kick a mip
  chain and the RS copies; terrain's frame is still the GPU's.
- **Terrain at `72972ba4` read 247.588 ms on 2026-11-27** (41 frames,
  `gc frame 213117`, with the LCDIF adopted) and 267.829 ms here: two runs
  of one image differ by 20 ms, all of it in `gc frame`. Whether the
  display not scanning is the cause is not known; the before figure is
  248 to 268 ms, and the gain stands either way.
- **Not measured:** the current origin/main tip `93f53b58` (one jump a
  turn: the key is lost at the reset). Its image is built and ready
  (sha256 `7d7fb19df5bd3c61...`, marker present, the same command); no PERF
  page was read and no run ends `verdict=done`, for the reason "Why no turn
  from a lent machine can make session A green" gives.
