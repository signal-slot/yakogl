#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
#
# osal42_mock: the V3D 4.2 OSAL (src/osal/zephyr_v3d.c, the Raspberry Pi 4's),
# unmodified, with the driver's hardware steps (driver/src/v3d/v3d_hw.c), built
# for the host against a register model that raises the V3D's interrupt by
# calling the OSAL's own handler (tools/v3d/osal42_mock.c). The V3D 7.1 OSAL's
# is tools/v3d/check71.d/osal71_mock.sh. tests/v3d_self_start.rs walks the
# state machine of v3d_self_start.h; this runs the C file around it.
#
# Scenarios, each with CONFIG_YAKOGL_V3D_SELF_START off and on:
#   1. one job: submit, wait, the fence's result;
#   2. a second job parked behind the first starts after it, once, in order
#      (with the option on also with no OSAL call in between);
#   3. TFU jobs queued between two renders run between them;
#   4. memory freed while a job runs goes back only after that job's end, and a
#      free into a full queue of them waits for it;
#   5. the binner out of memory: fed from the pool, and the pool run dry;
#   6. a job that faults and one that hangs, in the bin and in the render: the
#      GPU reset, the job's error, the next job runs;
#   7. a render's end before, after and at every point inside each of submit,
#      wait, completed, alloc, free and the TFU calls.
# 1 to 6 run again with the OSAL's 32-bit job numbers wrapping among their jobs
# (issue #29208); osal42_start.c, written here, sets where they start.
#
# usage: tools/v3d/osal42_mock.sh [off|on|both] [--osal-dir DIR]
#   off, on, both  CONFIG_YAKOGL_V3D_SELF_START (both without the argument)
#   --osal-dir DIR a scratch copy of src/osal to build instead, to see that a
#                  broken OSAL fails
#
# Run from the repository root. The two settings run side by side. Builds into
# build/v3d-check/osal42_mock/, or into DIR/osal42_mock.build/ for a scratch
# copy. Exit 0 when every scenario passes.
#
# gate-row: row: run     v3d osal42_mock (the Pi 4 OSAL's submit, wait and interrupt on a model GPU)
# gate-row: run: tools/v3d/osal42_mock.sh
# gate-row: rowkey: key_host_cc_row tools/v3d/osal42_mock.sh tools/v3d/osal42_mock.c src/osal include
# gate-row:   src/v3d/v3d_kick.h driver/src/v3d third_party/mesa-26.2.1/include
# gate-row:   third_party/mesa-26.2.1/src/broadcom/cle third_party/mesa-26.2.1/src/util
# gate-row: weight: 2
set -u

name=osal42_mock
out=build/v3d-check/$name
cc=${CC:-cc}
osal=src/osal
modes="off on"

while [ $# -gt 0 ]; do
  case $1 in
    off | on) modes=$1 ;;
    both) modes="off on" ;;
    --osal-dir)
      [ $# -ge 2 ] || { echo "$name: --osal-dir needs a directory"; exit 2; }
      osal=${2%/}
      out=$osal/$name.build
      shift
      ;;
    *)
      echo "usage: tools/v3d/$name.sh [off|on|both] [--osal-dir DIR]"
      exit 2
      ;;
  esac
  shift
done

for f in "$osal/zephyr_v3d.c" tools/v3d/$name.c driver/src/v3d/v3d_hw.c; do
  [ -f "$f" ] || { echo "$name: $f missing (run from the repository root)"; exit 1; }
done

rm -rf "$out"
shim=$out/shim/zephyr
mkdir -p "$shim/sys" "$shim/logging" "$shim/kernel/internal" "$shim/dt-bindings/interrupt-controller" || exit 1

# ---- the Zephyr stand-ins: time, locks, registers and memory are the model's
cat >"$shim/kernel.h" <<'EOF'
/* osal42_mock's Zephyr stand-ins (written by tools/v3d/osal42_mock.sh) */
#ifndef OSAL42_SHIM_KERNEL_H
#define OSAL42_SHIM_KERNEL_H
#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#define BUILD_ASSERT(c, msg) _Static_assert(c, msg)
#define __aligned(x) __attribute__((aligned(x)))
#define __noinit
#define __weak __attribute__((weak))
#define ARG_UNUSED(x) (void)(x)
#define MIN(a, b) ((a) < (b) ? (a) : (b))
#define MAX(a, b) ((a) > (b) ? (a) : (b))
#define ROUND_UP(x, a) ((((x) + ((a) - 1)) / (a)) * (a))
#define ROUND_DOWN(x, a) (((x) / (a)) * (a))
#define DIV_ROUND_UP(n, d) (((n) + (d) - 1) / (d))
/* 1 for a symbol defined as 1, else 0 (Zephyr's sys/util_macro.h) */
#define IS_ENABLED(c) SHIM_ENABLED1(c)
#define SHIM_ENABLED1(c) SHIM_ENABLED2(SHIM_ONE_##c)
#define SHIM_ONE_1 0,
#define SHIM_ENABLED2(one_or_junk) SHIM_ENABLED3(one_or_junk 1, 0)
#define SHIM_ENABLED3(ignored, val, ...) val
/* a cycle is a microsecond */
void mock_busy_wait(uint32_t us);
uint32_t mock_cycles(void);
#define k_busy_wait(us) mock_busy_wait(us)
#define k_cycle_get_32() mock_cycles()
#define k_cyc_to_us_floor32(c) ((uint32_t)(c))
#define k_us_to_cyc_ceil32(us) ((uint32_t)(us))
#define k_uptime_get_32() (mock_cycles() / 1000u)
struct k_spinlock {
	bool held;
};
typedef struct {
	unsigned int key;
} k_spinlock_key_t;
k_spinlock_key_t mock_spin_lock(struct k_spinlock *l);
void mock_spin_unlock(struct k_spinlock *l, k_spinlock_key_t key);
#define k_spin_lock(l) mock_spin_lock(l)
#define k_spin_unlock(l, key) mock_spin_unlock((l), (key))
void *mock_current(void);
#define k_current_get() mock_current()
int mock_printk(const char *fmt, ...) __attribute__((format(printf, 1, 2)));
#define printk(...) mock_printk(__VA_ARGS__)
#define snprintk(...) snprintf(__VA_ARGS__)
#define vsnprintk(b, n, f, a) vsnprintf(b, n, f, a)
#endif
EOF
for h in sys/printk.h sys/util.h; do
  printf '#include <zephyr/kernel.h>\n' >"$shim/$h"
done
cat >"$shim/irq.h" <<'EOF'
#include <zephyr/kernel.h>
unsigned int mock_irq_lock(void);
void mock_irq_unlock(unsigned int key);
void mock_irq_connect(unsigned int irq, void (*fn)(const void *), const void *arg);
void mock_irq_enable(unsigned int irq);
#define irq_lock() mock_irq_lock()
#define irq_unlock(key) mock_irq_unlock(key)
#define IRQ_CONNECT(irq, prio, fn, arg, flags) mock_irq_connect((irq), (fn), (arg))
#define irq_enable(irq) mock_irq_enable(irq)
EOF
printf '/* IRQ_CONNECT drops its priority and flags */\n' >"$shim/dt-bindings/interrupt-controller/arm-gic.h"
# the model's memory is the CPU's own, with no cache to maintain
cat >"$shim/cache.h" <<'EOF'
#define sys_cache_data_flush_and_invd_range(p, n) ((void)(p), (void)(n))
#define sys_cache_data_flush_range(p, n) ((void)(p), (void)(n))
#define sys_cache_data_invd_range(p, n) ((void)(p), (void)(n))
EOF
cat >"$shim/sys/barrier.h" <<'EOF'
#define barrier_dmem_fence_full() __sync_synchronize()
EOF
cat >"$shim/sys/sys_io.h" <<'EOF'
#ifndef OSAL42_SHIM_SYS_IO_H
#define OSAL42_SHIM_SYS_IO_H
#include <stdint.h>
typedef uintptr_t mm_reg_t;
uint32_t mock_read32(mm_reg_t addr);
void mock_write32(uint32_t val, mm_reg_t addr);
#define sys_read32(a) mock_read32(a)
#define sys_write32(v, a) mock_write32((v), (a))
#endif
EOF
cat >"$shim/sys/device_mmio.h" <<'EOF'
#include <zephyr/sys/sys_io.h>
void mock_device_map(mm_reg_t *va, uint64_t phys);
#define device_map(va, phys, size, flags) mock_device_map((va), (phys))
EOF
cat >"$shim/kernel/internal/mm.h" <<'EOF'
#include <stdint.h>
#define K_MEM_PERM_RW 0x10u
#define K_MEM_ARM_NORMAL_NC 0x4u
uintptr_t mock_phys_addr(void *p);
void mock_map_phys(uint8_t **virt, uintptr_t phys);
#define k_mem_phys_addr(p) mock_phys_addr(p)
#define k_mem_map_phys_bare(v, phys, size, flags) ((void)(flags), mock_map_phys((v), (phys)))
EOF
cat >"$shim/logging/log.h" <<'EOF'
#include <zephyr/kernel.h>
#define LOG_MODULE_REGISTER(...)
#define LOG_INF(fmt, ...) mock_printk(fmt "\n", ##__VA_ARGS__)
#define LOG_ERR(fmt, ...) mock_printk(fmt "\n", ##__VA_ARGS__)
EOF

# ---- the OSAL with a way to set its last job's number, all its jobs over
cat >"$out/osal42_start.c" <<'EOF'
#include "zephyr_v3d.c"
void mock_start_at(int64_t last);
void mock_start_at(int64_t last)
{
	s.number = last;
	s.submitted = s.completed = fence32_of(last);
}
EOF

# ---- the build: zephyr/Kconfig's values but for a small carve-out, the TFU and
# the full queue's wait
flags=(-std=gnu11 -O1 -g -Wall -Wextra -Werror
  -D__ZEPHYR__=1 -DYAKOGL_OSAL_ZEPHYR -DYAKOGL_GPU_V3D
  -DCONFIG_YAKOGL_V3D_CARVEOUT_BYTES=4194304 -DCONFIG_YAKOGL_V3D_CARVEOUT_TOP_BELOW=0
  -DCONFIG_YAKOGL_V3D_BIN_OVERFLOW_BLOCKS=2 -DCONFIG_YAKOGL_V3D_DRAWS_PER_JOB=1024
  -DCONFIG_YAKOGL_V3D_TILED_COPIES_BYTES=8388608 -DCONFIG_YAKOGL_V3D_PACK_SKIP=1
  -DYAKOGL_PENDING_FREES_WAIT=1 -DCONFIG_YAKOGL_V3D_SPLIT_ZS=1 -DCONFIG_YAKOGL_V3D_TFU=1 -DCONFIG_YAKOGL_V3D_TFU_MIN_BYTES=65536
  -I"$out/shim" -I"$osal" -Iinclude -Isrc/v3d -Idriver/src/v3d -Idriver/src/v3d/generated
  -Ithird_party/mesa-26.2.1/src/broadcom -Ithird_party/mesa-26.2.1/src -Ithird_party/mesa-26.2.1/include)

one_mode() {
  local mode=$1 bin=$out/${name}_$1 opt=()
  [ "$mode" = on ] && opt=(-DCONFIG_YAKOGL_V3D_SELF_START=1)
  # trace-pc: a call at every basic block of the OSAL, where the model may end
  # a stage and raise the interrupt
  if ! { "$cc" "${flags[@]}" "${opt[@]}" -fsanitize-coverage=trace-pc -c "$out/osal42_start.c" -o "$bin.osal.o" &&
    "$cc" "${flags[@]}" "${opt[@]}" tools/v3d/$name.c driver/src/v3d/v3d_hw.c "$bin.osal.o" -o "$bin"; } \
    >"$bin.build.log" 2>&1; then
    head -40 "$bin.build.log"
    echo "$name: the build with self-start $mode failed"
    return 1
  fi
  "$bin"
}

pids=()
for mode in $modes; do
  one_mode "$mode" >"$out/$mode.log" 2>&1 &
  pids+=($!)
done
failed=0
for pid in "${pids[@]}"; do
  wait "$pid" || failed=1
done
for mode in $modes; do
  cat "$out/$mode.log"
done
if [ "$failed" -ne 0 ]; then
  echo "$name: failed"
  exit 1
fi
echo "$name: every scenario passed (self-start: $modes)"
