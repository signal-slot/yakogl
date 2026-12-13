# Raspberry Pi 4 gl_test (GT row) at 07d901c6

Issue #1196 (plan #440, item pi4-common-r3): the Pi 4 part of the stage-2
common set at the commit of the AM62P's and the i.MX8MP's slices
`2026-12-09-{am62p,imx8mp}-gltest-07d901c6`. Run day 2026-12-13 (UTC).

## What ran

- Commit `07d901c6` (`07d901c6157861e1b6f8b847923a4c64433641ee`, on
  `origin/main`), built in a worktree of that commit only:
  `tools/cts/board-stage.sh pi4 common` (the same session as
  `2026-12-13-pi4-glmark2-07d901c6`), row GT of `tools/cts/common-tree.txt`.
- Image: the V3D gl_test build, the common list 5,58,59,66,67,102,3,9,11,12,13,4,178
  (13 cases) on one context; sha256
  `a5f5769fedf8bb229a94c44b56c5aed37c24ccd3ad279800bef84e558d6afed8`,
  `V3D_BUILD=07d901c61`, zephyr `af17c0c8aa2a`; the PM watchdog armed.
- Boot: tryboot; the record at 10:00:58 UTC, back in Linux after 261 s.

## The runner's verdict line

```
board.sh pi4 GT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=261s
```

`tools/cts/common-tally.py`: `gl_test passed 13 of 13 (0 failed, 0 timed out); failing: none`.

## Files

- `GT.console.txt`: the redacted console, the Zephyr side from the boot
  banner to `v3d_gl_test RECORD end` (the image prints cases 4 and 178 twice
  and then its `v3d_gl_test: case N` list; `slices.py cases` reads one line per case).
- `cases.tsv`: `python3 -I tools/cts/slices.py cases` of `GT.console.txt`.
- The whole redacted record stays in the gitignored
  `records/pi4/20261213-0951-common-07d901c6/`.
