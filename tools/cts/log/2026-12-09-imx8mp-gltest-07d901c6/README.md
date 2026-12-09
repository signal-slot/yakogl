# i.MX8MP gl_test (GT row) at 07d901c6, measured on the Armadillo-X2

Issue #1196 (plan #362, item run-x2-slices-07d901c6). The Verdin i.MX8MP is
off the farm; under the farm rule of 2026-11-27 this i.MX8MP row was measured
on the Atmark Armadillo-X2 (i.MX 8M Plus, Vivante GC7000UL: the same SoC and
GPU). It is a kexec-dev run (the crash-route jump from Armadillo Base OS), a
development run in `board.sh`'s words. Run day 2026-12-09.

## What ran

- Commit `07d901c6` (`07d901c6157861e1b6f8b847923a4c64433641ee`, on
  `origin/main`), built in a worktree of that commit only:
  `bash tools/cts/x2-common.sh --commit 07d901c6 --rows gt` (gl_test, the
  default case list, `armadillo_x2/mimx8ml8/a53`,
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`). Image sha256 `8e4c588f8bbe67bd...`,
  zephyr `af17c0c8aa2a`.
- Console: UART2 through the farm's serial tool, which held the bridge, so
  `board.sh` read it from `X2_CONSOLE_LOG` (a file fed from the tool);
  `X2_KEEP_KEY=1` kept the lease's ssh key over the reset and put the
  persisted `authorized_keys` back afterwards (`key_restore=` in the record).

## The runner's verdict line

```
board.sh x2 GT rc=4 verdict=bad_record boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=absent record=594b010e,000a0107,0011002f back_after=39s (kexec-dev: a development run, never a row)
```

The tally reads the SNVS record as `CASE (1) seq 14: set status 7 (passed or
failed: not readable without cases run); passed 47 of - run; skipped 1`. The
console's end line:

```
gl_test: all: 2 of 49 cases failed (47 passed; 0 timed out; first failure case 10 at index 8; second failure case 17; 1 skipped, first skip case 16); precompiled hits 0, compiler runs 190
```

The failing checks: case 10 prims, the 1, 3 and 5 px points read black
(checks 23, 26, 27, 28, 31); case 17 ctx2, `A: clear colour kept = 0 want 1`
(check 15). Case 16 msaa ran its 1x half and skipped the 4x half (no 4x EGL
config offered).

## Files

- `console.txt`: the redacted console from the jump to the image's reset line
  (the next boot is left out).
- `cases.tsv`: `python3 -I tools/cts/slices.py cases` of `console.txt`.
- The whole redacted record (`INDEX.txt`, `meta.txt`, `snvs.txt`, the whole
  console, `tally.txt`) stays in the gitignored
  `records/imx8mp/20261209-0753-x2-gt-07d901c6/`.
