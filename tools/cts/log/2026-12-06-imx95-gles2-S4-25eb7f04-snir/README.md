# Verdin iMX95 dEQP-GLES2, rows T6S4R01-T6S4R08 on Zephyr from 25eb7f04, shader NIR switch on

Session S4 of the dEQP-GLES2 tree run of 2026-12-06 with `CONFIG_YAKOGL_MALI_SHADER_NIR=y` (issue #25324): rows T6S4R01 to T6S4R08 of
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
| T6S4R01 | 866ab58b28c2aa3a8ad857d75bd337aa92f8c6181d3714f10c401f2c66b7b9d5 |
| T6S4R02 | 6989fb8ada34ea7951748adcf059327f92d27598e51504ffdd2decc382b51393 |
| T6S4R03 | ed5bb64ada5a8b6a94330016f620fc30f7a627a679868a6efb14dfe761862130 |
| T6S4R04 | 7e3cf4976364505517e4fecf2c4c0a14d9d4bd7012e3163dbbc77fdac76c32b4 |
| T6S4R05 | b13d6b30695bdb1981c99252c8451dba89de939f9e4058436eca0020ca7462d0 |
| T6S4R06 | bc54bdd2c8cce685b156046237eb0605e587f9ee85f37e179fa59254341a744b |
| T6S4R07 | 4f241875c5fbbf1146346fb6de86751d21e96f16c628c27c608e59db49ad826a |
| T6S4R08 | 1b71ed28b700ee724a926102431392607ea045ace226a3a727f7cc77b6191948 |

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
  passes with 8 rows.
- `results.tsv`, `chunks.tsv`, `refusals.tsv`, `refusals/`, `extra.tsv`, `meta.txt`:
  `tools/cts/imx95-uart-slice.py --commit 25eb7f044c712bfd38b5476c90639930e7b54b17 --session S4`.

## Per row

seconds = the uptime of the end line; `back` = seconds from the reboot until ssh answered from
the new boot. Counts from `results.tsv`.

| row | label | cases | Pass | Fail | NS | QW | Lost | verdict | end | seconds | back |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | T6S4R01 | 395 | 381 | 14 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 29 | 68 |
| 2 | T6S4R02 | 367 | 335 | 30 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 23 | 62 |
| 3 | T6S4R03 | 380 | 360 | 18 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 30 | 68 |
| 4 | T6S4R04 | 307 | 268 | 24 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 19 | 61 |
| 5 | T6S4R05 | 480 | 361 | 26 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 17 | 60 |
| 6 | T6S4R06 | 404 | 373 | 10 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 21 | 61 |
| 7 | T6S4R07 | 366 | 343 | 10 | 3 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 22 | 60 |
| 8 | T6S4R08 | 122 | 67 | 35 | 17 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 8 | 48 |

Per row, verbatim: the summary, the end line, the OSAL's and the library's counters.

```
T6S4R01: deqp: summary: 395 cases begun, 395 with a result, 0 without
T6S4R01: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S4R01: yakogl: draws refused 0
T6S4R01: yk-record: 594b0201 00000002 00000000 00000000
T6S4R01: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 29089 ms
T6S4R02: deqp: summary: 367 cases begun, 367 with a result, 0 without
T6S4R02: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S4R02: yakogl: draws refused 0
T6S4R02: yk-record: 594b0201 00000002 00000000 00000000
T6S4R02: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 23328 ms
T6S4R03: deqp: summary: 380 cases begun, 380 with a result, 0 without
T6S4R03: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S4R03: yakogl: draws refused 0
T6S4R03: yk-record: 594b0201 00000002 00000000 00000000
T6S4R03: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 29927 ms
T6S4R04: deqp: summary: 307 cases begun, 307 with a result, 0 without
T6S4R04: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S4R04: yakogl: draws refused 0
T6S4R04: yk-record: 594b0201 00000002 00000000 00000000
T6S4R04: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 19449 ms
T6S4R05: deqp: summary: 480 cases begun, 480 with a result, 0 without
T6S4R05: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S4R05: yakogl: draws refused 0
T6S4R05: yk-record: 594b0201 00000002 00000000 00000000
T6S4R05: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 16701 ms
T6S4R06: deqp: summary: 404 cases begun, 404 with a result, 0 without
T6S4R06: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S4R06: yakogl: draws refused 0
T6S4R06: yk-record: 594b0201 00000002 00000000 00000000
T6S4R06: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 20694 ms
T6S4R07: deqp: summary: 366 cases begun, 366 with a result, 0 without
T6S4R07: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S4R07: yakogl: draws refused 0
T6S4R07: yk-record: 594b0201 00000002 00000000 00000000
T6S4R07: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 22218 ms
T6S4R08: deqp: summary: 122 cases begun, 122 with a result, 0 without
T6S4R08: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S4R08: yakogl: draws refused 0
T6S4R08: yk-record: 594b0201 00000002 00000000 00000000
T6S4R08: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 8331 ms
```

Session: 2675 cases in `results.tsv`: 2488 Pass, 167 Fail, 20 NotSupported.

## Resets

Row status: 8 done. Each row is its own boot
(a PSCI reset at its end); a `boot_id` changed after every row. No other reset unless the table says so.

Raw records (the whole session console with host time, the run log) stay outside the tree.
