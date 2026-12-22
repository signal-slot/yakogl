<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# sdlog_conf: the DK's SD console channel

`sdlog.conf` is one Kconfig fragment (plan #548, issue #1281). It turns on the
printk RAM ring (`CONFIG_YAKOGL_RAMLOG*`) and the copy of that ring to raw
sectors of the boot microSD (`CONFIG_YAKOGL_STM32MP2_SDLOG*`) just before the
image's PSCI reset. The DK's warm reset does not keep DDR, so the sectors are
the channel; the host reads them back over ssh
(`MP2_SDLOG=1 tools/board-stm32mp2.sh ...`) and decodes them with
`tools/probes/stm32mp257f_dk/ramlog/ramlog_decode.py`, the same format as
`ramlog_conf/`. The success line at the end of the decoded text is
`mp2: sdlog wrote <n> sectors at <s>`.

What the fragment sets: ring at `0xb0100000` (above the image's load window
`0xa0000000..0xb0000000`, outside the board dts's only reserved-memory range,
gpu-reserved at `0xfa800000`), size `0x100000` (1 MiB, 2048 sectors; the
longest dEQP shard console of the mp2 gles2 sweep is about 308 KB), and the
sector default 10485760 (2048-aligned, in the card's unpartitioned range;
the image refuses a range that meets a GPT partition or the backup GPT).

The flag is `-DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf`
after the `--`, absolute path. Do not also pass `ramlog_conf/ramlog.conf`
(it sets the same options with a 64 KiB size).

`$ZEPHYR_MODULES` is `tools/cts/zephyr-modules.sh <workspace>`; the workspace
and SDK are as in `driver/samples/zephyr/deqp/README.md`.

mp2_hello:

```sh
west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 tools/probes/stm32mp257f_dk/mp2_hello -- \
    -DZEPHYR_MODULES="$ZEPHYR_MODULES" -DYAKOGL_DIR=<yakogl> -DYAKOGL_WERROR=ON \
    -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf
```

gl_test (from the top of a west workspace, the sample README's line plus the flag):

```sh
west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 -d build/gl_test_mp2 \
    yakogl/driver/samples/zephyr/gl_test -- -DYAKOGL_WERROR=ON \
    -DCONFIG_GL_TEST_MP2_SET_HEAD=y \
    -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf
```

dEQP (stage 1 as in `driver/samples/zephyr/deqp/README.md`, "STM32MP257F-DK"):

```sh
west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/deqp -- \
    -DZEPHYR_MODULES="$ZEPHYR_MODULES" -DYAKOGL_WERROR=ON -DYAKOGL_DIR=<yakogl> \
    -DDEQP_SRC=$DEPS/deqp-stage1-stm32mp2/cts -DDEQP_BUILD=$DEPS/deqp-stage1-stm32mp2/build \
    -DCONFIG_DEQP_CASE='"dEQP-GLES2.functional.prerequisite.*"' \
    -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf
```

Memory. `ramlog.c` maps the whole ring into the kernel VM. The dEQP image
has `CONFIG_KERNEL_VM_SIZE=0x20000000` and 256 translation tables, which
hold it. mp2_hello and gl_test keep the Zephyr default (8 MiB VM, 8 tables);
the build links but whether the 1 MiB ring maps at boot is only known on the
board (sdlog-trial). If it does not, raise `CONFIG_KERNEL_VM_SIZE` and
`CONFIG_MAX_XLAT_TABLES` on that build's command line.
