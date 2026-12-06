# Verdin iMX95 dEQP-GLES2, rows T6S1R13-T6S1R24 on Zephyr from 25eb7f04, shader NIR switch on

Session S1b of the dEQP-GLES2 tree run of 2026-12-06 with `CONFIG_YAKOGL_MALI_SHADER_NIR=y` (issue #25324): rows T6S1R13 to T6S1R24 of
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
| T6S1R13 | 4e2f6056deeeb666a10e5e3fb39e5cb33f6ae3fab48925c5a1558cfbd1482a18 |
| T6S1R14 | 1c38fa67e29bfa3c603eef2e915f685e13c2251d0ee978470d37849c1d92fc80 |
| T6S1R15 | 82c11e199cde38d9b944104e455487ce8b4274b583be29a3704f524fd9e6c69b |
| T6S1R16 | c44c87de8e504d2f4d2489d79cd1fafb12c7cf48d2264ebacb3936ae916d3e3a |
| T6S1R17 | aaf80af6284b7a49ea251cadd83ba1db98b7a8252f05da1442e17356aa2e4886 |
| T6S1R18 | a78d608936a122b4adfece5f6fa6f3875b91711acbf103b14d9fb5803c3684a6 |
| T6S1R19 | e3e22d276c6e2d98c7ab1f86091b6ee7226013a1d7af04353fed1233027a31b2 |
| T6S1R20 | eca17f0767527093b1456dc8e81359eabfb1c057608266de23212c548b506cde |
| T6S1R21 | b3ccb3d25918b14403a6a2025331931a522012eea98684dde89b7fc541f06383 |
| T6S1R22 | 7689614ac2e94b82f205599c93d22292c8900979b7c450a6c515c9d9404f6189 |
| T6S1R23 | 6920fa7bf3438f5939fa7f5bda83cca5bb589afdb6b22a7f65bb436587d1a90b |
| T6S1R24 | f3cbe74a03b34eac0df8fe96260af010ef2530341a0c23105acc654af85ef8a9 |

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
  `tools/cts/imx95-uart-slice.py --commit 25eb7f044c712bfd38b5476c90639930e7b54b17 --session S1b`.

## Per row

seconds = the uptime of the end line; `back` = seconds from the reboot until ssh answered from
the new boot. Counts from `results.tsv`.

| row | label | cases | Pass | Fail | NS | QW | Lost | verdict | end | seconds | back |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | T6S1R13 | 36 | 36 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 3 | 40 |
| 2 | T6S1R14 | 112 | 108 | 4 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 17 | 61 |
| 3 | T6S1R15 | 80 | 74 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 15 | 60 |
| 4 | T6S1R16 | 192 | 192 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 39 | 80 |
| 5 | T6S1R17 | 90 | 90 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 28 | 68 |
| 6 | T6S1R18 | 58 | 15 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 4 | 41 |
| 7 | T6S1R19 | 343 | 244 | 99 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 26 | 62 |
| 8 | T6S1R20 | 336 | 272 | 64 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 28 | 68 |
| 9 | T6S1R21 | 294 | 246 | 48 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 21 | 60 |
| 10 | T6S1R22 | 294 | 247 | 47 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 23 | 62 |
| 11 | T6S1R23 | 203 | 203 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 43 | 81 |
| 12 | T6S1R24 | 374 | 374 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 46 | 83 |

Per row, verbatim: the summary, the end line, the OSAL's and the library's counters.

```
T6S1R13: deqp: summary: 36 cases begun, 36 with a result, 0 without
T6S1R13: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R13: yakogl: draws refused 0
T6S1R13: yk-record: 594b0201 00000001 00000000 00000000
T6S1R13: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 3097 ms
T6S1R14: deqp: summary: 112 cases begun, 112 with a result, 0 without
T6S1R14: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R14: yakogl: draws refused 0
T6S1R14: yk-record: 594b0201 00000002 00000000 00000000
T6S1R14: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 16655 ms
T6S1R15: deqp: summary: 80 cases begun, 80 with a result, 0 without
T6S1R15: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R15: yakogl: draws refused 0
T6S1R15: yk-record: 594b0201 00000001 00000000 00000000
T6S1R15: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 15042 ms
T6S1R16: deqp: summary: 192 cases begun, 192 with a result, 0 without
T6S1R16: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R16: yakogl: draws refused 0
T6S1R16: yk-record: 594b0201 00000001 00000000 00000000
T6S1R16: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 38645 ms
T6S1R17: deqp: summary: 90 cases begun, 90 with a result, 0 without
T6S1R17: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R17: yakogl: draws refused 0
T6S1R17: yk-record: 594b0201 00000001 00000000 00000000
T6S1R17: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 28338 ms
T6S1R18: deqp: summary: 58 cases begun, 58 with a result, 0 without
T6S1R18: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R18: yakogl: draws refused 0
T6S1R18: yk-record: 594b0201 00000001 00000000 00000000
T6S1R18: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 4439 ms
T6S1R19: deqp: summary: 343 cases begun, 343 with a result, 0 without
T6S1R19: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R19: yakogl: draws refused 0
T6S1R19: yk-record: 594b0201 00000002 00000000 00000000
T6S1R19: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 25932 ms
T6S1R20: deqp: summary: 336 cases begun, 336 with a result, 0 without
T6S1R20: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R20: yakogl: draws refused 0
T6S1R20: yk-record: 594b0201 00000002 00000000 00000000
T6S1R20: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 28117 ms
T6S1R21: deqp: summary: 294 cases begun, 294 with a result, 0 without
T6S1R21: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R21: yakogl: draws refused 0
T6S1R21: yk-record: 594b0201 00000002 00000000 00000000
T6S1R21: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 20749 ms
T6S1R22: deqp: summary: 294 cases begun, 294 with a result, 0 without
T6S1R22: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R22: yakogl: draws refused 0
T6S1R22: yk-record: 594b0201 00000002 00000000 00000000
T6S1R22: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 23181 ms
T6S1R23: deqp: summary: 203 cases begun, 203 with a result, 0 without
T6S1R23: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R23: yakogl: draws refused 0
T6S1R23: yk-record: 594b0201 00000001 00000000 00000000
T6S1R23: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 42818 ms
T6S1R24: deqp: summary: 374 cases begun, 374 with a result, 0 without
T6S1R24: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R24: yakogl: draws refused 0
T6S1R24: yk-record: 594b0201 00000001 00000000 00000000
T6S1R24: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 46011 ms
```

Session: 2363 cases in `results.tsv`: 2101 Pass, 262 Fail.

## Resets

Row status: 12 done. Each row is its own boot
(a PSCI reset at its end); a `boot_id` changed after every row. No other reset unless the table says so.

Raw records (the whole session console with host time, the run log) stay outside the tree.
