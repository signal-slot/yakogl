#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# t6-verdict.sh - check a NanoPC-T6 Zephyr run's uart.log (the record
# nanopc-t6.sh --go writes) against the lines the probe must print.
#
#   driver/tools/kexec-zephyr/t6-verdict.sh <probe> <uart.log>
#   T6_POOL_PA=<hex> T6_BACKING_PA=<hex> t6-verdict.sh t6_mmu <uart.log>
#
#   T6_ROUTE=uboot t6-verdict.sh <probe> <uart.log>
#
# probe: t6_hello, t6_gpu, t6_mmu, t6_fw, t6_submit, t6_display, t6_cold or
# triangle (examples/triangle, the first GL image judged here); or gl_test or
# glmark2 (driver/samples/zephyr), whose tables hold only lines the image's
# result region keeps (t6_result_region.c), so they judge the region's text,
# as nanopc-t6.sh does, and a uart.log alike ("gl_test and glmark2", below).
# The expected lines are in order: the early banner (T6:A .. T6:A3,
# board::nanopc_t6_early), the board glue's lines (T6:B, the marker, the
# three GIC lines, the arming, T6:C, "board: watchdog armed";
# driver/zephyr/lib/board/nanopc_t6/nanopc_t6.c), the probe's own
# lines (tools/probes/nanopc_t6/<probe>/src/main.c) and the glue's reset
# line; for triangle the sample's and the board layer's lines
# (table_triangle). Each template below is the printf format with its
# conversions replaced: a value driver/docs/nanopc-t6-mali.md predicts exactly is written
# out and compared exactly; one it gives as a range, "recorded" or not at all
# is a token, checked for presence and form only. Tokens:
#   {x8} {x16}  exactly 8 or 16 lower-case hex digits (%08x, Tx::hex 16)
#   {x}         one or more hex digits (%x, %llx, %p after its 0x)
#   {d}         a decimal number, optionally negative (%d, %u, %lld)
#   {s}         any non-empty text (%s)
#   {@NAME}     hex digits, captured into NAME (a later {=...} uses it)
#   {=NAME}     the value of NAME, compared exactly (derived by a hook)
#
# A hook (run after a line matched) may check what one template cannot, the
# equality of two values on the line: when it fails, the line "differs".
#
# Each expected line is looked for after the line the previous one was found
# on. A line carrying the template's leading text (or its prefix pattern) is
# the candidate: "ok" when the whole template matches it, "differs" when not;
# no candidate at all is "missing". One line each, with the expected and the
# seen text; then "VERDICT <probe> PASS" (exit 0) or "VERDICT <probe> FAIL
# (<n> of <m>)" (exit 1: n expected lines not ok, of m). Exit 2: usage.
#
# T6_ROUTE: how the image was started, kexec (the default, nanopc-t6.sh) or
# uboot (U-Boot's `go`, driver/tools/uboot-t6/prompt-go.sh). Two lines of the
# boot depend on it. uboot expects the entry's T6:G line after T6:A (the MMU
# and caches U-Boot left on were turned off, board::nanopc_t6_go), with the
# window 0x10000000-0x20000000 cleaned; its first value must have M, C or I
# set and its second (SCTLR_EL2 read back after the turn-off) must have all
# three clear and be T6:A's SCTLR_EL2. kexec expects the GICv3 line (Linux
# left EOImode 1; nanopc_t6.c prints it only when it changed the mode) and
# no T6:G line (a T6:G there differs); uboot does not judge the GICv3 line:
# U-Boot does not touch the CPU interface. On both routes T6:A's SCTLR_EL2
# must have M, C and I clear: the image runs its early code with the MMU and
# caches off. A third line depends on it for t6_cold and triangle: the
# hot-plug value on the chain's VIDEO line, 1 on kexec (Linux left the
# display up), 0 or 1 on uboot (a display powered from the board's 5 V,
# which the image switches on, has not raised hot-plug yet when the chain
# ends; the chain does not wait for it). There the "HPD 1" line of the
# read-backs after the hold is the proof of a connected display: t6_cold's
# own, and for triangle the board layer's at the end of the run, which a
# uboot record must have (a kexec record is judged on them when it has
# them).
#
# T6:A's CNTFRQ_EL0 field: banner_a_el2 prints it (driver/rust/src/board/
# nanopc_t6_early.rs); records of images built before that change print the
# T6:A line without it and are judged too. The verdict takes no value from
# the field, so the T6:A match accepts the line with and without CNTFRQ_EL0:
# the template is the form the record's own T6:A line prints (t6a_has_cntfrq
# below). When the field is printed its value is a token; a value that is
# not a decimal differs on the line, on both forms of the match.
#
# The probes' own tables (t6_gpu and after) judge the GPU hand-over lines
# per route. kexec: the hand-over line against what Linux left, with
# vdd_gpu_s0 predicted on and no clock-set or enable line judged (a PD_GPU
# found powered, the crash route, is taken over the same way on either
# route). uboot: the RK806 line reads the supply on or off, each form
# followed by a "clock set: kept {d}" line (1 = the clock kept, 0 = moved;
# a refused clock set stops the run with its stop line in place of PASS,
# so the FAIL stands) and an enable line matching the supply ("frame sent"
# after off, "not sent" after on; any other supply word is FAIL). A
# passing t6_fw or t6_submit prints none of these lines, so its supply
# reads alike on either route; one stopped in Z1 prints table_z1_stop,
# judged for form only. triangle is judged on its first show line: the
# cold chain when no picture was left running, the adopt when one was
# (both forms on both routes). A return by WDT0 in place of PSCI
# SYSTEM_RESET and the T6:A line with or without CNTFRQ_EL0 are judged by
# their own comments, at that code below and in the paragraph above. A
# record with a "t6: CNTFRQ_EL0 0" line (the glue refused a zero counter
# frequency at entry) FAILs on either route, with a line naming that refusal; a
# record judged as the other route FAILs, never PASS; the full rules and
# the fixtures of both routes are README.md, "The U-Boot route".
#
# t6_mmu: P (t6_mmu_pool's PA) and B (t6_mmu_backing's) are taken from the
# "pool" line, or from T6_POOL_PA and T6_BACKING_PA when set (step 1 of the
# Z2 procedure: `nm zephyr.elf`; with or without 0x), which then must equal
# what the line prints. The image is identity mapped, so the line's %p and
# its PA must be the same number. The tables, walk, enable and PASS lines
# are compared against them.
#
# t6_mmu, t6_fw, t6_submit: when Z1's power-on stopped (t6_mmu's "Z1: rc"
# not 0, the "Z3: rc" line's step 3), Z1's record (table_z1_stop) is
# expected after the line that reports the stop; the verdict stays FAIL.
#
# t6_display, t6_cold: the picture's hold is a build option of the probes
# (T6_PICTURE_HOLD_S, tools/probes/nanopc_t6/common/t6_picture.cmake; 30 s
# by default) and the watchdog's lifetime a Kconfig option of the board
# (CONFIG_YAKOGL_NANOPC_T6_LIFETIME_S, 60 s by default). Both are taken from
# the record (picture_timing): the hold N from the "holding the picture for
# N s" line, the lifetime L from the "yakogl-wdt:" line. The record must
# have N a multiple of 10 and at least 30, N + 10 < L (the build's own
# rule; hook picture_hold_fits on the holding line), one "held K s" line for
# each K = 10, 20, ... N in order and none after them, and L on the boot
# lines and the probe's "fed until" line. A record without the holding line
# is judged for 30 s, one without the yakogl-wdt line for 60 s.
#
# t6_fw: JOB_INT_RAWSTAT must have bit 31 set and the GLB req and ack words
# agree on the acknowledged bits; hooks check both.
#
# t6_submit: Z3's lines as t6_fw's, then the Z4 record's eleven lines (Z4a ..
# Z4k, board::nanopc_t6_submit::SubmitUp). The status line (Z4a) pins step 0,
# refusal 0, detail 0, so a stopped run (wait timeout, Z3 stopped) differs
# there and on the fields it left at 0, and its FAIL line stands for PASS.
# Pinned from the first board run (issue #4515): the suspend sizes 25600 /
# 25600 and CS 0's ack 0x00000011. Pinned from the second (2026-11-12, the
# image of main ef86672bf): the drain's refusal 0, the extract it ended
# with (insert's 0x80), CS 0's ack 0x00000011 after it, and extract after
# the group's end (Z4j, Z4k). The record's timing (*_us), latest_flush
# and as0_tables_used (the board's file sizes Z3's tables: the model's 8 is
# not the board's) are tokens; so are the values that move with when the
# firmware raises its events against our looks: extract after the wait,
# the sync updates, cs_irq and CSG_IDLE acknowledges of the wait and of
# the drain, and cleared. vm_tables_used, the heap chunk and
# the digest are pinned as the generated frame's record in nanopc_t6_submit
# pins them; the target's pixel counts are tokens whose sum must equal the
# pixels read.
set -euo pipefail
export LC_ALL=C

usage() { echo "usage: [T6_ROUTE=kexec|uboot] $0 {t6_hello|t6_gpu|t6_mmu|t6_fw|t6_submit|t6_display|t6_cold|triangle|gl_test|glmark2} <uart.log>" >&2; exit 2; }
[ $# -eq 2 ] || usage
ROUTE=${T6_ROUTE:-kexec}
case "$ROUTE" in kexec | uboot) ;; *) usage ;; esac
PROBE=$1
LOG=$2
[ -r "$LOG" ] || { echo "t6-verdict.sh: $LOG: not readable" >&2; exit 2; }

# ---- the log ----------------------------------------------------------------
# uart.log as the UART gave it: CR LF from the early banner and the console,
# maybe NULs or line noise around the jump and the resets.
mapfile -t LINES < <(tr -d '\r\000' <"$LOG")

# U-Boot route: an image may come back by WDT0 instead of PSCI SYSTEM_RESET,
# which prints no reset line: the next boot's U-Boot banner follows the
# summary. A record with no reset line whose probe "PASS" summary line is
# followed by that banner is judged as if the reset line stood there. A hung
# image has no PASS line and stays missing everything after where it stopped.
if [ "$ROUTE" = uboot ] && ! grep -q 'PSCI SYSTEM_RESET at' <<<"$(printf '%s\n' "${LINES[@]}")"; then
	bn=-1 pn=-1
	pass_re='^[a-z_0-9]+:[[:space:]]PASS($|:|[[:space:]])'
	banner_re='^(DDR[[:space:]]V[0-9]|U-Boot[[:space:]][0-9])'
	for i in "${!LINES[@]}"; do
		if [ "$bn" -lt 0 ] && [ "$pn" -ge 0 ] && [[ ${LINES[i]} =~ $banner_re ]]; then bn=$i; fi
		if [ "$bn" -lt 0 ] && [[ ${LINES[i]} =~ $pass_re ]]; then pn=$i; fi
	done
	if [ "$bn" -ge 0 ]; then
		if [ "$PROBE" = triangle ]; then rl='t6: board: run over: PSCI SYSTEM_RESET at 0 ms (0 feeds)'; else rl="t6: $PROBE done: PSCI SYSTEM_RESET at 0 ms (0 feeds)"; fi
		LINES=("${LINES[@]:0:bn}" "$rl" "${LINES[@]:bn}")
	fi
fi

# ---- the tables -------------------------------------------------------------
TPL=()  # the templates, in order
PFX=()  # an ERE that marks the candidate line ('' = the template's leading text)
HOOK=() # a function run after the line was found ('' = none)
NOT=()  # EREs no line of the record may match (anywhere)
CHAIN_RC= # the start of the cold chain's rc line, when the record must have one
HELD_PROBE= # the probe whose "held K s" lines the hold judges (table_picture_status)
declare -A V=() # captured and derived values

# e <template> [prefix ERE] [hook]
e() { TPL+=("$1"); PFX+=("${2:-}"); HOOK+=("${3:-}"); }

# never <ERE>: no line of the record may match it
never() { NOT+=("$1"); }

# The image's first lines (driver/rust/src/board/nanopc_t6_early.rs,
# banner_a_el2 .. banner_a3, printed raw on uart2) and the board glue's at
# PRE_KERNEL_1 99 (nanopc_t6.c, t6_wdt_report), for the board's Kconfig
# defaults: VHE exit on, TOP 13 (22369 ms), lifetime 60 s, alive 5 s, no
# proof, loaded at 0x10000000. A GL image is built with a longer lifetime and
# alive window (driver/zephyr/lib/board/nanopc_t6/app.conf):
# table_boot [lifetime s] [alive s].
table_boot() {
	local life=${1:-60} alive=${2:-5}
	# banner_a_el2 with the VHE exit: HCR_EL2 found -> written (Z1 measured
	# 0x000000048800003a -> 0x0000000080000002; not a prediction for a probe)
	# SCTLR_EL2 (SA) with M, C and I clear (hook t6a_sctlr)
	# CNTFRQ_EL0: judged in the form the record's own T6:A line prints
	# (t6a_has_cntfrq below); the value is a token, checked for form only
	if t6a_has_cntfrq; then
		e 'T6:A EL2 HCR_EL2 0x{x16} -> 0x{x16} SCTLR_EL2 0x{@SA} VBAR_EL2 0x{x16} -> 0x{x16} CNTFRQ_EL0 {d}' 'T6:A EL' t6a_sctlr
	else
		e 'T6:A EL2 HCR_EL2 0x{x16} -> 0x{x16} SCTLR_EL2 0x{@SA} VBAR_EL2 0x{x16} -> 0x{x16}' 'T6:A EL' t6a_sctlr
	fi
	# U-Boot's go: found (GF) with one of M, C, I set; left (GL), read back,
	# with all three clear and equal to T6:A's (hook t6g_sctlr)
	if [ "$ROUTE" = uboot ]; then
		e 'T6:G go: SCTLR_EL2 0x{@GF} -> 0x{@GL} (MMU, D-cache, I-cache off); 0x10000000-0x20000000 cleaned and invalidated to PoC, TLB and I-cache invalidated' \
			'T6:G ' t6g_sctlr
	fi
	e 'T6:A1 EL1 init done, MMU off'
	e 'T6:A2 EL1, MMU off: arming WDT0'
	# banner_a3: rc 0, CR read back 0x9 (WDT_EN, RMOD), TOP 13's period
	e 'T6:A3 WDT0 arm rc 0 CR 0x00000009 period_ms 22369'
	e 'T6:B console up (uart2 through the ns16550 driver)'
	e "yakogl-wdt: nanopc_t6 WDT0 armed at boot; top 13; lifetime_s $life; alive_s $alive; proof 0; load 0x10000000"
	# printed when Linux left EOImode 1 (every kexec so far); the value is recorded
	if [ "$ROUTE" = kexec ]; then
		e 't6: GICv3 CPU interface: ICC_CTLR_EL1 0x{x} had EOImode 1 (the kernel before us), now 0'
	fi
	# always printed, on both routes: the active priorities and BPR1 as the
	# software before us left them, recorded (a bit set in AP1R0 is an
	# interrupt not ended at the hand-over, issue #6366). 1 AP1R:
	# ICC_CTLR_EL1 0x8402 says 5 priority bits (driver/rust/src/aarch64.rs,
	# icc_ap1r_count)
	e 't6: GICv3 CPU interface: ICC_AP1R0_EL1 0x{x8} ICC_BPR1_EL1 0x{x} as found, 1 ICC_AP1Rn_EL1 and ICC_BPR1_EL1 now 0'
	# always printed, once: the interrupts Linux left Active at the
	# distributor and at CPU 0's redistributor, recorded (issue #10530;
	# driver/rust/src/aarch64.rs, gic_active_reset). The TYPER values, the
	# count and the INTIDs are recorded; none may stay Active after the
	# clear, and the words written must be the ones the TYPER values
	# announce (gic_active_line). No redistributor for CPU 0 is "differs".
	e 't6: GIC active state: GICD_TYPER 0x{@GD} GICR_TYPER 0x{@GR} GICR_ISACTIVER0 0x{x8} as found, {d} INTID(s) active ({s}), {@GW} word(s) written ICACTIVER, 0 still active' \
		'' gic_active_line
	# two printks, one line; as found depends on --no-linux-wdt (was stopped)
	# or not (was running): recorded. CR after is WDT_EN | RMOD.
	e "t6: WDT0 armed: CR 0x{x8} -> 0x00000009 (was {s}), TORR 0x{x8} -> 0x{x8}, CCVR 0x{x8}, PARAM_1 0x{x8}, version 0x{x8}, flags 0x{x}: period 22369 ms (TOP 13), fed until $life s of uptime, alive window $alive s" \
		't6: WDT0 arm'
	e 'T6:C WDT0 armed, period 22369 ms'
	e 'board: watchdog armed'
	# the board's own pins and supply (nanopc_t6.c, t6_board_pins, at every
	# boot of an image built with it, issue #11859): an rc line for the 5 V
	# switch and one for the HDMI0 pins, each followed by its words, which
	# are recorded. An rc below 0 (a field that did not take its value, or
	# the 5 V switch's pin not high) fails the record. An older image printed
	# all of it on one line, which the second pattern's optional part still
	# catches; a record with no such line is judged as before.
	never '^t6: vbus5v0_usb rc -'
	never '^t6: (vbus5v0_usb rc [0-9]+, .*; )?HDMI0 pins rc -'
}

# SCTLR_EL2's M (bit 0), C (bit 2) and I (bit 12): the entry turns them off.
SCTLR_MCI=$((0x1005))
is_x16() { [[ $1 =~ ^[0-9a-f]{16}$ ]]; }
t6a_sctlr() { is_x16 "${V[SA]}" && (( (16#${V[SA]} & SCTLR_MCI) == 0 )); }
t6g_sctlr() {
	is_x16 "${V[GF]}" && is_x16 "${V[GL]}" && (( (16#${V[GF]} & SCTLR_MCI) != 0 )) &&
		(( (16#${V[GL]} & SCTLR_MCI) == 0 )) && [ "${V[GL]}" = "${V[SA]:-}" ]
}

# Does the T6:A line the table judges (the record's first) print CNTFRQ_EL0
# with a decimal value at its end? The record of an image built before the
# banner gained the field prints it without; both forms pass the T6:A check.
t6a_has_cntfrq() {
	local l
	for l in "${LINES[@]}"; do
		if [[ $l == 'T6:A EL2 '* ]]; then
			[[ $l =~ ' CNTFRQ_EL0 '-?[0-9]+$ ]] && return 0
			return 1
		fi
	done
	return 1
}

# The GIC active state line is printed once per boot: a second one in the
# record is a second boot, or a defect. The ICACTIVER words written are
# every word the two TYPER values announce (driver/rust/src/aarch64.rs,
# gic_active_reset): GICR_ICACTIVER0, the extended PPI words (GICR_TYPER
# PPInum, bits 31:27, when 1 or 2; gicr_eppi_words), the SPI words
# (GICD_TYPER ITLinesNumber, bits 4:0; gicd_spi_words) and the extended SPI
# words (ESPI_range + 1, bits 31:27, when ESPI, bit 8, is set;
# gicd_espi_words). Without ESPI and PPInum, as the fixtures have it, that
# is 1 + (GICD_TYPER & 0x1f).
gic_active_line() {
	local n=0 l gd gr eppi espi
	for l in "${LINES[@]}"; do
		if [[ $l == 't6: GIC active state: '* ]]; then
			n=$((n + 1))
		fi
	done
	[ "$n" -eq 1 ] || return 1
	[ ${#V[GD]} -eq 8 ] && [ ${#V[GR]} -eq 16 ] && [[ ${V[GW]} =~ ^[0-9]+$ ]] || return 1
	gd=$((16#${V[GD]})) gr=$((16#${V[GR]}))
	eppi=$(((gr >> 27) & 0x1f))
	[ "$eppi" -le 2 ] || eppi=0
	espi=0
	(((gd & 0x100) == 0)) || espi=$((((gd >> 27) & 0x1f) + 1))
	((10#${V[GW]} == 1 + eppi + (gd & 0x1f) + espi))
}

# nanopc_t6.c, t6_reset_to_linux, the probe's last line.
table_reset() {
	e "t6: $1 done: PSCI SYSTEM_RESET at {d} ms ({d} feeds)"
}

# Z1, tools/probes/nanopc_t6/t6_hello/src/main.c; the doc's "Z1 PASS" record.
table_t6_hello() {
	table_boot
	e 't6_hello: build {s}'
	e 't6_hello: nanopc_t6, console uart2 at 1500000 baud, image at 0x10000000'
	e 't6_hello: WDT0 period 22369 ms, fed until 60000 ms of uptime'
	local i
	for i in 1 2 3 4 5 6 7 8 9 10; do
		e "t6_hello: $i s (uptime {d} ms)" "t6_hello: $i s \\(uptime"
	done
	e 't6_hello: PASS: counted 10 s in {d} ms' 't6_hello: (PASS|FAIL)'
	table_reset t6_hello
}

# PD_GPU read powered at hand-over: REPAIR_STATUS bit 1 on t6_gpu's
# hand-over line, the fact gpu_up takes the GPU over by
# (board::nanopc_t6_gpu, rk3588::pd_gpu::REPAIR_ON_BIT). The line's own
# ": on" is not that fact: t6_z1.c prints it only when no idle bit is set
# either, and gpu_up also takes over a domain powered with its idle request
# set (": off or idle").
gpu_found_powered() {
	local l re='^t6_gpu: PD_GPU at hand-over: .* REPAIR_STATUS 0x([0-9a-f]{8}): '
	for l in "${LINES[@]}"; do
		if [[ $l =~ $re ]]; then
			((16#${BASH_REMATCH[1]} & 0x2))
			return
		fi
	done
	return 1
}

# the take-over's masks as found are panthor's or 0 (panthor zeroes a
# block's mask while its handler runs and while it is suspended):
# GPU_INT_MASK GPU_INTERRUPTS_MASK 0x00020103 (panthor_gpu.c v6.18:43-47),
# JOB_INT_MASK ~0 (panthor_fw.c:1033), MMU_INT_MASK fault bits 15:0 only
# (panthor_mmu_fault_mask). Another word (a JOB_INT_MASK of 0x80000000, the
# QoS PRIORITY) is most likely not the GPU's register: a wrong map.
gpu_found_masks() {
	local k
	for k in TG TJ TM; do [ ${#V[$k]} -eq 8 ] || return 1; done
	local g=$((16#${V[TG]})) j=$((16#${V[TJ]})) m=$((16#${V[TM]}))
	(((g == 0 || g == 0x20103) && (j == 0 || j == 0xffffffff) && (m & ~0xffff) == 0))
}

# Z1's second half, tools/probes/nanopc_t6/t6_gpu/src/main.c on the success
# path; the doc's "The GPU power-on", measured 2026-10-19: the identity
# registers exactly (panthor's probe line, value for value), what Linux
# hands over only as present except PD_GPU off and the supply on.
table_t6_gpu() {
	table_boot
	e 't6_gpu: build {s}'
	e 't6_gpu: WDT0 period 22369 ms, fed until 60000 ms of uptime'
	# on_handover. A crash kexec (Linux's devices left on) hands PD_GPU over
	# powered: Z1 then takes the GPU over (four take-over lines after the
	# PD_GPU lines, t6_z1.c). Every other route hands it over off, and no
	# take-over line may appear. The route is chosen as gpu_up chooses it
	# (gpu_found_powered).
	local powered=0
	if gpu_found_powered; then powered=1; fi
	if [ "$powered" = 1 ]; then
		# ": on", or ": off or idle" with an idle request set
		e 't6_gpu: PD_GPU at hand-over: PWR_GATE 0x{x8} STATUS 0x{x8} BUS_IDLE_REQ 0x{x8} ACK 0x{x8} ST 0x{x8} REPAIR_STATUS 0x{x8}: {s}'
	else
		e 't6_gpu: PD_GPU at hand-over: PWR_GATE 0x{x8} STATUS 0x{x8} BUS_IDLE_REQ 0x{x8} ACK 0x{x8} ST 0x{x8} REPAIR_STATUS 0x{x8}: off or idle'
		never '^t6_gpu: take-over: '
	fi
	e 't6_gpu: CRU at hand-over: CLKSEL_CON(158) 0x{x8} CLKSEL_CON(159) 0x{x8} CLKGATE_CON(66) 0x{x8} MODE_CON0 0x{x8} PLL_CON 0x{x8} 0x{x8} 0x{x8}: clk_gpu_src {d} Hz'
	e 't6_gpu: SPI2 gates CLKGATE_CON(14) 0x{x8}, opened 0x{x}'
	e 't6_gpu: SPI2 as found: CTRLR0 0x{x8} CTRLR1 0x{x8} SSIENR 0x{x} SER 0x{x} BAUDR 0x{x} SR 0x{x8} RXFLR 0x{x} VERSION 0x{x8}'
	if [ "$ROUTE" = uboot ]; then
		# From U-Boot nothing enabled DCDC1 (Linux is not there): the image
		# reports the supply off and sends the enable frame, or finds it on
		# and sends none. The clock-set line (kept 1 = keep, 0 = move; a
		# refusal stops the run before the PASS line, which then fails).
		local rk='t6_gpu: RK806 at hand-over: POWER_EN0 0x{x} POWER_SLP_EN0 0x{x} BUCK1_CONFIG 0x{x} BUCK1_ON_VSEL 0x{x}: vdd_gpu_s0'
		if seen_line '^t6_gpu: RK806 at hand-over: .*: vdd_gpu_s0 off, '; then
			e "$rk off, {d} uV"
			e 't6_gpu: clock set: kept {d}, CPLL {d} Hz, wrote CLKSEL_CON(158) 0x{x8} (159) 0x{x8}, now 0x{x8} 0x{x8}: clk_gpu_src {d} Hz'
			e 't6_gpu: vdd_gpu_s0 enable: frame sent; POWER_EN0 0x{x} BUCK1_ON_VSEL 0x{x} after, waited {d} us'
		else
			e "$rk on, {d} uV"
			e 't6_gpu: clock set: kept {d}, CPLL {d} Hz, wrote CLKSEL_CON(158) 0x{x8} (159) 0x{x8}, now 0x{x8} 0x{x8}: clk_gpu_src {d} Hz'
			e 't6_gpu: vdd_gpu_s0 enable: not sent; POWER_EN0 0x{x} BUCK1_ON_VSEL 0x{x} after, waited {d} us'
		fi
	else
		e 't6_gpu: RK806 at hand-over: POWER_EN0 0x{x} POWER_SLP_EN0 0x{x} BUCK1_CONFIG 0x{x} BUCK1_ON_VSEL 0x{x}: vdd_gpu_s0 on, {d} uV'
	fi
	e 't6_gpu: GPU PLL on: PLL_CON6 0x{x8} at hand-over, was on {d}, waited {d} us, PLL_CON6 0x{x8}'
	e 't6_gpu: PD_GPU on: gates opened 0x{x}, was on {d}, waited {d}/{d}/{d} us'
	e 't6_gpu: PD_GPU after: PWR_GATE 0x{x8} STATUS 0x{x8} BUS_IDLE_REQ 0x{x8} ACK 0x{x8} ST 0x{x8} REPAIR_STATUS 0x{x8}: on'
	if [ "$powered" = 1 ]; then
		# What panthor left is recorded: the masks only checked for being
		# panthor's words (gpu_found_masks), the RAWSTATs as tokens. Pinned:
		# the MCU halted (MCU_STATUS 0, DISABLED), the soft reset, and after
		# it the three masks 0 and MCU_STATUS 0. A halt that timed out, a
		# hard reset, or other words after the reset differ: a person reads them
		e 't6_gpu: take-over: found GPU_INT_MASK 0x{@TG} JOB_INT_MASK 0x{@TJ} MMU_INT_MASK 0x{@TM}, RAWSTAT 0x{x8} 0x{x8} 0x{x8}, MCU_STATUS {d}' '' gpu_found_masks
		e 't6_gpu: take-over: masks 0, RAWSTAT after the clear 0x{x8} 0x{x8} 0x{x8}'
		e 't6_gpu: take-over: MCU halt: MCU_STATUS 0 after {d} polls of 1 us: DISABLED'
		e 't6_gpu: take-over: soft reset: GPU_INT_RAWSTAT 0x{x8} before the clear, 0x{x8} after; RESET_COMPLETED after {d} polls; then masks 0x00000000 0x00000000 0x00000000 MCU_STATUS 0' \
			't6_gpu: take-over: [a-z]+ reset:'
	fi
	local b
	for b in 0 1 2 3; do
		e "t6_gpu: qos_gpu_m$b: 0x{x8} 0x{x8} 0x{x8} 0x{x8} 0x{x8}"
	done
	e 't6_gpu: GPU after power-on: GPU_ID 0xa8670005 L2_FEATURES 0x07120306 TILER 0x00000809 MEM 0x00000301 MMU 0x00002830 AS_PRESENT 0x000000ff CSF_ID 0x040a0412'
	e 't6_gpu: GPU after power-on: SHADER_PRESENT 0x0000000000050005 TILER_PRESENT 0x{x16} L2_PRESENT 0x{x16} COHERENCY_FEATURES 0x{x8} GPU_STATUS 0x{x8} MCU_STATUS 0x{x8}'
	e 't6_gpu: soft reset: GPU_INT_RAWSTAT 0x{x8} before the clear, 0x{x8} after; RESET_COMPLETED after {d} polls of 1 us'
	e 't6_gpu: GPU after reset: GPU_ID 0xa8670005 L2_FEATURES 0x07120306 TILER 0x00000809 MEM 0x00000301 MMU 0x00002830 AS_PRESENT 0x000000ff CSF_ID 0x040a0412'
	e 't6_gpu: GPU after reset: SHADER_PRESENT 0x0000000000050005 TILER_PRESENT 0x{x16} L2_PRESENT 0x{x16} COHERENCY_FEATURES 0x{x8} GPU_STATUS 0x{x8} MCU_STATUS 0x{x8}'
	e 't6_gpu: L2 mask 0x{x}: L2_READY 0x{x} before L2_PWRON, 0x{x} after; waited {d}/{d} polls'
	e 't6_gpu: PASS: GPU_ID 0xa8670005, L2 ready, {d} ms' 't6_gpu: (PASS|FAIL)'
	table_reset t6_gpu
}

# a line of the log matches the ERE $1
seen_line() {
	local l
	for l in "${LINES[@]}"; do
		[[ $l =~ $1 ]] && return 0
	done
	return 1
}

# table_z1_stop <probe>: Z1's record as a probe after t6_gpu prints it when
# Z1's power-on stops (tools/probes/nanopc_t6/common/t6_z1.c,
# t6_z1_print_stop): the hand-over lines, the clock set, the supply enable
# and the stop line, which names the stop. A stopped run's values are not
# predicted: each line is checked for its form only, and a record without
# them (an image that does not print them) is named line by line. The lines
# of the steps the run reached (PLL, PD_GPU, identity, reset) depend on the
# stop and are not judged.
table_z1_stop() {
	local p=$1
	e "$p: PD_GPU at hand-over: PWR_GATE 0x{x8} STATUS 0x{x8} BUS_IDLE_REQ 0x{x8} ACK 0x{x8} ST 0x{x8} REPAIR_STATUS 0x{x8}: {s}"
	e "$p: CRU at hand-over: CLKSEL_CON(158) 0x{x8} CLKSEL_CON(159) 0x{x8} CLKGATE_CON(66) 0x{x8} MODE_CON0 0x{x8} PLL_CON 0x{x8} 0x{x8} 0x{x8}: clk_gpu_src {d} Hz"
	e "$p: SPI2 gates CLKGATE_CON(14) 0x{x8}, opened 0x{x}"
	e "$p: SPI2 as found: CTRLR0 0x{x8} CTRLR1 0x{x8} SSIENR 0x{x} SER 0x{x} BAUDR 0x{x} SR 0x{x8} RXFLR 0x{x} VERSION 0x{x8}"
	e "$p: RK806 at hand-over: POWER_EN0 0x{x} POWER_SLP_EN0 0x{x} BUCK1_CONFIG 0x{x} BUCK1_ON_VSEL 0x{x}: vdd_gpu_s0 {s}, {d} uV"
	e "$p: clock set: kept {d}, CPLL {d} Hz, wrote CLKSEL_CON(158) 0x{x8} (159) 0x{x8}, now 0x{x8} 0x{x8}: clk_gpu_src {d} Hz"
	e "$p: vdd_gpu_s0 enable: {s}; POWER_EN0 0x{x} BUCK1_ON_VSEL 0x{x} after, waited {d} us"
	e "$p: Z1 stopped: stop {d} ({s}), refusal {d}, detail 0x{x16}"
}

hex16() { printf '%016x' "$1"; }

# P and B (from the pool line or the environment) and what the doc's
# prediction derives from them: the table descriptors of the walk (each
# next table's PA | 0b11), the L3 page of VA 0x04001234 (B + 0x1000 |
# 0x0060000000000f47), and its PA.
mmu_derive() {
	local p=$((16#${V[P]:-0})) b=$((16#${V[B]:-0}))
	V[P16]=$(hex16 "$p")
	V[B16]=$(hex16 "$b")
	V[L0]=$(hex16 $((p + 0x1003)))
	V[L1]=$(hex16 $((p + 0x2003)))
	V[L2]=$(hex16 $((p + 0x3003)))
	V[L3]=$(hex16 $(((b + 0x1000) | 0x0060000000000f47)))
	V[WPA]=$(hex16 $((b + 0x1234)))
}

nm_hex() { local v=${1#0x}; v=${v#0X}; printf '%x' $((16#$v)); }

# the pool line: mmu_derive from the PAs, and each %p equal to its PA
# (the identity map)
mmu_pool() {
	mmu_derive
	[ $((16#${V[PV]})) -eq $((16#${V[P]})) ] && [ $((16#${V[BV]})) -eq $((16#${V[B]})) ]
}

# Z2, tools/probes/nanopc_t6/t6_mmu/src/main.c on the success path; the
# predicted lines are the doc's "Z2: AS0 and a cache flush" ("The expected
# uart2 record").
table_t6_mmu() {
	table_boot
	e 't6_mmu: build {s}'
	e 't6_mmu: WDT0 period 22369 ms, fed until 60000 ms of uptime'
	e 't6_mmu: Z1: rc 0 stop 0 refusal 0: GPU_ID 0xa8670005 MMU_FEATURES 0x00002830 AS_PRESENT 0x000000ff L2_READY 0x1'
	# Z1 stopped (rc not 0): its record follows
	if seen_line '^t6_mmu: Z1: rc -[0-9]+ '; then table_z1_stop t6_mmu; fi
	if [ -n "${T6_POOL_PA:-}" ] || [ -n "${T6_BACKING_PA:-}" ]; then
		: "${T6_POOL_PA:?T6_BACKING_PA needs T6_POOL_PA too}" "${T6_BACKING_PA:?T6_POOL_PA needs T6_BACKING_PA too}"
		V[P]=$(nm_hex "$T6_POOL_PA")
		V[B]=$(nm_hex "$T6_BACKING_PA")
		mmu_derive
		e 't6_mmu: pool 0x{=P} at PA 0x{=P} (16 pages), backing 0x{=B} at PA 0x{=B}'
	else
		e 't6_mmu: pool 0x{@PV} at PA 0x{@P} (16 pages), backing 0x{@BV} at PA 0x{@B}' '' mmu_pool
	fi
	# as found after Z1's soft reset: TRANSTAB, MEMATTR, STATUS, FAULTSTATUS,
	# FAULTADDRESS 0; TRANSCFG and LOCKADDR recorded
	e 't6_mmu: AS0 as found: TRANSTAB 0x0000000000000000 MEMATTR 0x0000000000000000 TRANSCFG 0x{x16} LOCKADDR 0x{x16} STATUS 0x00000000 FAULTSTATUS 0x00000000 FAULTADDRESS 0x0000000000000000'
	# GPU_INT_RAWSTAT: bit 17 clear, bits 9/10 may be set; the masks recorded
	e 't6_mmu: IRQ as found: MMU_INT_RAWSTAT 0x00000000 MMU_INT_MASK 0x{x8} GPU_INT_RAWSTAT 0x{x8} GPU_INT_MASK 0x{x8}'
	e 't6_mmu: flush round trip: GPU_CMD 0x00003304, GPU_INT_RAWSTAT 0x{x8} before the clear, 0x{x8} after; CLEAN_CACHES_COMPLETED after {d} polls of 1 us'
	e 't6_mmu: tables at PA 0x{=P16}: 4 of 16 pages used; backing PA 0x{=B16}'
	e 't6_mmu: walk VA 0x0000000004001234: L0 0x{=L0} L1 0x{=L1} L2 0x{=L2} L3 0x{=L3} (4 levels): PA 0x{=WPA}'
	e 't6_mmu: tables cleaned to the point of coherency: rc 0'
	e 't6_mmu: AS0 enable, the whole-VA flush: LOCKADDR 0x000000000000003f, LOCK polls {d}/{d}; GPU_CMD 0x00003304, GPU_INT_RAWSTAT 0x{x8} before the clear, 0x{x8} after, CLEAN_CACHES_COMPLETED after {d} polls of 1 us; UNLOCK polls {d}/{d}'
	e 't6_mmu: AS0 enable: TRANSTAB 0x{=P16} MEMATTR 0x8f8f8f8f8c4c8f4c TRANSCFG 0x00000000420001c6 written; UPDATE polls {d}/{d}'
	e 't6_mmu: AS0 after: TRANSTAB 0x{=P16} MEMATTR 0x8f8f8f8f8c4c8f4c TRANSCFG 0x00000000420001c6 LOCKADDR 0x000000000000003f STATUS 0x00000000 FAULTSTATUS 0x00000000 FAULTADDRESS 0x0000000000000000'
	# bit 16: AS0's commands completed (no fault: the fault bits are 15:0)
	e 't6_mmu: IRQ after: MMU_INT_RAWSTAT 0x00010000 MMU_INT_MASK 0x{x8} GPU_INT_RAWSTAT 0x{x8} GPU_INT_MASK 0x{x8}'
	e 't6_mmu: the flush after the map: LOCKADDR 0x000000000400000f, LOCK polls {d}/{d}; GPU_CMD 0x00000304, GPU_INT_RAWSTAT 0x{x8} before the clear, 0x{x8} after, CLEAN_CACHES_COMPLETED after {d} polls of 1 us; UNLOCK polls {d}/{d}'
	e 't6_mmu: PASS: AS0 on TRANSTAB 0x{=P16}, three cache flush round trips, {d} ms' 't6_mmu: (PASS|FAIL)'
	table_reset t6_mmu
}

# JOB_INT_RAWSTAT after the start: bit 31 (JOB_INT_GLOBAL_IF) set
fw_job_bit31() { (( 16#${V[J]} & 0x80000000 )); }

# the GLB req and ack words agree on the bits of acked (0x10e)
fw_req_ack() { (( ((16#${V[RQ]} ^ 16#${V[AK]}) & 0x10e) == 0 )); }

# table_fw_image <probe>: the lines every probe built on Z3 prints first, with
# its own name as the prefix: build, WDT0, image/sha256, the 7 sections, the pool.
table_fw_image() {
	local p=$1
	e "$p: build {s}"
	e "$p: WDT0 period 22369 ms, fed until 60000 ms of uptime"
	e "$p: image {d} bytes, 7 loaded sections, sha256 {s}, magic 0x{x8}"
	local i=0 va
	for va in 0x00400000:64 0x00410000:64 0x00000000:64 0x00800000:128 0x02000000:256 0x01000000:256 0x04000000:64; do
		e "$p: section $i: VA ${va%:*}, ${va#*:} KiB, backing 0x{x} at PA 0x{x}" "$p: section $i:"
		i=$((i + 1))
	done
	e "$p: pool 0x{x} at PA 0x{x} (16 pages)"
}

# table_z3_record <probe>: yd_t6_fw_up's "Z3: rc" line and print_record's 7
# lines, with the probe's name as the prefix.
table_z3_record() {
	local p=$1
	e "$p: Z3: rc 0 step 0, {d} ms"
	e "$p: Z3: image version 0x01050000, 7 sections loaded, 1 protected skipped, 9 table pages, 7 flushes"
	e "$p: Z3: GPU_ID 0xa8670005 SHADER_PRESENT 0x0000000000050005 MMU_FEATURES 0x00002830 shared PA 0x{x16} clean rc 0"
	e "$p: Z3: MCU_STATUS 0 before, 1 after, booted in {d} us, JOB_INT_RAWSTAT 0x{@J}" '' fw_job_bit31
	e "$p: Z3: GLB version 1.5.0 (0x01050000), features 0x00000000, instr 0x00000071, 8 groups stride 0xa0"
	e "$p: Z3: GLB input 0x04002000 output 0x04006000, CSG0 in 0x04003000 out 0x04007000 8 streams stride 0xc, CS0 in 0x04003400 out 0x04007200 features 0x{x8}"
	e "$p: Z3: CORE_EN 0x0000000000050005, poweroff 0x000000eb progress 0x00271000 idle 0x00000013, ack_irq_mask 0x0400050e"
	e "$p: Z3: init req 0x0000040e acked 0x0000010e in {d} us, PING acked in {d} us, GLB req 0x{@RQ} ack 0x{@AK}" '' fw_req_ack
}

# tools/probes/nanopc_t6/t6_fw/src/main.c on the success path: build, image,
# the 7 loaded sections (in fw::Image::sections() order), the pool, then
# yd_t6_fw_up's one call (Z1's power-on, Z2's AS0, the load, the boot): its
# "Z3: rc" line, print_record's 7 lines, PASS and the reset line. The
# predicted values are the doc's Z3 table (board::nanopc_t6_fw::FwUp): GLB
# version 0x01050000 (1.5.0), the PING acknowledged. The recorded ones (boot
# and acknowledge times, the shared section's PA, CS0's features) are tokens.
# A run that stops prints "t6_fw: Z3: stop ..." (differs, with its step) and
# "t6_fw: FAIL: Z3 step N (name)" in place of PASS (differs, naming the step).
table_t6_fw() {
	table_boot
	table_fw_image t6_fw
	table_z3_record t6_fw
	# Z1 stopped (step 3, YD_T6_FW_STEP_GPU): its record follows the stop line
	if seen_line '^t6_fw: Z3: rc -?[0-9]+ step 3,'; then table_z1_stop t6_fw; fi
	e 't6_fw: PASS' 't6_fw: (PASS|FAIL)'
	table_reset t6_fw
}

# The picture's PA (FB) in the forms the later lines print it: FB8 as %08x,
# FBX as the drivers crate's lines do ({:#x}).
fb_forms() {
	V[FB8]=$(printf '%08x' $((16#${V[FB]})))
	V[FBX]=$(printf '%x' $((16#${V[FB]})))
}

# t6_display, t6_cold: the frame buffer's %p is its PA (the identity map)
display_fb() {
	[ $((16#${V[FBV]})) -eq $((16#${V[FB]})) ] || return 1
	fb_forms
}

# The modes the display probes may find on VP0 (board::nanopc_t6_display::
# MODES; t6_cold programs one of them): VP0's four timing words, the HDMI
# controller's video monitor words 0-5 (the dumps of 2026-11-12 and
# 2026-11-23) and the pixel clock in kHz. display_mode picks one by the
# timing words the record's "found VP0 timing" line names (the first when
# it names none of them), cold_mode by the line of the record that names the
# cold chain's mode; display_pclk then checks the clock against it.
MODE_1024X768=(1024x768 '0x05400088 0x01280528 0x03260006 0x00230323'
	'0x00880018 0x014000a0 0x05400400 0x00060003 0x0026001d 0x03260300' 65000)
MODE_1920X1080=(1920x1080 '0x0898002c 0x00c00840 0x04650005 0x00290461'
	'0x002c0058 0x01180094 0x08980780 0x00050004 0x002d0024 0x04650438' 148500)
display_mode() { # <probe>: sets M_NAME, M_TIMING, M_MONITOR, M_KHZ
	local l m=("${MODE_1024X768[@]}")
	for l in "${LINES[@]}"; do
		if [[ $l == "$1: found VP0 timing ${MODE_1920X1080[1]} "* ]]; then
			m=("${MODE_1920X1080[@]}")
			break
		fi
	done
	M_NAME=${m[0]} M_TIMING=${m[1]} M_MONITOR=${m[2]} M_KHZ=${m[3]}
}
# The cold chain's mode is the build's (t6_cold: T6_COLD_MODE, printed on
# its "mode" line; the board layer: CONFIG_YAKOGL_BOARD_NANOPC_T6_COLD_
# 1920X1080, printed on its "first show" line): the second mode when a line
# of the record matches the ERE given, which names it, else the first. A
# t6_cold record without the line is of a build before the option, which had
# only the first mode.
cold_mode() { # <ERE of the line that names 1920x1080>: sets M_NAME, M_TIMING, M_MONITOR, M_KHZ
	local m=("${MODE_1024X768[@]}")
	if seen_line "$1"; then
		m=("${MODE_1920X1080[@]}")
	fi
	M_NAME=${m[0]} M_TIMING=${m[1]} M_MONITOR=${m[2]} M_KHZ=${m[3]}
}

# the pixel clock (decimal kHz) within 0.5 % of the mode's
display_pclk() {
	[[ ${V[PCLK]} =~ ^[0-9]+$ ]] && (((10#${V[PCLK]} - M_KHZ) * 200 <= M_KHZ && (M_KHZ - 10#${V[PCLK]}) * 200 <= M_KHZ))
}

# the HDPTX PHY0 GRF STATUS has PLL_LOCK_DONE, PHY_CLK_RDY and PHY_RDY
display_phy() { (((16#${V[PHY]} & 0xe) == 0xe)); }

# the controller's clock monitor reads locked (CMU_STATUS & 0x3f = 0x15)
display_cmu() { (((16#${V[CMU]} & 0x3f) == 0x15)); }

# t6_cold's stage names (soc::rk3588_display_chain::stage), by number
COLD_STAGES=(none START POWER GRF PHY DCLK CONTROLLER VOP VIDEO)

# The cold chain's lines (the drivers crate:
# driver/rust/src/board/nanopc_t6_display_cold.rs and
# driver/rust/src/soc/rk3588_display_chain.rs), the same for t6_cold and
# for a GL image whose first show is the cold chain.
#
# table_cold_stages <last>: what the chain found before it wrote, then its
# stages 1 to <last>; no stage may fail.
table_cold_stages() {
	local s last=$1
	e 't6 display: before: PD_VOP PWR 0x{x8} STATUS 0x{x8} IDLE_REQ 0x{x8} IDLE_ACK 0x{x8} IDLE_ST 0x{x8} REPAIR 0x{x8}'
	e 't6 display: before: PD_VOP powered {d} usable {d}, PD_VO1 powered {d} usable {d} (IDLE_REQ 0x{x8})'
	e 't6 display: before: vop {s}' '^t6 display: before: vop '
	e 't6 display: before: hdmi-tx0 {s}' '^t6 display: before: hdmi-tx0 '
	e 't6 display: before: hdptx0 {s}' '^t6 display: before: hdptx0 '
	e 't6 display: before: CLKSEL_CON(112) 0x{x8} (DCLK_VOP0 mux {d}), {s}'
	e 't6 display: stage 1 START' '^t6 display: stage 1 '
	e 't6 display: found VOP {s} DSP_CTRL 0x{x} 0x{x} 0x{x} 0x{x}, PHY STATUS 0x{x}' '^t6 display: found VOP '
	for ((s = 2; s <= last; s++)); do
		e "t6 display: stage $s ${COLD_STAGES[s]}" "^t6 display: stage $s "
	done
	never '^t6 display: stage [0-9]+ [A-Z_]+ failed: '
}

# table_cold_report [hpd-any]: the lines of a chain that ran to the end, in
# the mode M_NAME (cold_mode) on the picture at FB (fb_forms). The VIDEO
# line's hot-plug value is 1; with hpd-any (t6_cold on the U-Boot route) 0
# or 1 (hook cold_hpd).
table_cold_report() {
	local hpd=1 hook=
	if [ "${1:-}" = hpd-any ]; then hpd='{@VHPD}' hook=cold_hpd; fi
	e "t6 display: up, $M_NAME at 0x{=FBX}, PHY lock {d} us, CMU 0x{x}" '^t6 display: up, '
	e 't6 display: START: running 0x{x}, stopped 0x{x}, no pixel clock 0x{x}, PHY powered off {d}'
	e 't6 display: POWER: ACLK_VOP set {d}, PD_VOP was on {d} waited {d}/{d}/{d} us, PD_VO1 was on {d} waited {d}/{d}/{d} us'
	e 't6 display: PHY: locked after {d} us, CON0 0x{x8} STATUS 0x{@PHY}' '' display_phy
	e 't6 display: CONTROLLER: CORE_ID 0x48515458 VER_NUMBER 0x{x8} VER_TYPE 0x{x8} CONFIG 0x{x8}'
	e 't6 display: VOP: VERSION_INFO 0x40176786 SYS_PD_CTRL 0x{x8} -> 0x{x8}, vop_mmu STATUS 0x{x8} 0x{x8} -> 0x{x8} 0x{x8}'
	e 't6 display: VOP: overlay OVL_LAYER_SEL 0x{@OLS} OVL_PORT_SEL 0x{@OPS}, in force after {d} us'
	e "t6 display: VIDEO: frame start 1 underflow 0 bus error 0 0, YRGB_MST 0x{=FB8}, REG_CFG_DONE 0x{x8}, CMU_STATUS 0x{x8}, HPD $hpd" \
		'' "$hook"
}

# the chain's hot-plug value is a bit: 0 or 1
cold_hpd() { [[ ${V[VHPD]} =~ ^[01]$ ]]; }

# picture_timing <probe>: the hold the record names (HOLD_S, from the
# probe's "holding the picture for N s" line; 30 without one) and the
# watchdog's lifetime (LIFE_S, from the yakogl-wdt line; 60 without one).
# Up to 4 digits each: the lifetime's Kconfig range ends at 3600 s, so a
# longer number is not a build's, and the line it is on differs.
picture_timing() {
	local l hre="^$1: holding the picture for ([0-9]{1,4}) s: " lre='^yakogl-wdt: .*; lifetime_s ([0-9]{1,4});'
	HOLD_S=30 LIFE_S=60
	for l in "${LINES[@]}"; do
		if [[ $l =~ $hre ]]; then
			HOLD_S=$((10#${BASH_REMATCH[1]}))
			break
		fi
	done
	for l in "${LINES[@]}"; do
		if [[ $l =~ $lre ]]; then
			LIFE_S=$((10#${BASH_REMATCH[1]}))
			break
		fi
	done
}

# the hold fits the build's rules
# (tools/probes/nanopc_t6/common/t6_picture.c): a multiple of 10, at least 30,
# and ended 10 s before the watchdog's lifetime at least
picture_hold_fits() { ((HOLD_S % 10 == 0 && HOLD_S >= 30 && HOLD_S + 10 < LIFE_S)); }

# table_picture_status <probe> [any]: the hold and the read-backs after it,
# as tools/probes/nanopc_t6/common/t6_picture.c prints them for both display
# probes.
table_picture_status() {
	local p=$1
	# the hold of picture_timing, a line every 10 s; one after them is
	# judged after the table (HELD_PROBE)
	e "$p: holding the picture for $HOLD_S s: red top left, green top right, blue bottom left, yellow bottom right, white 1-pixel border" \
		'' picture_hold_fits
	local i
	for ((i = 10; i <= HOLD_S; i += 10)); do
		e "$p: held $i s"
	done
	HELD_PROBE=$p
	table_read_back "$@"
}

# table_read_back <tag> [any]: the section 5 read-backs over a picture that
# is up, as the board glue prints them (t6_display_read_back, nanopc_t6.c's
# library) for the display probes after their hold and for the board layer
# at the end of a run, in the mode M_* (display_mode, cold_mode). The status
# must read back the buffer (FB8) and the overlay selects that were written
# (OLS, OPS: otherwise Esmart0 may be outside VP0's layers and the screen
# shows only the background); with "any" the selects are checked for form
# only (a run whose record does not print what it wrote). HPD 1 there is
# the proof of a connected display.
table_read_back() {
	local p=$1 ops='{=OPS}' ols='{=OLS}'
	if [ "${2:-}" = any ]; then ops='{x8}' ols='{x8}'; fi
	e "$p: frame check over 100 ms: frame start 1, underflow 0, bus error 0 0, VP0 INT_RAW_STATUS 0x{x8}"
	e "$p: 60 frames in {d} us: {d} mHz, pixel clock {@PCLK} kHz" "^$p: ([0-9]+ frames in|no frame timed) " display_pclk
	local t
	read -ra t <<<"$M_TIMING"
	e "$p: VOP VERSION_INFO 0x40176786 SYS_PD_CTRL 0x{x8} REG_CFG_DONE 0x{x8} DSP_IF_EN 0x{x8} DSP_CTRL 0x0000000f HTOTAL_HS_END ${t[0]} VTOTAL_VS_END ${t[2]}"
	e "$p: VOP OVL_PORT_SEL 0x$ops OVL_LAYER_SEL 0x$ols Esmart0 REGION0_CTRL 0x00000001 YRGB_MST 0x{=FB8} VIR 0x00000400 INT_RAW_STATUS 0x{x8} SYS0 0x{x8} SYS1 0x{x8}"
	e "$p: HPD 1 (SOC_STATUS1 0x{x8}), PHY0 GRF STATUS 0x{@PHY}" '' display_phy
	e "$p: HDMI0 CMU_STATUS 0x{@CMU} VIDQPCLK_FREQ {d} LINKQPCLK_FREQ {d}" '' display_cmu
	e "$p: HDMI0 VIDEO_MONITOR_STATUS0-6 $M_MONITOR 0x{x8}"
}

# Step D2, tools/probes/nanopc_t6/t6_display/src/main.c on the success path
# (driver/docs/nanopc-t6-display.md, section 2 route (a), section 5). Pinned:
# what the adopt requires (VERSION_INFO, VP0's DSP_CTRL and the timing
# words of 1024x768@60 or 1920x1080@60, display_mode, Esmart0 off as
# found), what it writes (the buffer's address,
# stride 4096, REGION0_CTRL 1, VIR 0x400, and the overlay selects of the
# "overlay:" line, which the "shown:" line and the status after the hold
# must read back: otherwise Esmart0 may be outside VP0's layers and the
# screen shows only the background), the frame check (a frame start, no
# underflow, no bus error), HPD, and the controller's video monitor words of
# the mode (the board dumps of 2026-11-12 and 2026-11-23). The buffer is the
# probe's 1024x768 in either mode. Linux's other words as found, the
# overlay values written (they follow Linux's selects), the IOMMU status and the timing of
# the waits are tokens; the pixel clock, the PHY status and the CMU status
# are checked by hooks. What the display shows only a person can say.
table_t6_display() {
	display_mode t6_display
	picture_timing t6_display
	table_boot "$LIFE_S"
	e 't6_display: build {s}'
	e "t6_display: WDT0 period 22369 ms, fed until $((LIFE_S * 1000)) ms of uptime"
	e 't6_display: frame buffer 0x{@FBV} at PA 0x{@FB}, 1024x768 XRGB8888 stride 4096, pattern rc 0, clean rc 0' '' display_fb
	e 't6_display: found PD_VOP PWR 0x{x8} STATUS 0x{x8} IDLE_REQ 0x{x8} IDLE_ACK 0x{x8} IDLE_ST 0x{x8} REPAIR 0x{x8} CLKGATE_CON(52) 0x{x8}'
	e 't6_display: found VERSION_INFO 0x40176786 DSP_CTRL 0x0000000f 0x{x8} 0x{x8} 0x{x8} DSP_IF_EN 0x{x8} SYS_PD_CTRL 0x{x8}'
	e "t6_display: found VP0 timing $M_TIMING OVL_LAYER_SEL 0x{x8} OVL_PORT_SEL 0x{x8}"
	e 't6_display: found Cluster0 0x{x8} 0x{x8} Esmart0 0x00000000 vop_mmu STATUS 0x{x8} 0x{x8} DTE_ADDR 0x{x8} 0x{x8}'
	e 't6_display: take-over: running ports 0x{x}, windows off 0x{x}'
	e 't6_display: vop_mmu: STATUS 0x{x8} 0x{x8} after paging off, stall time-out {d}'
	e 't6_display: overlay: OVL_LAYER_SEL 0x{@OLS} OVL_PORT_SEL 0x{@OPS} written, in force after {d} us'
	e 't6_display: window: Esmart0 on 0x{=FB8} stride 4096; REG_CFG_DONE 0x{x8} after the write, 0x{x8} after the frame start ({d} us)'
	e 't6_display: shown: YRGB_MST 0x{=FB8} REGION0_CTRL 0x00000001 OVL_PORT_SEL 0x{=OPS} OVL_LAYER_SEL 0x{=OLS}'
	e 't6_display: adopt rc 0 stop 0 (none), refusal 0, index 0, detail 0x00000000' 't6_display: adopt rc'
	table_picture_status t6_display
	e 't6_display: PASS: Esmart0 of VP0 shows 0x{=FB8}, frames run, no underflow, no bus error' 't6_display: (PASS|FAIL)'
	table_reset t6_display
}

# Step D8, tools/probes/nanopc_t6/t6_cold/src/main.c, after a normal kexec
# (driver/docs/nanopc-t6-display.md, section 2 route (c), sections 5 and 7).
# The stop the image was built with (its "options:" line, T6_COLD_STOP_AFTER)
# chooses the lines: every run has the reads before the chain (form only:
# what Linux's shutdown left is recorded, not predicted) and one line per
# stage up to the stop, in order; each stage's line comes before its first
# access. The mode the image was built with (its "mode" line, T6_COLD_MODE;
# cold_mode) chooses the values: the size on the chain's "up" line, VP0's
# timing words, the pixel clock and the controller's monitor words are that
# mode's, so a build that says one mode and programs the other differs. The
# picture is 1024x768 in both modes (the frame buffer line, REGION0_VIR).
# The chain's VIDEO line has HPD 1 on the kexec route and HPD 0 or 1 on the
# U-Boot route (T6_ROUTE=uboot): there the display of the rig takes its
# power from the board's 5 V, which the image switches on only some 60 ms
# before the chain ends, and the chain does not wait for hot-plug (a fixed
# mode needs no EDID). The read-backs after the hold require HPD 1 on both
# routes: that line proves a connected display.
# A record without the chain's rc line ends in a hang or a reset: an
# "ends" line names where, the last stage line printed or, before the
# first one, the reads before the chain (and the last of them). A run to
# the end has the chain's
# report (CORE_ID, VERSION_INFO, the video check pinned; the overlay
# selects captured), its rc 0, the hold, the read-backs as t6_display's and
# PASS. A run stopped as asked has the stop line, its rc with error 1, then,
# when the picture is up (a stop after VOP or VIDEO), the hold and the
# read-backs, and STOPPED in place of PASS. A failed stage's line never
# passes. What the display shows only a person can say.
table_t6_cold() {
	cold_mode "^t6_cold: mode ${MODE_1920X1080[0]}\$"
	picture_timing t6_cold
	table_boot "$LIFE_S"
	local n=0 l re='^t6_cold: options: power-cycle 1, force-cold [01], stop after ([0-8]) '
	for l in "${LINES[@]}"; do
		if [[ $l =~ $re ]]; then
			n=${BASH_REMATCH[1]}
			break
		fi
	done
	local last=$n name=${COLD_STAGES[$n]}
	[ "$n" != 0 ] || last=8
	CHAIN_RC='t6_cold: chain rc'
	e 't6_cold: build {s}'
	e "t6_cold: WDT0 period 22369 ms, fed until $((LIFE_S * 1000)) ms of uptime"
	if [ "$n" = 0 ]; then
		e 't6_cold: options: power-cycle 1, force-cold {d}, stop after 0 (run to the end)'
	else
		e "t6_cold: options: power-cycle 1, force-cold {d}, stop after $n ($name)"
	fi
	# a build before T6_COLD_MODE prints no mode line (cold_mode)
	if seen_line '^t6_cold: mode '; then
		e "t6_cold: mode $M_NAME" '^t6_cold: mode '
	fi
	e 't6_cold: frame buffer 0x{@FBV} at PA 0x{@FB}, 1024x768 XRGB8888 stride 4096, pattern rc 0, clean rc 0' '' display_fb
	table_cold_stages "$last"
	if [ "$n" = 0 ]; then
		if [ "$ROUTE" = uboot ]; then table_cold_report hpd-any; else table_cold_report; fi
		e 't6_cold: chain rc 0 in {d} ms: stage 0 (none), error 0 (none), refusal 0, index 0, detail 0x00000000' 't6_cold: chain rc'
		table_picture_status t6_cold
		e 't6_cold: PASS: Esmart0 of VP0 shows 0x{=FB8}, frames run, no underflow, no bus error' 't6_cold: (PASS|FAIL|STOPPED)'
	else
		e "t6 display: stopped after stage $n $name as asked"
		e "t6_cold: chain rc {d} in {d} ms: stage $n ($name), error 1 (stopped as asked), refusal 0, index 0, detail 0x00000000" 't6_cold: chain rc'
		if [ "$n" -ge 7 ]; then
			# the picture is up, but the chain's report (its overlay
			# line) is printed only by a run to the end
			table_picture_status t6_cold any
			e "t6_cold: STOPPED: after stage $n ($name) as asked" 't6_cold: (PASS|FAIL|STOPPED)'
		else
			e "t6_cold: STOPPED: after stage $n ($name) as asked, nothing scans out" 't6_cold: (PASS|FAIL|STOPPED)'
		fi
	fi
	table_reset t6_cold
}

# the target's counts (printed in decimal) add up to the pixels read
z4_pixels() {
	local k
	for k in R B F O P; do [[ ${V[$k]} =~ ^[0-9]+$ ]] || return 1; done
	(( 10#${V[R]} + 10#${V[B]} + 10#${V[F]} + 10#${V[O]} == 10#${V[P]} ))
}

# tools/probes/nanopc_t6/t6_submit/src/main.c: Z3's lines as t6_fw's, then
# yd_t6_submit's record (SubmitUp, 432 bytes) in eleven lines, %016llx for the
# 64-bit words, %08x for the 32-bit words, %u for counts. The predicted values
# are the_generated_frame_s_record_is_as_predicted's, over the MCU model; the
# ones the first board run measured are pinned from it. A stopped run prints its record too (the
# fields after the stop at 0) and "t6_submit: FAIL: Z4 step N (name)".
table_t6_submit() {
	table_boot
	table_fw_image t6_submit
	table_z3_record t6_submit
	# Z1 stopped (Z3's step 3): its record follows the Z3 stop line
	if seen_line '^t6_submit: Z3: rc -?[0-9]+ step 3,'; then table_z1_stop t6_submit; fi
	e 't6_submit: Z4a: step 0 refusal 0 detail 0x0000000000000000' 't6_submit: Z4a:'
	e 't6_submit: Z4b: AS_PRESENT 0x000000ff L2_FEATURES 0x07120306 as0_tables_used {d} vm_tables_used 10 suspend_size 25600 protm_suspend_size 25600' 't6_submit: Z4b:'
	e 't6_submit: Z4c: heap ctx 0x0000800000015000 chunk 0x0000800000a00000 chunk_size 2097152 stride 64' 't6_submit: Z4c:'
	e 't6_submit: Z4d: CSG0 req 0x00000011 ack 0x00000011 CS0 req 0x00000511 ack 0x00000011, acked in {d}/{d} us' 't6_submit: Z4d:'
	# extract: the firmware publishes it after the stream's seqno (issue
	# #4515: the first run read 0 at the wait's end). Its value there
	# depends on a race between the wait's last look and the firmware's
	# publish, so it is checked for form only
	e 't6_submit: Z4e: insert 0x0000000000000080 extract 0x{x16} seqno 0x0000000000000001 sync_status 0x00000000, wait {d} us' 't6_submit: Z4e:'
	# sync_updates (Z4f) and cleared (Z4g) move with when the firmware
	# raises CSG_SYNC_UPDATE and CSG_IDLE against the wait's looks: the
	# first run read 0 and 268435456 1 0, the second 1 and 536870912 1 0.
	# Form only
	e 't6_submit: Z4f: latest_flush 0x{x8} sync_updates {d} status_cmd_ptr 0x0000000000000000 info 0x0000000000000000' 't6_submit: Z4f:'
	e 't6_submit: Z4g: stop {d} us refusal 0, terminate {d} us refusal 0, cleared {d} {d} {d}' 't6_submit: Z4g:'
	e 't6_submit: Z4h: target red {@R} blue {@B} fill {@F} other {@O} of {@P} pixels' 't6_submit: Z4h:' z4_pixels
	e 't6_submit: Z4i: frame digest 0xa4db81a9d39bfdcc' 't6_submit: Z4i:'
	# sched::drained and extract after the group's end, as the second run
	# measured them: the drain not refused, extract at insert (0x80) after
	# it and after the end, CS 0's ack unchanged. The events the drain
	# acknowledged are the ones the wait left (the second run: none; the
	# model: one sync update and one cs_irq): form only
	e 't6_submit: Z4j: drain {d} us refusal 0 extract 0x0000000000000080 sync_updates {d} cs_ack 0x00000011 cs_irq_acks {d} idle_acks {d}' 't6_submit: Z4j:'
	e 't6_submit: Z4k: extract after the end 0x0000000000000080' 't6_submit: Z4k:'
	e 't6_submit: PASS' 't6_submit: (PASS|FAIL)'
	table_reset t6_submit
}

# ---- triangle ---------------------------------------------------------------
# examples/triangle (examples/triangle/src/main.c,
# examples/triangle/check/src/lib.rs) on the board layer
# (driver/zephyr/lib/board/nanopc_t6/board_nanopc_t6.c,
# driver/zephyr/lib/board/common/board.c): the first GL image judged here.
# A PASS says:
#  - the window came up at the size the scene asks for, and GL names the GPU;
#  - the first show put the window on the screen: by the cold chain when no
#    picture was left running (the kexec route and U-Boot: the adopt stops
#    at PD_VOP off, a gated clock or VP0 in STANDBY, having written
#    nothing), else by the adopt of the picture Linux left (kexec --crash);
#  - the check read every pixel of the window back: none wrong, the three
#    counts add up to the window, the guard rows untouched, glReadPixels
#    equal to memory;
#  - the PICTURE record carries the words of the picture line;
#  - no draw was refused, and the run ended by the board's own reset after
#    the hold of a passed run (60 s or longer, triangle_hold), with the
#    record screen up;
#  - after the hold the read-backs of section 5 (table_read_back under the
#    tag board): the picture still runs on the window, and HPD 1. Required
#    with T6_ROUTE=uboot, where the chain's VIDEO line may read HPD 0.
# The progress records ("yk-record: 594b05..", one per stage of main.c) are
# not judged: they are for a run that left no console.

# the adopt's stops after which the board starts cold (no_picture() of
# nanopc_t6_display_cold.rs): 1 PD_VOP, 2 a clock, 4 STANDBY
triangle_stop() { [[ ${V[STOP]} =~ ^[124]$ ]]; }

# the hold of a passed run (board_finish, CONFIG_YAKOGL_BOARD_HOLD_S): 60 s
# by default and longer when the image is built so (the U-Boot route's
# display that boots with the board); a failed run's 40 s differs. That it
# fits the watchdog's lifetime the run-over line says: a hold that does not
# ends at WDT0's reset, without that line.
triangle_hold() { [[ ${V[HOLD]} =~ ^[0-9]{1,4}$ ]] && ((10#${V[HOLD]} >= 60)); }

# the three counts are decimal and add up to the 1024x600 window
triangle_pixels() {
	local k
	for k in TI TO TE; do
		[[ ${V[$k]} =~ ^[0-9]+$ ]] || return 1
	done
	((10#${V[TI]} + 10#${V[TO]} + 10#${V[TE]} == 614400))
}

# what the adopt found, as t6_display_record.c prints it on both routes
table_triangle_found() {
	e 'board: found PD_VOP PWR 0x{x8} STATUS 0x{x8} IDLE_REQ 0x{x8} IDLE_ACK 0x{x8} IDLE_ST 0x{x8} REPAIR 0x{x8} CLKGATE_CON(52) 0x{x8}'
	e 'board: found VERSION_INFO 0x{x8} DSP_CTRL 0x{x8} 0x{x8} 0x{x8} 0x{x8} DSP_IF_EN 0x{x8} SYS_PD_CTRL 0x{x8}'
	e 'board: found VP0 timing 0x{x8} 0x{x8} 0x{x8} 0x{x8} OVL_LAYER_SEL 0x{x8} OVL_PORT_SEL 0x{x8}'
	e 'board: found Cluster0 0x{x8} 0x{x8} Esmart0 0x{x8} vop_mmu STATUS 0x{x8} 0x{x8} DTE_ADDR 0x{x8} 0x{x8}'
}

# the first show by the cold chain: the chain's own lines, then the board's
# (the adopt that found no picture, the mode, the chain's rc)
table_triangle_cold() {
	if seen_line '^t6 display: first show: no picture to adopt '; then
		CHAIN_RC='board: chain rc'
	fi
	e 't6 display: first show: no picture to adopt (stop {@STOP}), cold start' '' triangle_stop
	table_cold_stages 8
	if [ "$ROUTE" = uboot ]; then table_cold_report hpd-any; else table_cold_report; fi
	table_triangle_found
	e 'board: adopt rc -19 stop {=STOP} ({s}), refusal 0, index {d}, detail 0x{x8}' '^board: adopt rc '
	e "board: first show: no picture was left running: cold start at $M_NAME, rc 0" '^board: first show: '
	e 'board: chain rc 0 in {d} ms: stage 0 (none), error 0 (none), refusal 0, index 0, detail 0x00000000' '^board: chain rc '
}

# the first show by the adopt: the window is on Esmart0 and reads back
table_triangle_adopt() {
	table_triangle_found
	e 'board: take-over: running ports 0x{x}, windows off 0x{x}'
	e 'board: vop_mmu: STATUS 0x{x8} 0x{x8} after paging off, stall time-out 0'
	e 'board: overlay: OVL_LAYER_SEL 0x{@OLS} OVL_PORT_SEL 0x{@OPS} written, in force after {d} us'
	e 'board: window: Esmart0 on 0x{=FB8} stride 4096; REG_CFG_DONE 0x{x8} after the write, 0x{x8} after the frame start ({d} us)'
	e 'board: shown: YRGB_MST 0x{=FB8} REGION0_CTRL 0x00000001 OVL_PORT_SEL 0x{=OPS} OVL_LAYER_SEL 0x{=OLS}'
	e 'board: adopt rc 0 stop 0 (none), refusal 0, index 0, detail 0x00000000' '^board: adopt rc '
	e 'board: first show: a picture was left running: adopt, rc 0' '^board: first show: '
}

table_triangle() {
	local adopt=0
	if seen_line '^board: first show: a picture was left running: '; then adopt=1; fi
	# the mode: the one the adopt found (its "found VP0 timing" line), or
	# the cold start's, which the board's first-show line names
	if [ "$adopt" = 1 ]; then
		display_mode board
	else
		cold_mode "^board: first show: no picture was left running: cold start at ${MODE_1920X1080[0]},"
	fi
	table_boot 300 20
	e 'sample: build tree={s}'
	e "t6: CSF firmware {d} bytes embedded, built from a file with sha256 {x} (mkmalifw.sh's digest, not computed at run time)"
	e 'triangle: OpenGL ES 2.0 through YakoGL, 1024x600 window' '^triangle: OpenGL ES '
	e 'triangle: window 1024x600 at phys 0x{@FB}, format 0x2, 8 guard rows' '^triangle: window [0-9]+x[0-9]+ at ' fb_forms
	e 'triangle: GL_RENDERER Arm Mali-G610 (YakoGL), GL_VERSION OpenGL ES 2.0 YakoGL' '^triangle: GL_RENDERER '
	e 'triangle: compile + link {d} ms; a_pos at {d}, a_color at {d}'
	e 'triangle: frame {d} ms'
	never '^triangle: board_show = '
	if [ "$adopt" = 1 ]; then
		table_triangle_adopt
	else
		table_triangle_cold
	fi
	e 'triangle: window 1024x600: 614400 pixels = {@TI} inside + {@TO} outside + {@TE} edge (band 1 px)' '^triangle: window [0-9]+x[0-9]+: ' triangle_pixels
	e 'triangle:   inside wrong 0 (largest channel diff {d}, tolerance 3)'
	e 'triangle:   outside wrong 0, edge wrong 0 (edge drawn {d})'
	e 'triangle:   guard rows: 0 of 8192 pixels changed'
	e 'triangle:   glReadPixels against memory: 0 of {d} points differ'
	e 'triangle: picture: centre 0x{@PC}, column crc 0x{@CRC} (19 samples), size 0x04000258'
	e 'triangle: check PASS (every pixel read back)' '^triangle: check (PASS|FAIL)'
	e 'yk-record: 594b04{x} {=PC} {=CRC} 04000258' '^yk-record: 594b04'
	e 'yakogl: draws refused 0'
	e 'triangle: PASS' '^triangle: (PASS|FAIL)'
	e 'board: holding {@HOLD} s, then the reset' '^board: holding ' triangle_hold
	e 'board: screen state 1, {d} flips'
	# the read-backs after the hold (board_nanopc_t6.c, read_back): on the
	# U-Boot route the proof of a connected display, which the chain's
	# VIDEO line there is not; on the kexec route judged when the record
	# has them (an image before them has none, and the chain's HPD 1 is
	# that route's proof)
	if [ "$ROUTE" = uboot ] || seen_line '^board: (frame check over|no read-backs) '; then
		table_read_back board
	fi
	e 'board: the record screen stays 20 s' '^board: (the record screen stays|no record screen)'
	never '^board: fatal error '
	e 't6: board: run over: PSCI SYSTEM_RESET at {d} ms ({d} feeds)'
}

# ---- gl_test and glmark2 ------------------------------------------------------
# The samples' own result lines, from their start line to the board's reset
# line, and no line of a fault: no early banner and no table_boot, because
# the result region starts after the banner and does not keep every boot
# line. A run that hangs is reset by WDT0 and has no reset line; one that
# stops anywhere before its end misses the lines after it. Lines the region
# lost are its header's count, which the caller must have read as 0.
table_no_fault() {
	never '^board: fatal error '
	never '^E: >>> ZEPHYR FATAL ERROR '
	never '^t6: feeding stopped at '
	never '^t6: (CNTFRQ_EL0 0|WDT0 arming FAILED)'
}

# every case of the set or list passed, and at least one ran
gl_test_all_passed() { [[ ${V[P]} =~ ^[0-9]+$ ]] && ((10#${V[P]} > 0)) && [ "${V[P]}" = "${V[T]}" ]; }

# driver/tools/pvrlab/gl_test.c on driver/samples/zephyr/gl_test/src/
# main_mali.c. The regression set (case 7) and a list (case -1) end in the
# runner's "all:" line; one case run alone prints its own line only.
table_gl_test() {
	local l n= re='^gl_test: start \(case=([0-9]+) '
	for l in "${LINES[@]}"; do
		if [[ $l =~ $re ]]; then
			n=${BASH_REMATCH[1]}
			break
		fi
	done
	e 't6_gl_test: build {s}'
	e 'gl_test: start (case={d} pretransform={d} ppp_ctrl=0x{x} debug={d} no_coalesce={d})'
	if [ -n "$n" ] && [ "$n" != 7 ]; then
		e "gl_test: case $n {s}: PASS" "^gl_test: case $n .*: (PASS|FAIL|TIMEOUT|SKIP)"
	else
		e 'gl_test: all: 0 of {@T} cases failed ({@P} passed; 0 timed out; {s}' '^gl_test: all: ' gl_test_all_passed
	fi
	never '^gl_test: case [0-9]+ .*: (FAIL|TIMEOUT)$'
	e 'gl_test: OK (rc=0)' '^gl_test: (OK|FAILED) '
	table_reset gl_test
	table_no_fault
}

# the score is not 0, a scene ran, and each scene that ran left its
# glmark2-frame line
glmark2_scenes() {
	local l n=0
	[[ ${V[SC]} =~ ^[0-9]+$ && ${V[RAN]} =~ ^[0-9]+$ ]] || return 1
	for l in "${LINES[@]}"; do
		if [[ $l == 'glmark2-frame: '* ]]; then n=$((n + 1)); fi
	done
	((10#${V[SC]} > 0 && 10#${V[RAN]} > 0 && 10#${V[RAN]} == n))
}

# driver/samples/zephyr/glmark2 on the board layer: the end block
# (board::glmark2_list), board_finish's PASS (no scene failed, no GPU reset)
# and the board's reset line.
table_glmark2() {
	e 'glmark2: upstream {s}, size {s}, args {s}'
	e 'glmark2: score {@SC}: {@RAN} scenes ran, 0 failed, {d} unsupported ({d} list entries)' '^glmark2: score ' glmark2_scenes
	e 'glmark2: {d}x{d}{s}, GPU resets 0, GL errors recorded {d}' '^glmark2: [0-9]+x[0-9]+'
	e 'glmark2: PASS' '^glmark2: (PASS|FAIL)'
	e 't6: board: run over: PSCI SYSTEM_RESET at {d} ms ({d} feeds)'
	table_no_fault
}

case "$PROBE" in
t6_hello | t6_gpu | t6_mmu | t6_fw | t6_submit | t6_display | t6_cold | triangle | gl_test | glmark2) "table_$PROBE" ;;
*) usage ;;
esac

# ---- the templates ----------------------------------------------------------
ere_quote() { printf '%s' "$1" | sed 's/[][\.*^$+?(){}|]/\\&/g'; }

# to_ere <template>: sets RE (the ERE, with one group per {@NAME}), CAPS
# (those names), SHOW (the template with each {=NAME} filled in) and LEAD
# (the text before the first token or value).
to_ere() {
	local t=$1 lit tok val
	RE= SHOW= CAPS=() LEAD=
	local first=1
	while [ -n "$t" ]; do
		if [[ $t == *'{'* ]]; then
			lit=${t%%\{*}
			t=${t#*\{}
			tok=${t%%\}*}
			t=${t#*\}}
		else
			lit=$t tok= t=
		fi
		RE+=$(ere_quote "$lit")
		SHOW+=$lit
		# the leading text, up to the first value: a line that has it but
		# other values is "differs", not "missing"
		[ "$first" = 0 ] || LEAD=$(printf '%s' "$lit" | sed -E 's/ (0x|[0-9]).*//')
		[ -n "$tok" ] || continue
		first=0
		case "$tok" in
		x8) RE+='[0-9a-f]{8}' SHOW+="{$tok}" ;;
		x16) RE+='[0-9a-f]{16}' SHOW+="{$tok}" ;;
		x) RE+='[0-9a-f]+' SHOW+="{$tok}" ;;
		d) RE+='-?[0-9]+' SHOW+="{$tok}" ;;
		s) RE+='.+' SHOW+="{$tok}" ;;
		@*) RE+='([0-9a-f]+)' SHOW+="{$tok}"; CAPS+=("${tok#@}") ;;
		=*)
			val=${V[${tok#=}]:-}
			if [ -n "$val" ]; then
				RE+=$(ere_quote "$val") SHOW+=$val
			else
				RE+='<unknown>' SHOW+="<${tok#=} unknown>"
			fi
			;;
		*) echo "t6-verdict.sh: bad token {$tok} in the $PROBE table" >&2; exit 2 ;;
		esac
	done
}

cur=0 bad=0 total=${#TPL[@]}
for ((i = 0; i < total; i++)); do
	to_ere "${TPL[i]}"
	pfx=${PFX[i]}
	[ -n "$pfx" ] || pfx=$(ere_quote "$LEAD")
	found=-1
	for ((j = cur; j < ${#LINES[@]}; j++)); do
		if [[ ${LINES[j]} =~ $pfx ]]; then
			found=$j
			break
		fi
	done
	if [ "$found" -lt 0 ]; then
		printf 'missing  expected "%s"; seen nothing after line %d\n' "$SHOW" "$cur"
		bad=$((bad + 1))
		continue
	fi
	seen=${LINES[found]}
	cur=$((found + 1))
	ok=0
	if [[ $seen =~ $RE$ ]]; then
		ok=1
		for ((k = 0; k < ${#CAPS[@]}; k++)); do
			V[${CAPS[k]}]=${BASH_REMATCH[k + 1]}
		done
		[ -z "${HOOK[i]}" ] || "${HOOK[i]}" || ok=0
	fi
	if [ "$ok" = 1 ]; then
		printf 'ok       expected "%s"; seen "%s" (line %d)\n' "$SHOW" "$seen" "$cur"
	else
		printf 'differs  expected "%s"; seen "%s" (line %d)\n' "$SHOW" "$seen" "$cur"
		bad=$((bad + 1))
	fi
done

# kexec: a T6:G line says the entry found the MMU or a cache on, which a
# kexec entry never does (or the record is of a go run): a differing line
if [ "$ROUTE" = kexec ]; then
	for ((j = 0; j < ${#LINES[@]}; j++)); do
		if [[ ${LINES[j]} == "T6:G "* ]]; then
			printf 'differs  expected no T6:G line on the kexec route; seen "%s" (line %d)\n' "${LINES[j]}" $((j + 1))
			bad=$((bad + 1))
		fi
	done
fi

# A record that started the cold chain (CHAIN_RC, set by its table) and has
# no rc line of the chain stopped inside it (a hang, then WDT0's reset):
# name where, as the stage lines tell it. Every such record already fails
# on its missing lines; this line is not counted, it says which stage to
# look at.
if [ -n "$CHAIN_RC" ] && ! seen_line "^$CHAIN_RC "; then
	where='before the drivers crate printed anything'
	for l in "${LINES[@]}"; do
		if [[ $l == 't6 display: before: '* ]]; then
			where="the reads before the chain, after \"$l\""
		elif [[ $l =~ ^t6\ display:\ stage\ ([0-9]+)\ ([A-Z_]+)$ ]]; then
			where="stage ${BASH_REMATCH[1]} ${BASH_REMATCH[2]}"
		fi
	done
	printf 'ends     no "%s" line: the run stopped inside %s\n' "$CHAIN_RC" "$where"
fi

# t6_fw, t6_submit: the stop line of a run that did not reach the end (the
# stop, the refusal and what it was about) is a differing line too
if [ "$PROBE" = t6_fw ] || [ "$PROBE" = t6_submit ]; then
	for ((j = 0; j < ${#LINES[@]}; j++)); do
		if [[ ${LINES[j]} == "$PROBE: Z3: stop "* ]]; then
			printf 'differs  expected no stop line; seen "%s" (line %d)\n' "${LINES[j]}" $((j + 1))
			bad=$((bad + 1))
		fi
	done
fi

# a CNTFRQ_EL0 0 stop: the glue (nanopc_t6_mali.c) found CNTFRQ_EL0 0 at entry
# and the osal and firmware entries refused it ("t6: CNTFRQ_EL0 0: ..."). The
# probe's lines after it are missing; this line names the cause. A FAIL on
# either route, whatever the probe.
for ((j = 0; j < ${#LINES[@]}; j++)); do
	if [[ ${LINES[j]} == 't6: CNTFRQ_EL0 0'* ]]; then
		printf 'differs  expected CNTFRQ_EL0 not 0 at entry; seen "%s" (line %d): refused the CNTFRQ_EL0 0 time base\n' "${LINES[j]}" $((j + 1))
		bad=$((bad + 1))
	fi
done

# the hold (table_picture_status): its "held K s" lines were looked for in
# order, one per 10 s up to the hold; a held line after as many of them is
# one the hold does not have
if [ -n "$HELD_PROBE" ]; then
	n=0
	for ((j = 0; j < ${#LINES[@]}; j++)); do
		if [[ ${LINES[j]} =~ ^$HELD_PROBE:\ held\ [0-9]+\ s$ ]]; then
			n=$((n + 1))
			if ((n > HOLD_S / 10)); then
				printf 'differs  expected no "%s: held" line after %d of a %d s hold; seen "%s" (line %d)\n' \
					"$HELD_PROBE" $((HOLD_S / 10)) "$HOLD_S" "${LINES[j]}" $((j + 1))
				bad=$((bad + 1))
			fi
		fi
	done
fi

# the lines no record may have
for re in "${NOT[@]}"; do
	for ((j = 0; j < ${#LINES[@]}; j++)); do
		if [[ ${LINES[j]} =~ $re ]]; then
			printf 'differs  expected no line matching "%s"; seen "%s" (line %d)\n' "$re" "${LINES[j]}" $((j + 1))
			bad=$((bad + 1))
		fi
	done
done

if [ "$bad" -eq 0 ]; then
	echo "VERDICT $PROBE PASS"
	exit 0
fi
echo "VERDICT $PROBE FAIL ($bad of $total)"
exit 1
