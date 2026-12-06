# Verdin iMX95 dEQP-GLES2, rows T6S2R01-T6S2R14 on Zephyr from 25eb7f04, shader NIR switch on

Session S2 of the dEQP-GLES2 tree run of 2026-12-06 with `CONFIG_YAKOGL_MALI_SHADER_NIR=y` (issue #25324): rows T6S2R01 to T6S2R14 of
`tools/cts/mali-gles2-tree.txt` (the NanoPC-T6's `# image` rows, unchanged), one Zephyr image per
row, on the Toradex Verdin iMX95 (Mali-G310) on its Mallow carrier, each started by U-Boot's
one-shot hook from the eMMC. Times are host time (JST).

## What ran, against what

- Commit `25eb7f04` (`25eb7f044c712bfd38b5476c90639930e7b54b17`, branch `issue/25324`: main with the shader NIR line on top), built from a checkout of it:
  stage 1 `tools/cts/cts-build-zephyr.sh` with `BOARD=verdin_imx95/mimx9596/a55` (VK-GL-CTS 93bca018,
  the recipe of `tools/cts/deps.toml` `DEQP_WORK`), the firmware header from `driver/tools/mkmalifw.sh`
  (`MALI_CSFFW`, not committed), stage 2 `tools/cts/imx95-deqp-images.sh tools/cts/mali-gles2-tree.txt <img-dir>`
  with `-DCONFIG_YAKOGL_MALI_SHADER_NIR=y` added to each image's cmake line (no change to the tree or the table);
  every image's `zephyr/.config` has `CONFIG_YAKOGL_MALI_SHADER_NIR=y`.
- Every `.built` line ends `build=v0.1.0-6172-g25eb7f044c`; every console prints `vi95_deqp: build
  v0.1.0-6172-g25eb7f044c`. Lifetime 600 s (`fed until 600 s of uptime`) plus WDOG3's 60 s.

| label | sha256 of zephyr.bin (`.built`, equal to the staged file read back on the board) |
|---|---|
| T6S2R01 | 60c5c10c5a5ef4d148214c1185cf63ce761014643c5865bf56fb757d221e325e |
| T6S2R02 | 5448b15f676133d85dcb4cf059fcb7669ad4a48fbf787af1e9abb05a74a5102b |
| T6S2R03 | c31e5536f71394d04ffd507d077bd42b6f41418110b3a7b7bc8c9d6a9333ada8 |
| T6S2R04 | 678e2c413d58c0203ba27f0baff0cb1ef801ba326e18e784ce8e69d4a74a1621 |
| T6S2R05 | 8f42051f67b9936536e08b7b9bca6251faed967bb233989e3846925a658ee0f4 |
| T6S2R06 | 961e17c89089e0c6364ce7075f8aa795c2ad647774020d99c3430a07df1350fa |
| T6S2R07 | c98b13da4a293f3d83f9661adceae94c9048b96f8317b15e860ea67bf3863dda |
| T6S2R08 | 082d5cf547a4b1ca6fcc1b8133ce946aae32c2d2c64d1d0d2571b411811069ff |
| T6S2R09 | 5f044054d1acb104acd858262a043d9ea519f2f411d2f176b9aa05db41b092c6 |
| T6S2R10 | 1a8283f03b1eecfc6665cdf900a074ccd0eeb1e867ba431ca4f1dc51b3cb5627 |
| T6S2R11 | 20387fa184320f54047a124b8dde1c03122024ab29c43aa5816afb26caa1c5fb |
| T6S2R12 | b43ddc1daa7ed8dc05c4c6a29d2ba7cc4348edb4effc4e112826b0bc9e70d465 |
| T6S2R13 | a546949fcae1e6308ca5a7d3d6012ca602e152119ad7c02d4ca268be1627e410 |
| T6S2R14 | 92b35af4e56fe565b0eea4f060dc9ac3ed077f1c5d45c1f69d26d4a47131b77e |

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
  `tools/cts/imx95-uart-slice.py --commit 25eb7f044c712bfd38b5476c90639930e7b54b17 --session S2`.

## Per row

seconds = the uptime of the end line; `back` = seconds from the reboot until ssh answered from
the new boot. Counts from `results.tsv`.

| row | label | cases | Pass | Fail | NS | QW | Lost | verdict | end | seconds | back |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | T6S2R01 | 400 | 400 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 46 | 83 |
| 2 | T6S2R02 | 239 | 239 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 27 | 63 |
| 3 | T6S2R03 | 196 | 196 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 30 | 68 |
| 4 | T6S2R04 | 400 | 400 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 65 | 105 |
| 5 | T6S2R05 | 400 | 400 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 64 | 101 |
| 6 | T6S2R06 | 288 | 273 | 15 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 85 | 125 |
| 7 | T6S2R07 | 372 | 280 | 92 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 35 | 81 |
| 8 | T6S2R08 | 372 | 372 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 38 | 81 |
| 9 | T6S2R09 | 398 | 397 | 1 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 45 | 83 |
| 10 | T6S2R10 | 374 | 373 | 1 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 42 | 81 |
| 11 | T6S2R11 | 400 | 337 | 63 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 34 | 68 |
| 12 | T6S2R12 | 336 | 284 | 52 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 31 | 68 |
| 13 | T6S2R13 | 361 | 354 | 7 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 40 | 81 |
| 14 | T6S2R14 | 336 | 336 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 37 | 80 |

Per row, verbatim: the summary, the end line, the OSAL's and the library's counters.

```
T6S2R01: deqp: summary: 400 cases begun, 400 with a result, 0 without
T6S2R01: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R01: yakogl: draws refused 0
T6S2R01: yk-record: 594b0201 00000001 00000000 00000000
T6S2R01: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 46149 ms
T6S2R02: deqp: summary: 239 cases begun, 239 with a result, 0 without
T6S2R02: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R02: yakogl: draws refused 0
T6S2R02: yk-record: 594b0201 00000001 00000000 00000000
T6S2R02: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 26994 ms
T6S2R03: deqp: summary: 196 cases begun, 196 with a result, 0 without
T6S2R03: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R03: yakogl: draws refused 0
T6S2R03: yk-record: 594b0201 00000001 00000000 00000000
T6S2R03: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 30104 ms
T6S2R04: deqp: summary: 400 cases begun, 400 with a result, 0 without
T6S2R04: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R04: yakogl: draws refused 0
T6S2R04: yk-record: 594b0201 00000001 00000000 00000000
T6S2R04: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 65203 ms
T6S2R05: deqp: summary: 400 cases begun, 400 with a result, 0 without
T6S2R05: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R05: yakogl: draws refused 0
T6S2R05: yk-record: 594b0201 00000001 00000000 00000000
T6S2R05: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 64203 ms
T6S2R06: deqp: summary: 288 cases begun, 288 with a result, 0 without
T6S2R06: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R06: yakogl: draws refused 0
T6S2R06: yk-record: 594b0201 00000002 00000000 00000000
T6S2R06: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 85485 ms
T6S2R07: deqp: summary: 372 cases begun, 372 with a result, 0 without
T6S2R07: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R07: yakogl: draws refused 0
T6S2R07: yk-record: 594b0201 00000002 00000000 00000000
T6S2R07: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 35204 ms
T6S2R08: deqp: summary: 372 cases begun, 372 with a result, 0 without
T6S2R08: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R08: yakogl: draws refused 0
T6S2R08: yk-record: 594b0201 00000001 00000000 00000000
T6S2R08: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 37951 ms
T6S2R09: deqp: summary: 398 cases begun, 398 with a result, 0 without
T6S2R09: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R09: yakogl: draws refused 0
T6S2R09: yk-record: 594b0201 00000002 00000000 00000000
T6S2R09: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 44596 ms
T6S2R10: deqp: summary: 374 cases begun, 374 with a result, 0 without
T6S2R10: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R10: yakogl: draws refused 0
T6S2R10: yk-record: 594b0201 00000002 00000000 00000000
T6S2R10: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 41701 ms
T6S2R11: deqp: summary: 400 cases begun, 400 with a result, 0 without
T6S2R11: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R11: yakogl: draws refused 0
T6S2R11: yk-record: 594b0201 00000002 00000000 00000000
T6S2R11: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 33554 ms
T6S2R12: deqp: summary: 336 cases begun, 336 with a result, 0 without
T6S2R12: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R12: yakogl: draws refused 0
T6S2R12: yk-record: 594b0201 00000002 00000000 00000000
T6S2R12: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 31399 ms
T6S2R13: deqp: summary: 361 cases begun, 361 with a result, 0 without
T6S2R13: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R13: yakogl: draws refused 0
T6S2R13: yk-record: 594b0201 00000002 00000000 00000000
T6S2R13: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 39998 ms
T6S2R14: deqp: summary: 336 cases begun, 336 with a result, 0 without
T6S2R14: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S2R14: yakogl: draws refused 0
T6S2R14: yk-record: 594b0201 00000001 00000000 00000000
T6S2R14: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 37266 ms
```

Session: 4872 cases in `results.tsv`: 4641 Pass, 231 Fail.

## Resets

Row status: 14 done. Each row is its own boot
(a PSCI reset at its end); a `boot_id` changed after every row. No other reset unless the table says so.

Raw records (the whole session console with host time, the run log) stay outside the tree.
