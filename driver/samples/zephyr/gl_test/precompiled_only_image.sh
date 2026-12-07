#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# precompiled_only_image.sh: the AM62P gl_test image without a compiler (the
# precompiled shaders of gl_test's ES 1.00 set its whole back end): it builds
# (tools/zephyr_image.sh), and neither the compiler nor the scratch region the
# OSAL lends it (zephyr_shaderc_scratch.c) is in it. The gate's row is in
# check.rows beside this script.
set -u
cd "$(dirname "$0")/../../../.." || exit 2
elf=build/zephyr-werror/am62p-precompiled-only/zephyr/zephyr.elf
tools/zephyr_image.sh verdin_am62p/am62p54/a53 gl_test am62p-precompiled-only \
  -DCONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y -DCONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n \
  -DCONFIG_YAKOGL_SHADERC_PRECOMPILED_ONLY=y '-DCONFIG_YAKOGL_PRECOMPILED_APPS="gl_test_es100"' || exit $?
syms=$(nm "$elf") || exit 1
grep -q 'shaderc11precompiled5alone15SHC_PRECOMPILED' <<<"$syms" || {
  echo "the image has no SHC_PRECOMPILED back end"
  exit 1
}
if grep -E 'yakogl_shaderc_scratch|shc_online_|7shaderc6online' <<<"$syms" | head -5 | grep .; then
  echo "^ the compiler or its scratch region is in the image without a compiler"
  exit 1
fi
