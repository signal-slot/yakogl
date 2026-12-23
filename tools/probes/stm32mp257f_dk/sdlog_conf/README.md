<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# sdlog_conf: the DK's SD console channel, one conf fragment

`sdlog.conf` turns on the STM32MP257F-DK's console-free result channel for
an A35 image: the printk RAM ring (`CONFIG_YAKOGL_RAMLOG*`) and its copy to
raw sectors of the boot microSD just before the PSCI reset
(`CONFIG_YAKOGL_STM32MP2_SDLOG*`). The design, the sector layout and the
guards are in `docs/notes/stm32mp257f-dk-sdlog.md`; the runner reads the
range back with `MP2_SDLOG=1 tools/board-stm32mp2.sh ...` (its header). No
board defconfig, sample conf or app conf sets these options; a build appends
this fragment.

The fragment's comments give the ring's address and size and why: the ring
lies outside the runner's load window `0xa0000000..0xb0000000` and outside
every reserved-memory node of the board's dts and of every DK overlay in the
tree (`find driver tools -name '*stm32mp257f_dk*.overlay'`), including the
gl_test, mp2_display and mp2_gpu_scanout frame buffer and the glmark2
carve-out and frame buffer. The fragment is for those images. Before adding
it to a new DK image, or after a reserved-memory node is added to a DK
overlay, check that the node does not cover the ring, and update the list in
`sdlog.conf`.

## Build lines

Run them from the west workspace (`$ZEPHYR_WS`, made from yakogl's
`west.yml`; `tools/cts/deps-env.sh --present` names it), with `<yakogl>` the
checkout's absolute path. The workspace's Zephyr reads conf fragments from
`EXTRA_CONF_FILE`, which takes an absolute path after the `--`.
`ZEPHYR_MODULES` is the output of `tools/cts/zephyr-modules.sh "$ZEPHYR_WS"`.

mp2_hello, the return trial (with the OP-TEE watchdog, as its gate row
builds it):

```sh
west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 -d build/mp2_hello_sdlog \
    <yakogl>/tools/probes/stm32mp257f_dk/mp2_hello -- \
    -DZEPHYR_MODULES="$ZEPHYR_MODULES" -DYAKOGL_DIR=<yakogl> -DYAKOGL_WERROR=ON \
    -DCONFIG_YAKOGL_STM32MP2_WDOG=y \
    -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf
```

gl_test on the DK (the line of `driver/samples/zephyr/gl_test/README.md`):

```sh
west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 -d build/gl_test_mp2_sdlog \
    <yakogl>/driver/samples/zephyr/gl_test -- \
    -DZEPHYR_MODULES="$ZEPHYR_MODULES" -DYAKOGL_WERROR=ON \
    -DCONFIG_GL_TEST_MP2_SET_HEAD=y \
    -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf
```

dEQP on the DK, stage 2 (stage 1 as in
`driver/samples/zephyr/deqp/README.md`, section "STM32MP257F-DK (A35)"):

```sh
west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 -d build/deqp_mp2_sdlog \
    <yakogl>/driver/samples/zephyr/deqp -- \
    -DZEPHYR_MODULES="$ZEPHYR_MODULES" -DYAKOGL_WERROR=ON \
    -DDEQP_SRC=$DEPS/deqp-stage1-stm32mp2/cts -DDEQP_BUILD=$DEPS/deqp-stage1-stm32mp2/build \
    -DCONFIG_DEQP_CASE='"dEQP-GLES2.functional.prerequisite.*"' \
    -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf
```

Each build's `zephyr/.config` then holds `CONFIG_YAKOGL_RAMLOG=y`,
`CONFIG_YAKOGL_STM32MP2_SDLOG=y` and the fragment's address and size; the
runner takes them from there. A `zephyr.bin` built with the fragment prints
`mp2: sdlog wrote <n> sectors at <s>` or `mp2: sdlog refused: <why>` right
before its reset.
