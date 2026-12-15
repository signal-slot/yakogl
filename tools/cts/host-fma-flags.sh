# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Sourced, not run: host_fma_flags sets HOST_FMA_FLAGS, the C and C++ flags
# a host dEQP build needs so that it makes the boards' shader text, or stops
# the calling script with a message.
#
# Why: dEQP's random shader generator (framework/randomshaders/rsg*.cpp in
# VK-GL-CTS) takes its random choices through float calculations. The boards'
# aarch64 dEQP is built by GCC with its default contraction, which fuses
# multiply-adds; a baseline x86-64 build cannot fuse them, so some
# shaders.random.* cases got a different shader text on the host than on the
# boards (issue #28603: conditionals.vertex.41's vertex text). On x86-64 the
# host build therefore takes -mfma -ffp-contract=fast, which needs a CPU with
# FMA: without one it stops, never falling back to a build that measures
# other text. aarch64 always has FMA and GCC fuses by default there, so its
# flags are left alone (empty). The boards' own builds are not touched.
#
# Used by tools/mali/deqp-host-measure.sh, tools/cts/host-deqp-run.sh (and
# so tools/cts/deqp-es2-programs.sh) and tools/mali/selftest-host-rsg-fma.sh.
# Each keeps the flags in a stamp beside its deqp build, so a build made with
# other flags is rebuilt, not reused.

host_fma_flags() {
    local who=${1:-host-dEQP}
    case $(uname -m) in
    x86_64 | amd64)
        if ! grep -qw fma /proc/cpuinfo 2>/dev/null; then
            echo "$who: this x86-64 CPU has no FMA (no 'fma' flag in /proc/cpuinfo)." >&2
            echo "$who: the host dEQP must be built with -mfma -ffp-contract=fast to generate the boards' shaders.random.* text (issue #28603); run it on a host whose CPU has FMA." >&2
            exit 1
        fi
        HOST_FMA_FLAGS="-mfma -ffp-contract=fast" ;;
    aarch64 | arm64)
        HOST_FMA_FLAGS= ;;
    *)
        echo "$who: no known FMA build flags for a $(uname -m) host; the host dEQP must fuse multiply-adds as the aarch64 boards' does (issue #28603)." >&2
        exit 1 ;;
    esac
}
