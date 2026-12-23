<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# sdlog_conf: the DK's SD console channel, build fragment

`sdlog.conf` turns on `CONFIG_YAKOGL_RAMLOG*` (the printk RAM ring) and
`CONFIG_YAKOGL_STM32MP2_SDLOG*` (the copy of the ring to raw sectors of the
boot card before the PSCI reset), with a ring sized for one dEQP shard. The
reasons for each value are in the fragment's comments. The runner reads
`CONFIG_YAKOGL_RAMLOG_SIZE` bytes from sector
`CONFIG_YAKOGL_STM32MP2_SDLOG_SECTOR` back over ssh and decodes them with
`../ramlog/ramlog_decode.py`.

The build flag is `-DEXTRA_CONF_FILE=<absolute path>`, after the `--`. From
the top of a west workspace made from yakogl's `west.yml`, with `YAKOGL` the
checkout's path and `ZEPHYR_MODULES` as in `driver/samples/zephyr/deqp/README.md`:

```sh
SDLOG=$YAKOGL/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf

# mp2_hello
west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 -d build/mp2_hello \
    $YAKOGL/tools/probes/stm32mp257f_dk/mp2_hello -- \
    -DZEPHYR_MODULES="$ZEPHYR_MODULES" -DYAKOGL_DIR=$YAKOGL -DYAKOGL_WERROR=ON \
    -DEXTRA_CONF_FILE=$SDLOG

# gl_test (driver/samples/zephyr/gl_test/README.md)
west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 -d build/gl_test_mp2 \
    $YAKOGL/driver/samples/zephyr/gl_test -- -DYAKOGL_WERROR=ON \
    -DEXTRA_CONF_FILE=$SDLOG

# the dEQP DK image (driver/samples/zephyr/deqp/README.md, stage 1 done first)
west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 -d build/deqp_mp2 \
    $YAKOGL/driver/samples/zephyr/deqp -- \
    -DZEPHYR_MODULES="$ZEPHYR_MODULES" -DYAKOGL_WERROR=ON \
    -DDEQP_SRC=$DEPS/deqp-stage1-stm32mp2/cts \
    -DDEQP_BUILD=$DEPS/deqp-stage1-stm32mp2/build \
    -DCONFIG_DEQP_CASE='"dEQP-GLES2.functional.prerequisite.*"' \
    -DEXTRA_CONF_FILE=$SDLOG
```

A build's `zephyr/.config` then holds `CONFIG_YAKOGL_RAMLOG_ADDR=0xb0100000`,
`CONFIG_YAKOGL_RAMLOG_SIZE=0x80000` and `CONFIG_YAKOGL_STM32MP2_SDLOG=y`.
Do not combine it with `../ramlog_conf/ramlog.conf`: both set the ring.
