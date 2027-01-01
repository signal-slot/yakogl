<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->

# X2 board sessions: terrain, shadow and refract (plan #328, plan #355)

> Removed code: the knob `gc_tiled_rt` and `src/vivante/tiled_rt.rs` are
> deleted (a7be37c62, their tests in bf9ff8104, issue #24), with W7 to W9's
> tile-status tables. Colour textures and single-sampled renderbuffers are now
> owned TILED storage, drawn in place in every build
> ([`gc-tiled-storage.md`](gc-tiled-storage.md) section 6). What this note says
> of the knob, its images, its arms and its tests is history. The slices stay
> as records of the trees that had it. The derived tiled copies
> (`src/vivante/tiled_copy.rs`, the `gc tiled copy` step) are deleted too, so
> what it says of that step is history, and a defect it calls open in the
> knob-on terrain path went with that path.

This note keeps the causes, the build and run method and the reasons a
session stopped. It holds no figure of an X2 run: a board result is its slice
directory `tools/cts/log/<date>-x2-glmark2-<sha8>/`, read with
`python3 tools/cts/slices.py` (owner's rule of 2026-12-06; no document holds a
count, score or commit of a run). X2 runs are development measurements, never
a row of `tools/cts/RESULTS.md`.

The Armadillo-X2 stands in for the Verdin i.MX8MP (same i.MX 8M Plus SoC and
GC7000UL GPU; farm rule of 2026-11-27). Every X2 record carries
`board_measured=Armadillo-X2 (i.MX 8M Plus, GC7000UL), stands in for the
Verdin iMX8MP` in its `meta.txt`, and the stage-2 common set that ran on it
(`tools/cts/x2-common.sh`) writes `measured-on: armadillo-x2` into its records.

## Method

Tool: `tools/cts/x2-glmark2-scenes.sh`, which runs `tools/board.sh x2 run`
(kexec-dev) per scene, with images built for `armadillo_x2/mimx8ml8/a53`
carrying the watchdog marker `gc_wdog_arm: armed` (found in the image by the
build check; it is printed before the console starts, so it does not show on
the console). Never `NETBOOT_NO_WATCHDOG=1`. Images are built only from
origin/main commits, with that commit's own `tools/cts/zephyr-modules.sh` (a
different module list builds the wrong driver).

```sh
tools/cts/x2-glmark2-scenes.sh --commit <before-sha> <outdir> terrain shadow refract
tools/cts/x2-glmark2-scenes.sh --commit origin/main <outdir> terrain shadow refract
# history (session A): only on a commit before a7be37c62, which still has gc_tiled_rt
tools/cts/x2-glmark2-scenes.sh --commit origin/main --conf CONFIG_GLMARK2_GC_TILED_RT=y <outdir> terrain shadow refract
python3 tools/cts/x2-scene-table.py <outdir>
```

A session needs `target:x2` and `target:x2-console` (the console is read
only: no character is ever sent to it); `target:x2-display` (a NanoKVM) is
observation only and shows the picture. Order of a session
(`gc-tiled-wire.md`, "Session A: the run sheet"):

1. Reachability from the leased worker first: ssh as root, then
   `tools/board.sh x2 status` (it reads the lease, the runlevel,
   `kexec_loaded`, `kexec_crash_loaded`, the crash window and the running
   containers). `board.sh`'s ssh must be the connected ssh on `PATH`.
2. The loader helpers `kexec_zephyr` and `snvs_lpgpr` are gitignored and
   built on the worker (`driver/tools/kexec-zephyr/README.md`; freestanding,
   built here with `clang --target=aarch64-none-elf -O2 -static -nostdlib
   -ffreestanding -fno-stack-protector` and the Zephyr SDK's `ld.bfd`; the
   SDK's own gcc fails the link on the default script's `ram` region).
3. The image from a `git worktree add --detach <sha>` of the commit, then
   `X2_STOP_APPS=1 tools/board.sh x2 run <image> records/x2 <name>` after its
   dry run. Records go to `records/x2/<YYYYMMDD-HHMM>-<name>-<sha8>/`
   (gitignored, redacted; the stamp is the worker's UTC clock and the sha8
   is the image's).
4. The result is read from the console (`glmark2-frame`, `glmark2-steps` and
   `yk-record:` lines, the record words) and, where it helps, from the KVM.
   A slice directory is made from it; nothing else is written down.

A kexec-dev jump ends with a SoC reset (`board: resetting the SoC`, U-Boot
`reset cause: watchdog`) and Linux back at `armadillo login:`. The loader
ends the ssh that started it at the panic (`kexec-jump fail rc=255`), as in
every crash-route jump.

## The runner and the board's containers

The X2 runs an application container (`slint-launcher`) with autostart on at
some times. `board.sh x2 run`'s readiness check (`x2_kexec_ready`) refuses a
jump while any container runs (`something is running (containers N)`, rc 3),
because a crash-route jump ends a container without a shutdown. That stopped
the sessions of 2026-11-24 and 2026-11-25. `c10c1936` lifted it: with the
opt-in `X2_STOP_APPS=1`, once every other readiness word holds, the runner
lists the containers, prints and records one `undo=podman start <name>` per
container in `meta.txt` before anything changes, runs `podman stop -t 5`,
reads readiness again (it must say `containers 0` before anything is
staged), and after the jump starts back what did not come back on its own
(`app_back=`). Autostart (`/etc/atmark/containers/*.conf`), the container
config and the rootfs are never touched. `tools/board/selftest/x2_selftest.sh` pins this
against a fake board. With nothing running the opt-in does nothing but one
extra readiness read. In each record, check `board_measured=` and, when the
opt-in acted, the `undo=`, `app_stop=` and `app_back=` lines.

## One terrain scene in one turn (plan #370)

What fits a turn of a lent machine, from the sessions of plan #370:

- **One jump a turn.** The lease key is lost at the board's reset, so only
  the first `board.sh x2 run` of a turn has ssh. A before/after pair in one
  turn cannot work: each of the two measurements is its own item, and the
  device lease serialises them. A second jump needs a key re-install after
  each reset, a node whose key persists on the board, or an owner decision on
  `X2_KEEP_KEY` (see above).
- **`tools/cts/x2-glmark2-scenes.sh` does not fit a turn.** It uses four
  jumps a scene and waits up to 3300 s a run for ssh, which never comes back
  after the reset. Do not use it from a lent machine.
- **Recipe.** Build one image for the one scene (`-b terrain`) from a named
  origin/main commit with the watchdog marker, record `podman ps` and the
  as-found state, run one `X2_STOP_APPS=1 tools/board.sh x2 run`, and read the
  result from the console (`yk-record:` line, `CASE ... status 1 (pass)`,
  `PASS`). Quote every verdict line in the report, even a `not_back`, with
  `podman ps` before and after. Records under `records/` do not survive a
  turn, so the report carries the console lines verbatim.
- **Who owns `not_back`.** Every X2 run from a lent machine ends `not_back`
  (rc 5) after the 1500 s wait. The fix belongs to plans #396/#397
  (`tools/board.sh`): a key route across the reset, or the console's PASS
  accepted as the verdict. A session only names it; it does not edit
  `board.sh`.
- **`slint-launcher` rule.** It is the board's autostarting container. It has
  been found Exited and broken (a DRM `EACCES` restart loop). Stop it only
  for the session through `X2_STOP_APPS=1`, and leave it as found: if it was
  Exited before, do not start it; if it was Up, start it back (`app_back=`);
  never touch its autostart or config.
- **Helper build.** The kexec-zephyr helper's build line with
  `-fuse-ld=lld` fails on a machine without lld. The Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd` with `--target=aarch64-none-elf` links it.

## The crash route's interrupt check

Plan #417's first X2 sessions were refused at the jump by
`crash_irq_check` (`driver/tools/kexec-zephyr/crash_irq.h`): its list of
measured interrupt chips came from the NanoPC-T6, and the X2 keeps handlers
on two more chips, `gpio-mxc` and `irqsteer`. The loader printed "an
interrupt is left on a chip the crash route was not measured with ... not
triggering", unloaded the crash image, and the runner reported `not_back` for
a jump that never happened. `fa8dcf85` picks the list at run time from the
device tree's compatible string (`fsl,imx8mp` adds the two MMIO chips, which
set no irq bus lock, so the panic path never sleeps; any other board keeps
the T6 list). With it the loader prints `crash: i.MX 8M Plus (fsl,imx8mp):
gpio-mxc and irqsteer rows are let through`, which is what shows the X2 list
was in use; `crash_irq_test.c` covers the parsing on the host.

## Why runs from a lent machine end `not_back`

A lent task machine's ssh key is installed in the board's tmpfs `/root/.ssh`
for one lease and is lost at the first reset. After a run's reset ssh says
`Permission denied (publickey,...)`, `board.sh` waits its 1500 s and writes
`verdict=not_back` (rc 5), although the console shows Linux back at the login
prompt and the record is read from the console's `yk-record:` line. So:

- a lent machine gets one jump a turn, and a run never ends `verdict=done`;
  neither the PERF pages nor ssh after the reset are available;
- the board does not need a person after such a stop, and no second jump is
  made (the stop rule: a `not_back` ends the session, no retry);
- the one remedy the scripts offer, `X2_KEEP_KEY` (`persist_file`), persists
  something on the board, which the session rules forbid;
- routes that could make a session `verdict=done`, each an owner or planner
  decision: a session from a farm node whose key is already persisted on the
  board and which runs the whole run sheet in one lease; an owner decision
  allowing `X2_KEEP_KEY` for one session with a byte-for-byte restore (as
  `tools/cts/imx8mp-gles3-board.sh` does); connected installing the lease key
  again after each reset; or a green rule for the X2 that accepts the
  console's verdict record (`CASE ... status 1 (pass)` and `PASS`) in place
  of `verdict=done` (written in `gc-tiled-wire.md`, "Session A").

For the same reason, one image carries the three scenes and one jump runs
all of them (`CONFIG_GLMARK2_ARGS="-b terrain -b shadow -b refract"`),
instead of `x2-glmark2-scenes.sh`'s one image a scene with its PERF page.
The one-boot A/B image (`CONFIG_GLMARK2_GC_TILED_RT_AB`) and the gl_test A/B
image of those sessions ran the knob off and then on in one boot (history:
the `gc_tiled_rt` images can no longer be built from main). Records made without ssh are
read from the console: the `INDEX.txt` of the run directory then holds the
record decoded from the console's line.

## Stops, and what each one showed

The sessions below ended without a measurement. Each is recorded here by its
cause; none left the board changed.

- **The board is not reachable from the worker (2026-11-11 to 2026-11-29).**
  The worker had no `target:x2` or `target:x2-console` lease, so `BOARD_HOST`
  was unset, the board's name did not resolve and the worker had no key for
  it (`ask_farm`: the board is reached as root over Tailscale and accepts
  logins only from a fixed set of farm nodes; its serial console is plugged
  into another farm node and is read only). No jump was made, no image was
  built, the board was not touched. The earlier `not_back` runs of the
  terrain and dtpu sessions came from the runner losing the board, not from a
  measured hang. Reachability from the leased worker is therefore the first
  step of every session, before any jump.
- **The board was turned off on the farm (from 2026-11-17).** No session
  could lease it.
- **A container ran on the board (2026-11-24 and 2026-11-25).** See "The
  runner and the board's containers". Stopping the container or changing its
  autostart was not an agent's to do. The terrain image built, and the run
  stopped at the readiness check before anything was copied; the board was
  left as found.
- **The crash route's interrupt check refused the jump (2026-11-27).** See
  above. Images built and dry runs read right; Linux never went down.
- **No Zephyr workspace on the lent machine (2026-12-04).** A lent machine
  without `ZEPHYR_WS`, west and the Zephyr SDK cannot build an
  `armadillo_x2` image (`tools/setup-gate-host.sh --check`). A session needs
  a worker that has them.
- **`not_back` after one jump (several sessions from 2026-11-27).** See "Why
  runs from a lent machine end `not_back`". The console's lines were still
  read as a development reading.
- **The LCDIF was not scanning (one run).** The image printed `E: the LCDIF is
  not scanning: nothing to adopt` on every swap and `eglSwapBuffers: the
  display refused the window's buffer: -19`; HDMI was not scanning when the
  jump was made. The frame is still rendered and copied, but that run is not a
  picture-on-HDMI run. Whether the display not scanning moves the frame time
  is not known.

## Causes

What the console readings of the sessions showed, in words (the numbers are
in the slice directories):

- **Shadow and refract before plan #328:** almost the whole frame was
  glmark2's `textures` step, the depth-texture path. Everything else (the rest
  of GL plus the swap) was small. The cause is the depth resolve and its
  waiting, which plan #328 fixed with wide loads, the resolve waiting on its
  own kick and no cache maintenance on the carve-out. This was measured on
  the board for the first time at the before commit; it is that step, and
  nothing else moved. After it, the GL side of both scenes is a small part of
  the frame, and the frame is the swap, the display's pace.
- **Terrain:** the frame is the wait for the GPU's kicks (`gc frame`); the
  swap is a small, steady part. Plan #328's fence IRQ wait, one kick a mip
  chain and the RS copies shortened that wait and program setup. What
  remains is GPU shading (`gc-slow-terrain.md`, rank 1), not the target
  layout.
- **`gc_tiled_rt` on (W1 to W5, then W12a's no-colour arm):** at one commit,
  on against off moved no scene beyond the spread of repeated runs of one arm.
  Terrain's `gc frame` wait is a little shorter and the swap and CPU-side
  program setup and emit a little longer; the early depth W5 turns on removes
  almost nothing, as `gc-terrain-overdraw.md` modelled from `make_grid`'s
  draw order (already almost no overdraw). Shadow and refract were the
  control: on the commit of the runs, no draw of theirs qualified for a tiled
  shadow (`gc-tiled-wire.md`, "Status"). Since then W12a's no-colour arm
  gives shadow's depth pass a super-tiled depth surface and early depth with
  the knob on, and refract's pass takes a tiled shadow too (one RS copy back);
  the runs of this paragraph predate both. Shadow's
  on run is the first board answer to W12's question (the texture unit
  reading a PE-written super-tiled depth surface with the MMU off), and it
  needs a commit at or after that arm.
- **`gc tiled copy` is not the knob's cost.** The step is there with the knob
  off (plan #328's tiled copies by the RS), so a reading that the RS round
  trip is the knob's CPU cost does not hold. The knob's CPU side is the emit
  and program setup.
- **Pictures:** the crc16 differ between any two runs, knob off against off
  as well, because glmark2 animates by time and each scene's last frame
  depends on when it was drawn. By the picture value's rule
  (`driver/docs/glmark2.md`, "The picture value") the mean decides. Neither
  arm was black, every run passed with no GL error, no GPU reset and no
  refused draw, and the knob-on pictures seen on HDMI were right (terrain
  whole with no tile pattern or band, the lit horse and its shadow, the
  refracting bunny). A side-by-side match by eye needs the off arm seen too.
- **Host prediction, not measured:** `gc-slow-host-counts.md` ("Predicted
  effect of gc_tiled_rt") holds the host model's estimate per scene; its
  depth-resolve cause for shadow and refract was an estimate taken from an
  AM62P figure, which the host (where the resolve takes about a millisecond)
  cannot decide. A session should note whether its commit includes
  `25fa1a96` (wide loads in the resolve).

## Session A (plan #304/#355): what the slices say

Measured on the Armadillo-X2. The glmark2 A/B run is the slice
`tools/cts/log/2026-12-11-x2-glmark2-36e658e4-ab/` (one boot, `gc_tiled_rt` off then on, both arms
printed in full). The gl_test A/B ended as a written stop,
`tools/cts/log/2026-12-11-x2-gltest-36e658e4-ab/`: the one jump of the lease
was spent on the glmark2 A/B and the lent machine's ssh key did not survive
the reset (see "Why runs from a lent machine end `not_back`"); the board was
not hung and needs no person. The before commit was measured later, with
`X2_KEEP_KEY=1` (see "The before slice").

Per scene, on against off: terrain, shadow and refract were each within noise.
The ab-ts slice (`tools/cts/log/2026-12-21-x2-glmark2-722a5b08-ab-ts/`) found
terrain's frame held by the CPU's waits on GPU kicks, not by fragment shading
instead: the host probe `tests/gc_chain_open_kick.rs` shows which kicks of a
terrain frame make the CPU wait, and the target layout does not change them;
shadow and refract are held by the display, not by the GPU. Refract had a colour
target with a depth texture, which the tiled-target rule then refused, so it
rendered the same stream both ways (since W12a its pass takes a tiled shadow); shadow's depth-only pass takes the no-colour arm but
the frame stays held by the display (shadow and refract are rounded to whole
display periods at one screen buffer, and the copy to the screen runs in series
with the GPU frame), so its kick and RS counts do not move.
Every swap in the run includes a failed cold HDMI bring-up (the slice's README),
so the swap share is inflated equally in both arms.

Console-green by the rule in `gc-tiled-wire.md` ("Console-green (X2, one-boot A/B
images)"): both arms, `gc_tiled_rt` off and on, are console-green, and neither is `green` because the run ended `verdict=not_back`. The slice's README holds the grade beside the verdict line, which board.sh printed, verbatim, for the slice `tools/cts/log/2026-12-11-x2-glmark2-36e658e4-ab/`:
`board.sh x2 gm-ab rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=absent record=absent back_after=?s (kexec-dev: a development run, never a row)`
This decided nothing for W6 by itself (history: W6 no longer applies, see "Results").

The second knob A/B, at a commit carrying W7 and W8 (`gc_tiled_rt` off then on,
one boot): `tools/cts/log/2026-12-21-x2-glmark2-722a5b08-ab-ts/`. Both arms are
console-green and the run ended `verdict=done`; board.sh printed (the return time and the count left out):
`board.sh x2 gm-ab-ts rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=unread record=594b120e,fc3f0013,610c003f ... (kexec-dev: a development run, never a row)`
The figures are only in the slice.

## The before slice and the repeat

Measured on the Armadillo-X2, not the Verdin.

- Before, `72972ba4`: `tools/cts/log/2026-12-13-x2-glmark2-72972ba4/` (one image, one boot, the three
  scenes, no knob, so a single arm; the console is kept in the slice). board.sh
  printed, verbatim:
  `board.sh x2 gm-72972ba4 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=absent record=594b120e,fc3f0001,610c003f back_after=82s unsupported=0 (kexec-dev: a development run, never a row)`
  Console record words: `yk-record: 594b120e fc3f0001 610c003f`, `3 scenes
  ran, 0 failed, 0 unsupported`, `GPU resets 0`, `draws refused 0`,
  `glmark2: PASS`, `gc_wdog_arm: armed` in the image. The run is
  console-green and `verdict=done`.
- Repeat of the session A image (`36e658e4`, `gc_tiled_rt` off then on) for
  run-to-run spread: `tools/cts/log/2026-12-13-x2-glmark2-36e658e4-repeat/`, also `verdict=done`
  (`yk-record: 594b120e fc3f0012 610c003f`); board.sh printed (the return time and the count left out):
  `board.sh x2 gm-ab-36e658e4-repeat rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=absent record=594b120e,fc3f0012,610c003f ... (kexec-dev: a development run, never a row)`
  It agrees with the session A slice `tools/cts/log/2026-12-11-x2-glmark2-36e658e4-ab/` to well
  within the knob's effect, so the spread of one arm is small.
- Session A, `gc_tiled_rt` off against on: `tools/cts/log/2026-12-11-x2-glmark2-36e658e4-ab/`; the
  knob moved none of the three scenes beyond the spread.

Per scene, before (`72972ba4`) against the tip (`36e658e4`, knob off), from the
`glmark2-steps` lines (the figures are only in the slices):

- **terrain: held by the CPU's waits on GPU kicks.** The frame is the `gc frame`
  step; the ab-ts slice (`tools/cts/log/2026-12-21-x2-glmark2-722a5b08-ab-ts/`) and
  the host probe `tests/gc_chain_open_kick.rs` show that the CPU waits on GPU kicks
  during the frame. Plan #328's shader and compiler fixes and its kick and copy
  changes shortened that work; the before and tip figures are only in the slices,
  and no claim of how much is made here.
- **shadow: much faster.** The per-frame `textures` step, which held nearly the
  whole frame before, is gone at the tip (the depth resolve no longer runs on
  the CPU per frame); the frame is now held by the display (the ab-ts slice
  `tools/cts/log/2026-12-21-x2-glmark2-722a5b08-ab-ts/`), not by a GPU wait.
- **refract: much faster.** Same: the `textures` step is gone, and `gc frame`
  fell as well.
- Reading caveat: the two code versions meet the cold display differently
  (before: the LCDIF not scanning, every swap refused with -19; the A/B
  slices: a failed cold HDMI bring-up, -116). `swap` is not comparable;
  `textures` and `gc frame` are.
- `gc_tiled_rt` itself (session A): no scene moved beyond the spread; see
  `tools/cts/log/2026-12-11-x2-glmark2-36e658e4-ab/`. With W7 and W8 landed
  (`tools/cts/log/2026-12-21-x2-glmark2-722a5b08-ab-ts/`) they found no gain
  either: terrain waits on GPU kicks, and shadow and refract wait on the display.
- W12a (`gc_tiled_rt` off against on, with W9 and W12a landed):
  `tools/cts/log/2026-12-23-x2-glmark2-ed0102cf-abw12a/`. This session used 3 screen
  buffers (the earlier A/B slices used 1), so its frame times are not comparable with
  theirs. Both arms are console-green; board.sh printed, verbatim, from the slice README:
  `board.sh x2 gm-abw12a rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=unread record=absent back_after=?s (kexec-dev: a development run, never a row)`
  (the ssh key was gone after the watchdog reset; the console shows the board back at its
  login). Per scene, with the knob on:
  - **refract: faster, and its picture matches** knob off (the per-channel means
    agree). Its shadow pass now takes the tiled shadow arm: the depth texture
    is sampled in place from the super-tiled depth surface, so the per-frame depth
    resolve is gone.
  - **shadow: slightly faster**, and its picture matches. It takes the same in-place
    sampling, but the frame is held by the display, so removing the resolve gains little.
  - **terrain: barely moves**, because it is held by the CPU's waits on GPU kicks, which
    the knob does not remove. **Its knob-on picture is wrong** (brighter and bluer than
    knob off, which still matches earlier slices), so its time is the time of a wrong
    picture. The cause is open (a new defect, in the knob-on terrain path since
    the W7 and W8 slice).
- `chain_open_kick` off against on (gc-kick-continue.md C5: the mipmap chain stays in
  the open kick), measured on the Armadillo-X2, `gc_tiled_rt` left
  off in both arms, 3 screen buffers:
  `tools/cts/log/2026-12-24-x2-glmark2-d540dd94-abchain/`. Both arms are console-green;
  board.sh printed, verbatim, from the slice README:
  `board.sh x2 gm-abchain rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=unread record=absent back_after=?s (kexec-dev: a development run, never a row)`
  (the ssh key was gone after the watchdog reset; the console shows the board back at its
  login). With the knob on:
  - **terrain:** the CPU's waits leave the GL calls (the gl time of a frame falls to a
    small part of what it was) and reappear in the swap, so the frame as a whole barely
    moves. The GPU time of a frame is the same in both arms. This confirms the host pins
    in `tests/gc_chain_open_kick.rs` (11 kicks to 1): the CPU was waiting on GPU kicks,
    and removing those waits is not enough, because the frame is then held by GPU time.
    The next lever for terrain is GPU work per frame, not CPU waits. Its picture matches
    knob off.
  - **shadow and refract:** no change beyond noise; the pictures match. Refract's GL
    time drops but the time moves to the swap.
- gl_test cases 3 and 44 with `gc_tiled_rt` off and on, one boot, both passing: `tools/cts/log/2026-12-20-x2-gltest-adeb8c38-ab/` (it replaces the written stop above).

## Results

Every result is a slice directory under `tools/cts/log/<date>-x2-glmark2-<sha8>/`
(read with `python3 tools/cts/slices.py`): the before commit `72972ba4`, the
origin/main tip with `gc_tiled_rt` off, and the same commit with it on, plus
the gl_test cases 3, 44 and 169 off and on. The first stage-2 common set on
the X2 (`tools/cts/x2-common.sh`) is a separate record whose glmark2 row was
`not_back`, so it is not a completed common record.

Answered since: a run ending `verdict=done` with both arms console-green and
matching pictures is `tools/cts/log/2026-12-21-x2-glmark2-722a5b08-ab-ts/`.
gl_test with the knob on is in `tools/cts/log/2026-12-20-x2-gltest-adeb8c38-ab/`
and `tools/cts/log/2026-12-22-x2-gltest-4e6f7f14-ab169/`: case 169 fails
identically in both arms, from a depth-view swizzle defect, not the knob. Tile
status works with the MMU off (`docs/notes/gc-ts-probe.md`). W7, W8, W9 and
W12a were merged behind `gc_tiled_rt`. The knob and W7 to W9's tile-status
tables are deleted since (issue #24). W6 (the knob on by default) no longer
applies: owned targets are tiled in every build. The off/on slices named in this
note are history of the deleted knob. The PERF pages of those runs (and so the
on arm's page 4 fallbacks against off's) were never read.
