<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# `tools/cts/testdata/mali-glmark2-run/`

The fixtures of `tools/cts/mali-glmark2-selftest.sh`, which drives the
NanoPC-T6 glmark2-es2 runner `tools/cts/mali-glmark2-run.sh` without a board.

- `bin/ssh`, `bin/scp`: put first on the runner's PATH. They run the board's
  side on this host: the login's home is `FAKE_BOARD/home`, a real directory,
  so the stage path the runner resolves is the path it stages to and the
  path the fake program's `lib=` names; `/proc/sys/kernel/random/boot_id` is
  mapped to `FAKE_BOARD/boot_id`. Every call is logged (`FAKE_LOG`), so the
  self-test can prove that `--dry-run` and a refused build make none. While
  `FAKE_BOARD/down` exists the board is gone (ssh exit 255, no output).
- `board-bin/`: the board's tools the host may lack or must not answer for
  the host: `dmesg` prints `FAKE_BOARD/kmsg` (the ring), `fuser` says nobody
  holds the render node unless `FAKE_BOARD/busy` exists, `uname -r` answers
  as the T6's Armbian does. `timeout` acts as GNU timeout at the limit
  (SIGTERM to the process group, SIGKILL after `-k`), but counts the limit
  from the moment the scene says it hangs (the file `FAKE_HANG_MARK` names,
  made by the fake program's `hang` and `hangterm`), not from its start: a
  scene that does not hang is never cut, however loaded the host (issue
  #25434: a 2 s limit from the start made normal scenes hangs on a busy
  host). `setsid`, `pkill`, `pgrep` and `df` are the host's own; `pkill` and
  `pgrep` only ever match the per-run stage path under the self-test's
  directory.
- `fixture-build/`: a build directory in the layout `mali-glmark2-build.sh`
  makes (`bin/glmark2-es2-mali`, `lib/libGLESv2.so.2` and `libEGL.so.1`,
  `share/glmark2/`, `BUILD-INFO`; the self-test rewrites `commit=` and
  `dev=`). Its `glmark2-es2-mali` is a script that takes `--size 800x600 -b
  <scene>`, prints glmark2's result line, the pair's `yakogl-mali: loaded`
  line when the `libGLESv2.so.2` its `LD_LIBRARY_PATH` finds is the
  fixture's, a `glmark2-picture:` line and a `yakogl-mali-exit:` line.
- `scenarios/*.tsv`: what the fake program does to a scene
  (`<scene><TAB><action>`): `glerror`, `oom`, `refused`, `gpufault` and
  `jobtimeout` (with `kmsg/gpu-fault.txt` or `kmsg/job-timeout.txt` written
  to the board's ring), `setupfail`, `crash`, `hang`, `fpsonly`, `split` (the
  result line on a line of its own after the back end's stdout log, glued to
  the header: the NanoPC-T6's shape), `lostssh`,
  `reboot`, `nolib`, `foreignlib`, and the fault paths: `pagefault`,
  `csfatal`, `csfault` (the v6.18 messages of `kmsg/page-fault.txt`,
  `cs-fatal.txt`, `cs-fault.txt`: a prefixed header, unprefixed detail
  lines), `hangterm` (a job timeout, then a hang that ignores SIGTERM),
  `wedge` (a page fault, then every later process dies: the dead device),
  `faultdown` (a page fault, then the board goes away at the next process);
  a scene without a line draws cleanly.
- `scenes.txt`: a `--scenes` file (an index, a scene with `;`, a scene
  without options).

The host name `board.invalid`, the address `198.51.100.7` (TEST-NET-2) and the
MAC `02:00:5e:00:53:01` (documentation range) appear in the inputs on
purpose: the self-test checks that the run directory keeps none of them.

`fbdump.txt` is a 16x12 frame dump in `glmark2-fb.py`'s format (begin line,
twelve row lines, end crc32) with its `glmark2-picture:` line, built with that
script's own `crc16`/`picture_value`; `@INFO@` stands for the scene's info
string. The fixture `glmark2-es2-mali` prints it on stderr, in place of the
800x600 picture line, when `GLMARK2_FB=1` is set (the runner's `FB_DUMP=1`).
