# i.MX8MP glmark2-es2 (GM row) at 07d901c6, measured on the Armadillo-X2

Issue #1196 (plan #362, item run-x2-slices-07d901c6). The Verdin i.MX8MP is
off the farm; under the farm rule of 2026-11-27 this i.MX8MP row was measured
on the Atmark Armadillo-X2 (i.MX 8M Plus, Vivante GC7000UL: the same SoC and
GPU). It is a kexec-dev run (the crash-route jump from Armadillo Base OS), a
development run in `board.sh`'s words. Run day 2026-12-09.

## What ran

- Commit `07d901c6` (`07d901c6157861e1b6f8b847923a4c64433641ee`, on
  `origin/main`), built in a worktree of that commit only:
  `bash tools/cts/x2-common.sh --commit 07d901c6 --rows gm` (glmark2 sample,
  default 33-entry list, 800x600, `armadillo_x2/mimx8ml8/a53`,
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`). Image sha256 `92da58a2c3c36296...`,
  `YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=07d901c61`, zephyr
  `af17c0c8aa2a`.
- Console: UART2 through the farm's serial tool, which held the bridge, so
  `board.sh` read it from `X2_CONSOLE_LOG` (a file fed from the tool);
  `X2_KEEP_KEY=1` kept the lease's ssh key over the reset and put the
  persisted `authorized_keys` back afterwards (`key_restore=` in the record).

## The runner's verdict line

```
board.sh x2 GM rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=absent record=594b120e,fc3f001b,6184003f back_after=385s unsupported=0 (kexec-dev: a development run, never a row)
```

The console's end lines:

```
glmark2: score 27: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
glmark2: GL errors raised 0, draws that sampled an incomplete texture 0
```

## Files

- `console.txt`: the redacted console from the jump to the image's last line,
  without the repeated HDMI retry lines (its title says which and how many).
  Throughout the run the image's cold HDMI bring-up for 1920x1200 failed in
  stage 2 (-116) and was retried; the NanoKVM on HDMI takes 1920x1080.
- `cases.tsv`: `python3 -I tools/cts/slices.py cases` of `console.txt`
  (`value=ms`: ms per frame).
- The whole redacted record (all console lines, `INDEX.txt`, `meta.txt`,
  `snvs.txt`, `ms-per-scene.tsv`, `tally.txt`) stays in the gitignored
  `records/imx8mp/20261209-0806-x2-gm-07d901c6/`.

terrain, shadow and refract (#15, #1106) are in `cases.tsv` as measured; they
are not judged here.
