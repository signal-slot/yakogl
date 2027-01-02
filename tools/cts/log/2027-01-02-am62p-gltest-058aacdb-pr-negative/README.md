<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# AM62P: the forced partial render stops with the knob off and passes with it on (pr-negative, 2027-01-02)

**Result.** One commit, two boots, each leg run once. Both ended as expected.

- **Knob off: the stop.** Case 217 (forcedpr) runs out of parameter memory, the
  render service stops with cause 2, no partial render is made and the case ends
  as TIMEOUT. That stop is the wanted result of this leg (the known negative).
- **Knob on: PASS.** The same case completes with 1 partial render, the pixel
  read-back passes, 0 GPU recoveries and no `render: stopped` line.

Verdin AM62P (PowerVR BXS-4-64), plan #250 item board-pr-negative (issue #2).
The knob is `CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER`. Both legs cap the free
lists at 512 pages.

| log | knob | case 217 | partial renders | GPU recoveries / HWR counter | `render: stopped` lines |
|---|---|---|---|---|---|
| `217-off` | off | TIMEOUT | 0 | 0 / 0 | 1 (cause 2) |
| `217-on` | on | PASS | 1 | 0 / 0 | 0 |

## The lines behind the table

```
217-off.log:
E: render: stopped: the parameter manager out of memory with its freelist at the maximum (list 1, 0 KiB); no kick is waited for or taken from now on
gl_test: forcedpr: FAIL stopped: 1220 layers (1 step): requests 0 (served 0, refused 0), notices 1, stop 2, partial renders 0, GPU recoveries 0
gl_test: case 217 forcedpr: TIMEOUT

217-on.log:
W: render: at maximum (list 1, 512 pages), awaiting the firmware's partial render for up to 10 s
I: render: partial render after the at-maximum notice (list 1); its wait is over
gl_test: forcedpr: PASS: 1220 layers (1 step): requests 0 (served 0, refused 0), notices 1, stop 0, partial renders 1, GPU recoveries 0
gl_test: case 217 forcedpr: PASS
```

## pr-verdict

`python3 -I tools/cts/pr-verdict.py --expect stop 217-off.log 217`, exit 0:

```
pr-verdict: case 217 TIMEOUT partial_renders=0 oom=1 hwr=0 stopped=cause2
pr-verdict: forcedpr FAIL stopped layers=1220 steps=1 partial_renders=0 recoveries=0
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: OK
```

`python3 -I tools/cts/pr-verdict.py --expect pr 217-on.log 217`, exit 0:

```
pr-verdict: case 217 PASS partial_renders=1 oom=1 hwr=0 stopped=no
pr-verdict: forcedpr PASS layers=1220 steps=1 partial_renders=1 recoveries=0
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: at-maximum wait resolved by partial render
pr-verdict: class 1 success
pr-verdict: OK
```

`tools/cts/pr-c2-check.sh`, on a directory that holds only this slice:

```
pr-c2-check: OK knob-off 2027-01-02-am62p-gltest-058aacdb-pr-negative/217-off.log knob-on 2027-01-02-am62p-gltest-058aacdb-pr-negative/217-on.log
```

## Images

Both from commit `058aacdb421c188bd106ed464b1b88032ad13744` (on origin/main;
each image prints `build tree=v0.1.0-10956-g058aacdb4`), for
`verdin_am62p/am62p54/a53`.

| log | command | zephyr.bin sha256 | size |
|---|---|---|---|
| `217-off` | `tools/cts/pr-session.sh pr-negative --leg 217-off` | `1d3bbe13d42ef54f995938ba01c8a791af13edbc40efce705c8e88aa9e8f55ce` | 4251584 |
| `217-on` | `tools/cts/pr-session.sh pr-negative --leg 217-on` | `52ddf44b0cf0a608879f2b783a5b67a19be322c57f3c583aa7e77953aab3af86` | 4251592 |

- The Kconfig fragments are `tools/cts/pr-configs/gl_test-217-off.conf` and
  `gl_test-217-on.conf`.
- The script names its directory after the session (`-pr-pr-negative`) and its
  log after the image (`gltest.log`), so a second leg under the same name writes
  over the first. The first leg's log was copied aside before the second ran,
  then the directory and both logs were renamed and this README replaced the
  script's.
- Each image arms the watchdog (60 s expiry) and feeds it for 150 s (`rti_arm:`
  line). Boots were `BOARD_BOOT=uboot-mmc`, one image at a time.
- Afterwards Linux was up (`systemctl is-system-running`: running), and
  `yako_once` and `yako_default` were empty.

## board.sh verdict lines

`verdict=failed` of `217-off` is the runner's reading of a gl_test case that did
not pass, which is this leg's expected outcome.

```
board.sh am62p pr-pr-negative-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=77s
board.sh am62p pr-pr-negative-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=82s
```
