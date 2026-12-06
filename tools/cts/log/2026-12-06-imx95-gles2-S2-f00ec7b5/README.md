# Verdin iMX95 dEQP-GLES2, rows T6S2R01-T6S2R14 on Zephyr from f00ec7b5

Session S2 of the dEQP-GLES2 tree run of 2026-12-06 (issue #7): rows T6S2R01 to T6S2R14 of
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
| T6S2R01 | 1816d2cdc3dc7f908d1d170e1e3c5eda78964ff3d5fbe495257bb4bd7c5f010a |
| T6S2R02 | 3c8b26b7e4aa93c1518e35a491e1e3ff6bc6b57eda9ec3b62d45773c24498d3e |
| T6S2R03 | 45a644225a0d324e95e738142bf17a0f62381ee8abd0df6c155e010783055381 |
| T6S2R04 | baef7c9f21a0dc769674bee38be7cd762fce50fc2cde1e310feaa06c95ae67fe |
| T6S2R05 | 70b18d353f9c1d2712883e2cad3f18b0f734b2a4016cc454693f16a3416d3f6d |
| T6S2R06 | 48209d8ef02bc0b43699b792cfd8ddd2fd8c508f8452f3bad9aa16ced334753b |
| T6S2R07 | 6aa6675e8003726bf0c7fad29ccf86ea84805fee3b4ac8e5d0cbf2cd19a1c6f4 |
| T6S2R08 | 108f75cb655925874950951be5f35a1ebb847b59cf11fedfdb38b07ee71bd054 |
| T6S2R09 | 665b23410772408825e3d383094b98df03d45f8422c7db45971db937cfd44ccb |
| T6S2R10 | 27b0a8d54f35e2385734179f1d3bf76b5804169d784bf5383b83f1e7843562b0 |
| T6S2R11 | 4d5f266b35fc41415c2f267cbb3594c997268df873d4617f8ef2316a91ade0d3 |
| T6S2R12 | beb91faca4414c160a6a946ebeb7a13a0f16c3a7adc512ab6c9deeee5486cc7d |
| T6S2R13 | c299bb2ed46e4bc3b2db8b87734549883a72c49219af897e94482556e543c5ef |
| T6S2R14 | 3cdd44dd4bc2afc7d7a422fa3eab117ec0377b3544dde2f8d31b6e906cf275b5 |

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
  passes with 14 rows.
- `results.tsv`, `chunks.tsv`, `refusals.tsv`, `refusals/`, `extra.tsv`, `meta.txt`:
  `tools/cts/imx95-uart-slice.py --commit f00ec7b5436257747cb36fd89fbe1746e541d597 --session S2`.

## Per row

seconds = the uptime of the end line; `back` = seconds from the reboot until ssh answered from
the new boot. Counts from `results.tsv`.

| row | label | cases | Pass | Fail | NS | QW | Lost | verdict | end | seconds | back |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | T6S2R01 | 400 | 400 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 29 | 68 |
| 2 | T6S2R02 | 239 | 239 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 17 | 61 |
| 3 | T6S2R03 | 196 | 196 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 22 | 63 |
| 4 | T6S2R04 | 400 | 400 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 48 | 84 |
| 5 | T6S2R05 | 400 | 400 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 47 | 84 |
| 6 | T6S2R06 | 288 | 250 | 38 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 66 | 105 |
| 7 | T6S2R07 | 372 | 269 | 103 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 21 | 61 |
| 8 | T6S2R08 | 372 | 361 | 11 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 23 | 61 |
| 9 | T6S2R09 | 398 | 378 | 20 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 23 | 63 |
| 10 | T6S2R10 | 374 | 342 | 32 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 21 | 61 |
| 11 | T6S2R11 | 400 | 273 | 127 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 23 | 63 |
| 12 | T6S2R12 | 336 | 263 | 73 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 19 | 61 |
| 13 | T6S2R13 | 361 | 315 | 46 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 21 | 61 |
| 14 | T6S2R14 | 336 | 331 | 5 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 20 | 61 |

Per row, verbatim: the summary, the end line, the OSAL's and the library's counters.

```
T6S2R01: deqp: summary: 400 cases begun, 400 with a result, 0 without
T6S2R01: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R01: yakogl: draws refused 0
T6S2R01: yk-record: 594b0201 00000001 00000000 00000000
T6S2R01: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 29057 ms
T6S2R02: deqp: summary: 239 cases begun, 239 with a result, 0 without
T6S2R02: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R02: yakogl: draws refused 0
T6S2R02: yk-record: 594b0201 00000001 00000000 00000000
T6S2R02: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 16783 ms
T6S2R03: deqp: summary: 196 cases begun, 196 with a result, 0 without
T6S2R03: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R03: yakogl: draws refused 0
T6S2R03: yk-record: 594b0201 00000001 00000000 00000000
T6S2R03: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 21699 ms
T6S2R04: deqp: summary: 400 cases begun, 400 with a result, 0 without
T6S2R04: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R04: yakogl: draws refused 0
T6S2R04: yk-record: 594b0201 00000001 00000000 00000000
T6S2R04: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 48124 ms
T6S2R05: deqp: summary: 400 cases begun, 400 with a result, 0 without
T6S2R05: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R05: yakogl: draws refused 0
T6S2R05: yk-record: 594b0201 00000001 00000000 00000000
T6S2R05: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 47006 ms
T6S2R06: deqp: summary: 288 cases begun, 288 with a result, 0 without
T6S2R06: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R06: yakogl: draws refused 0
T6S2R06: yk-record: 594b0201 00000002 00000000 00000000
T6S2R06: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 66374 ms
T6S2R07: deqp: summary: 372 cases begun, 372 with a result, 0 without
T6S2R07: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R07: yakogl: draws refused 0
T6S2R07: yk-record: 594b0201 00000002 00000000 00000000
T6S2R07: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 21267 ms
T6S2R08: deqp: summary: 372 cases begun, 372 with a result, 0 without
T6S2R08: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R08: yakogl: draws refused 0
T6S2R08: yk-record: 594b0201 00000002 00000000 00000000
T6S2R08: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 23124 ms
T6S2R09: deqp: summary: 398 cases begun, 398 with a result, 0 without
T6S2R09: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R09: yakogl: draws refused 0
T6S2R09: yk-record: 594b0201 00000002 00000000 00000000
T6S2R09: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 22758 ms
T6S2R10: deqp: summary: 374 cases begun, 374 with a result, 0 without
T6S2R10: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R10: yakogl: draws refused 0
T6S2R10: yk-record: 594b0201 00000002 00000000 00000000
T6S2R10: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 21405 ms
T6S2R11: deqp: summary: 400 cases begun, 400 with a result, 0 without
T6S2R11: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R11: yakogl: draws refused 0
T6S2R11: yk-record: 594b0201 00000002 00000000 00000000
T6S2R11: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 22526 ms
T6S2R12: deqp: summary: 336 cases begun, 336 with a result, 0 without
T6S2R12: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R12: yakogl: draws refused 0
T6S2R12: yk-record: 594b0201 00000002 00000000 00000000
T6S2R12: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 19114 ms
T6S2R13: deqp: summary: 361 cases begun, 361 with a result, 0 without
T6S2R13: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R13: yakogl: draws refused 0
T6S2R13: yk-record: 594b0201 00000002 00000000 00000000
T6S2R13: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 20552 ms
T6S2R14: deqp: summary: 336 cases begun, 336 with a result, 0 without
T6S2R14: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R14: yakogl: draws refused 0
T6S2R14: yk-record: 594b0201 00000002 00000000 00000000
T6S2R14: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 19527 ms
```

Session: 4872 cases in `results.tsv`: 4417 Pass, 455 Fail.

## Resets

Row status: 14 done. Each row is its own boot
(a PSCI reset at its end); a `boot_id` changed after every row. No other reset unless the table says so.

Raw records (the whole session console with host time, the run log) stay outside the tree.
