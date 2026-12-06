# Verdin iMX95 dEQP-GLES2, rows T6S1R01-T6S1R12 on Zephyr from f00ec7b5

Session S1a of the dEQP-GLES2 tree run of 2026-12-06 (issue #7): rows T6S1R01 to T6S1R12 of
`tools/cts/mali-gles2-tree.txt` (the NanoPC-T6's `# image` rows, unchanged), one Zephyr image per
row, on the Toradex Verdin iMX95 (Mali-G310) on its Mallow carrier, each started by U-Boot's
one-shot hook from the eMMC. Times are host time (JST).

## What ran, against what

- Commit `f00ec7b5` (`f00ec7b5436257747cb36fd89fbe1746e541d597`, on `origin/main`), built from a detached checkout of it:
  stage 1 `tools/cts/cts-build-zephyr.sh` with `BOARD=verdin_imx95/mimx9596/a55` (VK-GL-CTS 93bca018,
  the recipe of `tools/cts/deps.toml` `DEQP_WORK`), the firmware header from `driver/tools/mkmalifw.sh`
  (`MALI_CSFFW`, not committed), stage 2 `tools/cts/imx95-deqp-images.sh tools/cts/mali-gles2-tree.txt <img-dir>`.
- Every `.built` line ends `build=v0.1.0-5773-gf00ec7b543`; every console prints `vi95_deqp: build
  v0.1.0-5773-gf00ec7b543`. Lifetime 600 s (`fed until 600 s of uptime`) plus WDOG3's 60 s.

| label | sha256 of zephyr.bin (`.built`, equal to the staged file read back on the board) |
|---|---|
| T6S1R01 | 4ecd84c4e2f8a6380485e18ceefe5078a12e45b047b985117275d7f3d1f8e590 |
| T6S1R02 | 187eb539b82f9ae6edec43d8f421e6e71f46ed8f19098abf6cf3002b769c7ad2 |
| T6S1R03 | b0d689dd7d8b0dbb362304292172ab28e7014e6e65680983003e166741aefc37 |
| T6S1R04 | 714e1381d211e58fdbc9cc80389abaac77bf623d8965802d23fa09772f765a85 |
| T6S1R05 | 079a46ea22a0730fd7ba44e788c656d0b3366f6620a7f8f2c5a9eb5d749390a5 |
| T6S1R06 | f71917cc996d776b714d406226393b842e4c5a89b5f96ae1f466f1cb86401331 |
| T6S1R07 | f85eb0a6bd05d784624c1802edd993c383ebb60af2e45f534cb26ed1e535d16b |
| T6S1R08 | 0f6a8559496236b5e5021a80b739ce54e7b0ef23343ec22f9f2714c6a1109316 |
| T6S1R09 | 9dd30813d2017bc2e105d145e55c4c90210ca61e7a59a1842fc93440f151b2ad |
| T6S1R10 | fffa0005a048dfcbb38950033f8fd9155ce5b63caaf6f40a53465421412be6fc |
| T6S1R11 | 13ceea5624c9aa56e7c745d1788ea298205c425251681019e351b64bc6651d1d |
| T6S1R12 | db407b64b3ab0758824e0d25cab7dfe0a56e7f86e9d96561196ed8c13ac8c3b4 |

## The route, per row

Host environment: `BOARD_HOST` (ssh to the board's Linux) and the console bridge as an RFC 2217
URL (names only). One console capture ran through the whole session. Per row:

1. ssh: `cat > /var/yakogl/<LABEL>.bin.part`, `sync`, `mv` to `/var/yakogl/<LABEL>.bin`; after
   `echo 3 > /proc/sys/vm/drop_caches` its sha256 equal to the host's;
2. `fw_setenv yako_file /var/yakogl/<LABEL>.bin; fw_setenv yako_once 1`, a marker line
   `yakogl-row-start <LABEL>` written to the console UART, `systemctl reboot`;
3. U-Boot's `bootcmd` (`run yako_hook; bootflow scan -b`) runs the hook: `yakogl-netboot: once=1`,
   `saveenv` (clears `yako_once`), `ext4load mmc 0:2 0xd0000000 <file>`, `yakogl-netboot: go
   0xd0000000`, `dcache off; icache flush; go`;
4. the image ends with PSCI `SYSTEM_RESET`; the board boots its Linux by itself; ssh answers
   from a new `boot_id`; `yako_once` read empty; the staged file removed.

`bootcmd` and the boot partitions were not written. At the end of the session `yako_once` is
empty and `yako_file` is back to the value found at its start.

## Files

- `console/<LABEL>.log`: the row's console from U-Boot's `yakogl-netboot: once=1` to the last
  line before the next `U-Boot SPL` banner, cut from the session capture by the marker line; the
  host time stamps are dropped. `tools/cts/imx95-redact-check.py --fix` then `--check`: clean.
  Each has a `.license` sidecar.
- `rows.tsv`: `tools/cts/imx95-rows-tsv.py --out rows.tsv --lifetime-s 600 console`; `--check`
  passes with 12 rows.
- `results.tsv`, `chunks.tsv`, `refusals.tsv`, `refusals/`, `extra.tsv`, `meta.txt`:
  `tools/cts/imx95-uart-slice.py --commit f00ec7b5436257747cb36fd89fbe1746e541d597 --session S1a`.

## Per row

seconds = the uptime of the end line; `back` = seconds from the reboot until ssh answered from
the new boot. Counts from `results.tsv`.

| row | label | cases | Pass | Fail | NS | QW | Lost | verdict | end | seconds | back |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | T6S1R01 | 224 | 214 | 2 | 8 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 13 | 47 |
| 2 | T6S1R02 | 264 | 264 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 14 | 61 |
| 3 | T6S1R03 | 349 | 349 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 24 | 62 |
| 4 | T6S1R04 | 101 | 101 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 7 | 42 |
| 5 | T6S1R05 | 392 | 390 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 8 | 47 |
| 6 | T6S1R06 | 319 | 319 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 23 | 60 |
| 7 | T6S1R07 | 89 | 63 | 10 | 16 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 3 | 42 |
| 8 | T6S1R08 | 1 | 0 | 0 | 1 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 0 | 41 |
| 9 | T6S1R09 | 361 | 345 | 0 | 9 | 3 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 13 | 60 |
| 10 | T6S1R10 | 396 | 394 | 2 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 8 | 41 |
| 11 | T6S1R11 | 40 | 40 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 3 | 42 |
| 12 | T6S1R12 | 248 | 245 | 0 | 0 | 0 | 3 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 42 | 81 |

Per row, verbatim: the summary, the end line, the OSAL's and the library's counters.

```
T6S1R01: deqp: summary: 224 cases begun, 224 with a result, 0 without
T6S1R01: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R01: yakogl: draws refused 0
T6S1R01: yk-record: 594b0201 00000002 00000000 00000000
T6S1R01: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 12520 ms
T6S1R02: deqp: summary: 264 cases begun, 264 with a result, 0 without
T6S1R02: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R02: yakogl: draws refused 0
T6S1R02: yk-record: 594b0201 00000001 00000000 00000000
T6S1R02: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 13841 ms
T6S1R03: deqp: summary: 349 cases begun, 349 with a result, 0 without
T6S1R03: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R03: yakogl: draws refused 0
T6S1R03: yk-record: 594b0201 00000001 00000000 00000000
T6S1R03: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 24371 ms
T6S1R04: deqp: summary: 101 cases begun, 101 with a result, 0 without
T6S1R04: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R04: yakogl: draws refused 0
T6S1R04: yk-record: 594b0201 00000001 00000000 00000000
T6S1R04: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 6558 ms
T6S1R05: deqp: summary: 392 cases begun, 392 with a result, 0 without
T6S1R05: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R05: yakogl: draws refused 0
T6S1R05: yk-record: 594b0201 00000001 00000000 00000000
T6S1R05: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 7540 ms
T6S1R06: deqp: summary: 319 cases begun, 319 with a result, 0 without
T6S1R06: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R06: yakogl: draws refused 0
T6S1R06: yk-record: 594b0201 00000001 00000000 00000000
T6S1R06: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 23200 ms
T6S1R07: deqp: summary: 89 cases begun, 89 with a result, 0 without
T6S1R07: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R07: yakogl: draws refused 0
T6S1R07: yk-record: 594b0201 00000002 00000000 00000000
T6S1R07: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 2846 ms
T6S1R08: deqp: summary: 1 cases begun, 1 with a result, 0 without
T6S1R08: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R08: yakogl: draws refused 0
T6S1R08: yk-record: 594b0201 00000001 00000000 00000000
T6S1R08: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 363 ms
T6S1R09: deqp: summary: 361 cases begun, 361 with a result, 0 without
T6S1R09: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R09: yakogl: draws refused 0
T6S1R09: yk-record: 594b0201 00000001 00000000 00000000
T6S1R09: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 13063 ms
T6S1R10: deqp: summary: 396 cases begun, 396 with a result, 0 without
T6S1R10: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R10: yakogl: draws refused 0
T6S1R10: yk-record: 594b0201 00000002 00000000 00000000
T6S1R10: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 7808 ms
T6S1R11: deqp: summary: 40 cases begun, 40 with a result, 0 without
T6S1R11: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R11: yakogl: draws refused 0
T6S1R11: yk-record: 594b0201 00000001 00000000 00000000
T6S1R11: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 3098 ms
T6S1R12: deqp: summary: 248 cases begun, 248 with a result, 0 without
T6S1R12: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R12: yakogl: draws refused 0
T6S1R12: yk-record: 594b0201 00000001 00000000 00000000
T6S1R12: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 42472 ms
```

Session: 2778 cases in `results.tsv`: 2724 Pass, 14 Fail, 34 NotSupported, 3 QualityWarning, 3 Lost.

Lost cases: the board's `deqp: summary` line counts every case begun as having a result, but
the capture lacks some of their lines (the bytes are missing from the raw capture too):
- `dEQP-GLES2.functional.texture.filtering.cube.nearest_nearest_clamp_rgb888_npot` (not-run)
- `dEQP-GLES2.functional.texture.filtering.cube.nearest_nearest_clamp_rgba8888_npot` (not-run)
- `dEQP-GLES2.functional.texture.filtering.cube.nearest_nearest_clamp_rgba8888_pot` (not-run)

## Resets

Row status: 12 done. Each row is its own boot
(a PSCI reset at its end); a `boot_id` changed after every row. No other reset unless the table says so.

Raw records (the whole session console with host time, the run log) stay outside the tree.

## The three Lost cases of T6S1R12

The row's console says `deqp: summary: 248 cases begun, 248 with a result, 0 without`, but the
capture holds 245 result lines: the lines of three cases are missing from the session's raw
capture, so the loss happened before the host wrote the bytes (the board's UART output, the
bridge or the link), not in the slicer. T6S1R12 is the row with the most console output of the
session (about 6,300 lines, 371 KB in 47 s; most are `cube(draw)` lines). Every other row of the
tree has as many result lines as its summary.

T6S1R12 was run once more right after the tree (15:09 to 15:11, same image, same route) to see
whether the loss repeats: the three cases printed `deqp: Pass`, and that capture lacks the
result lines of nine other cases (summary again 248 of 248, 239 result lines). The loss repeats
on this row and moves from run to run. This slice keeps the first run; the rerun's capture stays
in the raw records.
