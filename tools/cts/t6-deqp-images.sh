#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Stage 2 of dEQP on Zephyr, NanoPC-T6 (RK3588, Mali-G610): ONE image per
# commit for every "# image <LABEL>:" row of a table, and per row a copy of it
# whose case slot holds the row's filter. The image is built by
# tools/cts/deqp-tree-images.sh (its header says the environment; this name
# gives it the board nanopc_t6 and a one-row table, label base, filter
# dEQP-GLES2.info.* for an unwritten slot); the slot is Kconfig
# DEQP_CASE_SLOT of driver/samples/zephyr/deqp, the SNVS-free one of the
# STM32MP257F-DK, turned on with its room (CONFIG_DEQP_CASE_SLOT_SIZE) in
# boards/nanopc_t6.conf; tools/cts/mp2-deqp-slot.py writes and reads it back.
# Only the row's case list differs between two rows' images, so the build is
# about one image's time, not one per row.
#
#   tools/cts/t6-deqp-images.sh [--dry-run] [--keep-going] <table> <img-dir> [LABEL...]
#   tools/cts/t6-deqp-images.sh --run [--dry-run] [--rows FILE | --rerun-lost-of DIR] <table> <img-dir> [<out-dir>]
#   tools/cts/t6-deqp-images.sh --merge <out.tsv> <records-dir>...
#   tools/cts/t6-deqp-images.sh --help
#
# --run runs the built images on the board, unattended (the console from the
# environment: the farm's lease or T6_CONSOLE_CMD / T6_UART): its section
# below.
#
# --dry-run is the builder's: "<LABEL> <filter>" per selected row, no
# environment, nothing built (images-selftest.sh 7f compares these lines byte
# for byte, so it stays exactly that and checks no environment of its own).
#
#   tools/cts/t6-deqp-images.sh --plan <table> <img-dir> [LABEL...]
#
# --plan is the check before a rebuild on a machine of one's own (the images
# of a board session do not travel with the checkout). It builds nothing:
# first it checks that the environment names the build needs are set (names
# only, never values: ZEPHYR_WS, ZEPHYR_SDK_INSTALL_DIR and DEQP_WORK — the
# builder reads DEQP_WORK, not DEQP_STAGE1), that DEQP_MODULE answers gles2
# or gles3, and that every LABEL is a row of the table (no LABEL: all rows);
# then it prints the cmake and ninja commands of the one image (or that the
# image of <img-dir> is reused), and per row its filter, the slot write and
# the output paths, the rows resolved through the builder's own --dry-run.
#
# Refused before anything is built, exit 2, with a message naming it (the
# build and --plan alike): an unknown row, a row with cmake arguments of its
# own (a "(with texture-2048.conf)" marker: one image serves every row), a row
# labelled base, a row whose filter does not fit the slot (CONFIG_DEQP_CASE_SLOT
# and CONFIG_DEQP_CASE_SLOT_SIZE read from boards/nanopc_t6.conf), and for
# --plan a missing variable, a bad DEQP_MODULE or an unreadable table. What a
# name cannot be checked against (a real stage 1 in DEQP_WORK, the west
# workspace in ZEPHYR_WS, driver/src/fw/mali_csffw_blob.h) is refused by the
# builder. Self-test without toolchain or board:
# tools/cts/t6-deqp-images-selftest.sh.
#
# What a build writes in <img-dir>:
#   base/, base.built, base.log   the one image (the builder's directory, its
#               .built line and log). A base/ whose base.built says rc=0 and
#               whose zephyr.bin has the sha256 recorded there is reused: a
#               later selective call into the same directory (same COMMIT)
#               writes only its rows' slots, it does not build again.
#   <LABEL>/zephyr/zephyr.bin    the row's image: base's with the row's filter
#               in the slot, read back by mp2-deqp-slot.py; <LABEL>/build.ninja
#               a link to base's (board.sh reads the build ids beside an
#               image). An existing <LABEL>/ is refused (rc=exists), never
#               reused.
#   <LABEL>.built, <LABEL>.log   "<LABEL> rc=<rc> sha256=<row image> build=<the
#               image's build string>", the builder's form, which
#               `board.sh nanopc-t6 tree` waits for (TREE_IMAGE_DIR=<img-dir>);
#               the log is mp2-deqp-slot.py's. rc is 0, slot (the write failed:
#               the log says why), exists, no_image, no_base (the image was not
#               built; every selected row gets it, so a waiting tree goes on) or
#               stopped (a row after a failed one, without --keep-going).
#
# The exit status of a build: 0 the image and every selected row written, 1
# the image or a row was not (named on stderr; --keep-going goes on past a
# failed row), 2 refused before the image (the builder's refusal keeps its
# code and leaves nothing). A build that was not refused additionally leaves
# two files at the top of <img-dir>, for driver/tools/uboot-t6/preflight.sh:
#
#   SHA256SUMS  sha256sum format, "<sum>  <LABEL>/zephyr/zephyr.bin" per label
#               of this call whose <LABEL>.built says rc=0 and whose image is
#               not empty, and the same line for base (preflight checks every
#               first-level directory holding a zephyr/). A selected row that
#               failed or came out empty is named on stderr and left out
#               (preflight names it too). The file is merged: a later
#               selective build into the same directory replaces only the
#               lines of base and the labels it selected and keeps the others.
#   COMMIT      the full hash of this checkout's HEAD, the commit built from.
#               A directory whose COMMIT holds another commit than this
#               checkout's HEAD is refused before building, exit 2 ("use a
#               fresh directory"): images of two commits never mix.
#               No git HEAD (a scratch copy of the scripts, as
#               images-selftest.sh runs them): a warning on stderr, no file,
#               the build's own exit code stands; preflight names it.
#
# --plan also says what a build would write (the SHA256SUMS lines it would
# keep and replace, the COMMIT check). --dry-run stays the builder's bytes.
# --plan and --dry-run write nothing: the dry run stays the builder's output
# byte for byte (images-selftest.sh 7f compares it), so it prints no news of
# what a build "would" write. T6_DEQP_BUILDER replaces the builder script;
# the self-test uses that seam.
#
# The compile path: the default image has the shader NIR path
# (CONFIG_YAKOGL_MALI_SHADER_NIR=y, the Kconfig default, the crate's
# mali-shader-nir feature). MALI_SHADER_NIR in the environment of the build
# (and of --plan and --dry-run): unset, the default image; 1, the same image
# with driver/samples/zephyr/deqp/mali-shader-nir.conf (the symbol named);
# 0, the old walks alone (the crate's mali-old-walks, until they are removed)
# with mali-old-walks.conf, i.e. CONFIG_YAKOGL_MALI_SHADER_NIR=n; any other
# value: exit 2. The builder adds the conf to -DEXTRA_CONF_FILE. The image's
# resolved .config decides what it is, not the switch: after the build
# base/zephyr/.config must say CONFIG_YAKOGL_MALI_SHADER_NIR=y exactly when
# the switch is not 0, else the image counts as not built (base.log and
# stderr say so, every row rc=no_base). A directory whose base/ was built the
# other way is refused, exit 2 ("use a fresh directory"): the images of one
# directory are all of one kind.
# --run reads base/zephyr/.config of <img-dir> and writes
# <out-dir>/image-variant.txt: variant= and CONFIG_YAKOGL_MALI_SHADER_NIR=y
# for the default image, variant=oldwalks and =n for the old walks' one
# (=unknown, variant=, when <img-dir> has no base/zephyr/.config). A resume
# into an <out-dir> whose image-variant.txt says another variant (variant=snir
# of a record from before the default switch, too) is refused, exit 2.
# tools/cts/t6-tree-slice.py reads that file and gives the slice
# variant=oldwalks (README of tools/cts/log: a variant is never mixed into
# the default state); name such a slice ...-<sha8>-oldwalks.
HERE=$(cd "$(dirname "$0")" && pwd)
BUILDER=${T6_DEQP_BUILDER:-$HERE/deqp-tree-images.sh}
case "${MALI_SHADER_NIR:-}" in
'' | 0 | 1) ;;
*) echo "t6-deqp-images: MALI_SHADER_NIR='$MALI_SHADER_NIR': unset or 1 (the default image, the shader NIR path; 1 adds mali-shader-nir.conf) or 0 (the old walks alone, mali-old-walks.conf)" >&2; exit 2 ;;
esac
# t6_nir_of IMGDIR: y, n or unknown: CONFIG_YAKOGL_MALI_SHADER_NIR of the
# image IMGDIR/base was built with (its resolved .config)
t6_nir_of() {
	local c=$1/base/zephyr/.config
	[ -f "$c" ] || { echo unknown; return; }
	grep -qx 'CONFIG_YAKOGL_MALI_SHADER_NIR=y' "$c" && echo y || echo n
}
# t6_nir_want: n when the switch asks for the old walks' image (0), else y
t6_nir_want() { [ "${MALI_SHADER_NIR:-}" = 0 ] && echo n || echo y; }
# t6_nir_conf: the conf the switch adds (none when unset)
t6_nir_conf() {
	case "${MALI_SHADER_NIR:-}" in 1) echo mali-shader-nir.conf ;; 0) echo mali-old-walks.conf ;; esac
}
# t6_variant_lines STATE: image-variant.txt's key lines for a t6_nir_of state
t6_variant_lines() {
	printf 'variant=%s\nCONFIG_YAKOGL_MALI_SHADER_NIR=%s\n' "$([ "$1" = n ] && echo oldwalks)" "$1"
}
# --run: T6_HAND's value in an unattended run (what each row's record.txt says is
# at the power switch)
T6_NOBODY="nobody (T6_UNATTENDED=1: an unattended run; a row that does not come back is recorded incomplete, t6-deqp-images.sh INCOMPLETE.txt)"
# ---- --run: the whole tree on the board -------------------------------------
#
#   tools/cts/t6-deqp-images.sh --run [--dry-run] <table> <img-dir> [<out-dir>]
#
# --run runs the images of <img-dir> (built by this script from <table>) on
# the NanoPC-T6, one jump per row, through `tools/board.sh nanopc-t6 tree`
# (TREE_IMAGE_DIR=<img-dir>; each row's jump is driver/tools/kexec-zephyr/
# nanopc-t6.sh --go), unattended: nobody watches the console or steps it.
# <out-dir> is the tree's record directory, default $T6_RECORDS, else
# records/nanopc-t6 of this checkout (gitignored); each row's run directory
# in it is <YYYYMMDD-HHMM>-<label>-<sha8> (sha8: the image's sha256). Any
# other directory must lie outside every checkout, or be one git ignores (the
# record holds the board's dmesg and console bytes, which are never
# committed). It is resumable: a row whose run directory has an INDEX.txt is
# skipped, so the same command after a stop goes on from the first row not
# yet run. --dry-run passes board.sh's --dry-run (nothing touches the board;
# no console command is started). Everything comes from the environment, by
# name; no value of a variable below is printed or written:
#
#   The board: BOARD_HOST (user@host, root), else RESOURCE_NANOPC_T6_SSH, the
#   lease of target:nanopc-t6.
#
#   The helpers nanopc-t6.sh copies to the board (t6_helpers, below):
#   KEXEC_ZEPHYR and MMIO_RD if both are set; else nanopc-t6.sh's own build
#   with CROSS_GCC (default aarch64-linux-gnu-gcc) when it is on PATH; else
#   they are built once on the board with its gcc, into <out-dir>/helpers.
#
#   The console (the debug UART, 1500000 8N1, read only), the first set of:
#     T6_CONSOLE_CMD  a shell command whose stdout is the console's bytes
#                     (whatever the farm provides; write it with the lease's
#                     variable names, the shell expands them). It runs once
#                     for the whole tree under tools/cts/t6-console-pty.py,
#                     which gives the runner a pty as its T6_UART, never
#                     writes to the console, drops the bytes nobody reads
#                     and starts the command again when it ends.
#     T6_UART, BOARD_UART  a local tty, or rfc2217://<host>:<port> of the
#                     network serial adapter (nanopc-t6.sh opens it per row
#                     with t6-uart-rfc2217.py and sets 1500000 8N1).
#     the lease of target:nanopc-t6-console (resource serial-nanopc-t6):
#                     <P>_HOST and <P>_PORT for P = $T6_CONSOLE_LEASE (a
#                     prefix, if set), RESOURCE_NANOPC_T6_CONSOLE,
#                     RESOURCE_SERIAL_NANOPC_T6, taken as
#                     rfc2217://<host>:<port> and opened once for the whole
#                     tree (t6-uart-rfc2217.py inside t6-console-pty.py, as a
#                     T6_CONSOLE_CMD; never once per row). The adapter takes one client:
#                     while another one (the farm's own serial console server
#                     of the lease, a second run) holds it, each row is
#                     refused with "busy" before anything is copied; the stop
#                     says so (below).
#   Without any of them, BOARD_SCREEN or T6_SCREEN (with T6_CRASH=1) is the
#   only path out of the board; with neither, exit 2.
#
#   Nobody is at the power switch (the board has no remote power control):
#   this script gives nanopc-t6.sh --go T6_HAND="nobody (T6_UNATTENDED=1:
#   ...)" and T6_UNATTENDED=1, so each row's record.txt says nobody is there;
#   a row whose board does not come back into Armbian ends as a hang or reset
#   (rc 5), board.sh stops the tree at that row (never keep booting), and this
#   script stops cleanly and records the row incomplete. --unattended and
#   T6_UNATTENDED=1 are accepted and change nothing (the default).
#   Legacy, attended: T6_HAND=<name> (the person who cuts the power when a row
#   hangs) is passed on as before; T6_UNATTENDED=0 without T6_HAND: exit 2.
#
#   The row timeout: T6_ROW_TIMEOUT seconds (default 1800; the runner's own
#   bound is the image's lifetime, 600 s for the dEQP images, + WDT0's period
#   + 180 s, plus its checks) from a row's "=== <label> (" line of board.sh
#   to its "=== <label> rc=" line. A row still running then is stopped:
#   board.sh and the runner get SIGTERM (their EXIT traps release the board
#   lock and the lease), the row's console so far is kept, the row gets
#   meta.txt rc_cycle=5, row_timeout=<s> and an INDEX.txt that says so, and
#   the tree stops as for a hang (rc 5). T6_POLL_S (default 5) is how often
#   the row's state is looked at.
#
# The console of each row: board.sh keeps it as <run-dir>/uart.log and
# console.txt (a row stopped by the timeout: console.txt from the runner's
# live uart.log). After every row tools/cts/t6-console-row.py reads it and
# writes <run-dir>/console-row.txt, the header and one line
# "<label> <status> <seconds> <P/F/NS/W> <exit line>"; status is done (the
# run reached its own PSCI reset), reset (a WDT0 feed stop, a fatal error or
# the board starting again before the end), hang (started, neither by the end
# of the capture or the row timeout) or noboot (no line of the image). At the
# end <out-dir>/console-rows.tsv holds one such line per row of the table
# that has a run directory (its newest), and one line is printed:
# "t6-deqp-images: --run: console: N of M rows: done D, reset R, hang H,
# noboot B, not run L".
#
# When the tree stops before its end (board.sh's exit not 0: a row that hung
# or reset, rc 5; a row timeout, rc 5; a refusal, rc 3, e.g. a busy console
# or a board that does not answer; anything else), <out-dir>/INCOMPLETE.txt
# says at which row and why, lists the rows incomplete (run, not back: their
# run directories), the rows left (no finished run) and the command that
# resumes; the same lines go to stdout, and the exit code is board.sh's (5
# for a row timeout). A row recorded incomplete is skipped by the resume (it
# has its INDEX.txt): to run it again, move its run directory out of
# <out-dir> first. A tree that ends with no incomplete row removes
# INCOMPLETE.txt and prints "the tree is complete". Every board.sh output
# line is also kept in <out-dir>/run-<date>.log. <out-dir>/image-variant.txt
# says which image ran (the shader NIR switch, above). T6_BOARD_SH replaces
# tools/board.sh (the self-tests, tools/cts/t6-deqp-run-selftest.sh and
# t6-console-row-selftest.sh, use that seam with a fake console).
#
# A row whose console went silent (the adapter's link, #11686): when the
# board came back into Armbian after the row (meta.txt back=1, or record.txt's
# "back in Armbian" line, and no rc_cycle=5) but the capture holds no end
# marker, the row's status in console-row.txt and console-rows.tsv is
# console-lost, not hang or noboot (a reset line in the capture stays reset).
# It counts as neither pass nor fail: the console: line has its own count,
# "... done D, reset R, hang H, console-lost X, noboot B, not run L, bridge-loss K".
#
# Liveness (docs/notes/mali-t6-runner.md, "Is the console alive?"): with
# T6_LIVE_S=<s>, the cadence of the image's "T6LIVE <seq> <ms>" markers, and
# the one console session (T6_CONSOLE_CMD or the lease; with T6_UART or
# BOARD_UART alone: exit 2), t6-console-pty.py watches the markers and writes
# "#### t6-console-pty: bridge-loss: <why>" into the row's console when they
# skip or stop before the image's "end" marker; <out-dir>/liveness.log
# (T6_LIVE_LOG) keeps its record. A row whose console holds such a line, or,
# with T6_LIVE_S set, no marker at all (and is not noboot), gets status
# bridge-loss (its exit line the why): the console did not prove what the
# row did, so it is neither pass, fail nor hang. --rerun-lost-of takes it.
#
# The result path (docs/notes/mali-t6-runner.md, "The result region"):
# T6_RESULT_PATH=console (or unset, the default) judges each row from its
# serial console, as above. T6_RESULT_PATH=memres takes the row's lines from
# the image's result region in DRAM (0xe0000 bytes at physical 0x118000)
# instead: board.sh's runner (T6_RUNNER, default nanopc-t6.sh) is wrapped by
# this script (t6_memres_wrap, below). Before each jump the wrapper clears the
# two header slots and writes the arm block with a new nonce over ssh
# (mmio_rd, an O_SYNC mapping of /dev/mem) and reads it back; an arm that
# fails is a refusal before the jump (exit 3, the tree stops there). After
# the image's PSCI reset, once the runner's record says the board is back in
# Armbian, it reads the region over ssh into memres-region.bin and runs
# tools/cts/t6-memres-decode.py, which writes image-console.txt; memres.txt
# says what happened. The row's verdict and its slice then come from that
# text (it becomes console.txt; the UART's capture stays uart.log), and the
# console's liveness is not asked: a dead or flaky bridge does not fail the
# row. A row with no decoded text (no valid header: the image did not run
# armed, or the read failed) is judged from its console as before, never as
# an empty pass. MMIO_RD on the host: given, else built with the cross gcc or
# on the board (t6_helpers). Any other value of T6_RESULT_PATH: exit 2.
#
# Rerunning only some rows (the same command otherwise, same dry-run
# behaviour; use a new <out-dir>, a row with an INDEX.txt there is skipped):
#   --rows FILE            the rows named in FILE: one label per line, the
#                          first field of a line (a console-rows.tsv works);
#                          blank lines, # lines and the header 'label' are
#                          ignored. A label that is not a row of the table: exit 2.
#   --rerun-lost-of DIR    the rows with status console-lost or bridge-loss in
#                          DIR/console-rows.tsv (an earlier records directory);
#                          none: exit 2.
# The table is cut to those rows (its "# image" blocks, in the table's order);
# board.sh's tree.txt and the console: count then cover only them.
#
# Merging a rerun into the earlier run's per-case results:
#   tools/cts/t6-deqp-images.sh --merge <out.tsv> <earlier-records-dir> <rerun-dir>...
# writes <out.tsv> (case, status, row, capture, verdict): per row the
# cleanest capture of any directory (done, reset, hang, console-lost, noboot;
# then more result lines, then the later directory) and, per case, the status
# of the cleanest capture that has a result line for it; the rule board-rerun-2
# used by hand. t6-console-row.py --merge does it; its header says the details.

# t6_helpers DRY OUT: the two aarch64 helpers nanopc-t6.sh copies to the board
# each row, the kexec loader (KEXEC_ZEPHYR) and the MMIO reader (MMIO_RD).
# Both set: used as given. Else, with the cross gcc nanopc-t6.sh uses
# (CROSS_GCC, default aarch64-linux-gnu-gcc) on PATH: nanopc-t6.sh builds them
# itself, as before. Else (a farm task machine has no cross gcc) they are built
# once for the run on the board, with its own gcc and nanopc-t6.sh's flags:
# the whole source directory they are built from (every .c and .h of
# driver/tools/kexec-zephyr, so whatever a source includes from beside it goes
# along) goes over in one ssh session as a tar on stdin, is built in a fresh
# mktemp directory there, which the same session removes, and the two
# binaries come back as a tar on stdout into OUT/helpers (kept with the
# record). Each must be an aarch64 ELF, else exit 2. DRY=1 only says which
# path a run would take; nothing touches the board.
t6_helpers() {
	local dry=$1 out=$2 cc=${CROSS_GCC:-aarch64-linux-gnu-gcc}
	local src=$HERE/../../driver/tools/kexec-zephyr hd=$2/helpers so=() files=() n rc
	local tools=(kexec_zephyr mmio_rd)
	local flags='-O2 -static -nostdlib -ffreestanding -fno-stack-protector'
	if [ -n "${KEXEC_ZEPHYR:-}" ] && [ -n "${MMIO_RD:-}" ]; then
		echo "t6-deqp-images: --run: helpers: KEXEC_ZEPHYR and MMIO_RD as given"
		return 0
	fi
	if command -v "$cc" >/dev/null 2>&1; then
		echo "t6-deqp-images: --run: helpers: nanopc-t6.sh builds them with the cross gcc $cc"
		return 0
	fi
	if [ "$dry" = 1 ]; then
		echo "t6-deqp-images: --run: helpers: no cross gcc ($cc): a run builds ${tools[*]} on the board with its gcc, into $hd"
		return 0
	fi
	echo "t6-deqp-images: --run: helpers: no cross gcc ($cc): building ${tools[*]} on the board with its gcc"
	mapfile -t files < <(cd "$src" && ls -- *.c *.h)
	[ ${#files[@]} != 0 ] || rdie "no helper sources in $src"
	rm -rf "$hd" && mkdir -p "$hd" || rdie "cannot make $hd"
	# shellcheck disable=SC2206  # options are words, as in nanopc-t6.sh
	so=(${BOARD_SSH_OPTS:-})
	tar -C "$src" -cf - -- "${files[@]}" |
		timeout 300 ssh "${so[@]}" -o BatchMode=yes -o ConnectTimeout=10 "$BOARD_HOST" \
			"set -e; d=\$(mktemp -d); trap 'rm -rf \"\$d\"' EXIT; tar -C \"\$d\" -xf -; cd \"\$d\"; for n in ${tools[*]}; do gcc $flags -o \$n \$n.c >&2; done; tar -cf - ${tools[*]}" \
			> "$hd/helpers.tar"
	rc=("${PIPESTATUS[@]}")
	[ "${rc[0]}" = 0 ] || rdie "cannot pack the helper sources of $src"
	[ "${rc[1]}" = 0 ] || rdie "the helpers were not built on the board (ssh rc ${rc[1]}: no board, or its gcc refused them; its messages are above)"
	tar -C "$hd" -xf "$hd/helpers.tar" || rdie "the board's helper tar does not unpack"
	rm -f "$hd/helpers.tar"
	for n in "${tools[@]}"; do
		# an aarch64 ELF: \x7fELF, e_machine 183 (EM_AARCH64) at byte 18
		[ "$(od -A n -t x1 -N 4 "$hd/$n" 2>/dev/null | tr -d ' \n')" = 7f454c46 ] &&
			[ "$(od -A n -t u2 -j 18 -N 2 "$hd/$n" | tr -d ' ')" = 183 ] ||
			rdie "$hd/$n from the board is no aarch64 ELF"
		chmod +x "$hd/$n"
	done
	export KEXEC_ZEPHYR=${KEXEC_ZEPHYR:-$hd/kexec_zephyr} MMIO_RD=${MMIO_RD:-$hd/mmio_rd}
	echo "t6-deqp-images: --run: helpers: built on the board from ${#files[@]} source files, in $hd"
}

# ---- T6_RESULT_PATH=memres: the result region, armed and read over ssh -------
# The layout is docs/notes/mali-t6-runner.md's "The result region" (the image
# side: driver/zephyr/lib/board/nanopc_t6/t6_result_region.c).
T6_MR_BASE=0x118000 T6_MR_SIZE=0xe0000 T6_MR_ARM=0x118040 T6_MR_MAGIC=0x41523654

# t6_memres_mode: console or memres, from T6_RESULT_PATH (unset: console)
t6_memres_mode() {
	case "${T6_RESULT_PATH:-console}" in
	console) echo console ;;
	memres) echo memres ;;
	*) return 1 ;;
	esac
}

# t6_fnv1a32 BYTE...: FNV-1a 32 of the bytes (0x%08x)
t6_fnv1a32() {
	local h=$((0x811c9dc5)) b
	for b in "$@"; do h=$((((h ^ b) * 0x01000193) & 0xffffffff)); done
	printf '0x%08x' "$h"
}

# t6_le32 WORD: the four bytes of WORD, little endian
t6_le32() { echo $(($1 & 0xff)) $((($1 >> 8) & 0xff)) $((($1 >> 16) & 0xff)) $((($1 >> 24) & 0xff)); }

# t6_memres_prepare DRY OUT: the host's mmio_rd for the wrapper (after
# t6_helpers): MMIO_RD as given or built on the board there, else built here
# with the cross gcc into OUT/helpers; then T6_RUNNER is this script, the
# runner board.sh would have run is T6_MEMRES_INNER
t6_memres_prepare() {
	local dry=$1 out=$2 cc=${CROSS_GCC:-aarch64-linux-gnu-gcc}
	local src=$HERE/../../driver/tools/kexec-zephyr
	export T6_MEMRES_INNER=${T6_RUNNER:-$src/nanopc-t6.sh}
	export T6_RUNNER=$HERE/$(basename "${BASH_SOURCE[0]}") T6_MEMRES_WRAP=1
	if [ -z "${MMIO_RD:-}" ]; then
		if [ "$dry" = 1 ]; then
			command -v "$cc" >/dev/null 2>&1 &&
				echo "t6-deqp-images: --run: memres: a run builds mmio_rd for the arm and the read with $cc, into $out/helpers" ||
				echo "t6-deqp-images: --run: memres: the arm and the read use the mmio_rd a run builds on the board (helpers, above)"
		else
			mkdir -p "$out/helpers" || rdie "cannot make $out/helpers"
			"$cc" -O2 -static -nostdlib -ffreestanding -fno-stack-protector -o "$out/helpers/mmio_rd" "$src/mmio_rd.c" ||
				rdie "memres: cannot build mmio_rd with $cc"
			export MMIO_RD=$out/helpers/mmio_rd
		fi
	fi
	echo "t6-deqp-images: --run: memres: each row's runner (${T6_MEMRES_INNER#"$HERE/../../"}) is wrapped: the arm block at $T6_MR_ARM before the jump, the region ${T6_MR_SIZE}@${T6_MR_BASE} read over ssh after it and decoded into image-console.txt; rows are judged from it, not from the console's liveness"
}

# t6_memres_ssh TIMEOUT SCRIPT: run SCRIPT on the board as root with a fresh
# copy of mmio_rd at $m (sent on stdin, removed with its directory)
t6_memres_ssh() {
	local so=()
	# shellcheck disable=SC2206  # options are words, as in nanopc-t6.sh
	so=(${BOARD_SSH_OPTS:-})
	timeout "$1" ssh "${so[@]}" -o BatchMode=yes -o ConnectTimeout=10 "$BOARD_HOST" \
		"set -e; d=\$(mktemp -d); trap 'rm -rf \"\$d\"' EXIT; cat > \"\$d/mmio_rd\"; chmod +x \"\$d/mmio_rd\"; m=\$d/mmio_rd; $2" < "$MMIO_RD"
}

# t6_memres_wrap IMAGE ARGS...: board.sh's runner under T6_RESULT_PATH=memres
# (T6_MEMRES_WRAP=1, T6_RUNNER is this script). Arms the region, runs the
# real runner (T6_MEMRES_INNER) with the same arguments, then, when its
# record says the board is back in Armbian, reads the region and decodes it
# into that record (board.sh moves the record's files into the run
# directory). Its exit code is the runner's; only a failed arm is its own
# refusal (3, nothing run).
t6_memres_wrap() {
	local inner=${T6_MEMRES_INNER:-} rd=${T6_RECORD_DIR:-} nonce chk want got rc recs rec bin n drc note=()
	unset T6_MEMRES_WRAP T6_MEMRES_INNER
	export T6_RUNNER=$inner
	mw() { echo "t6-deqp-images: memres: $*"; }
	[ -n "$inner" ] && [ -f "$inner" ] || { mw "no runner to wrap (T6_MEMRES_INNER)"; exit 2; }
	[ -n "$rd" ] && [ -d "$rd" ] || { mw "no record directory (T6_RECORD_DIR)"; exit 2; }
	[ -n "${BOARD_HOST:-}" ] || { mw "no board (BOARD_HOST)"; exit 2; }
	[ -f "${MMIO_RD:-}" ] || { mw "no mmio_rd on the host (MMIO_RD)"; exit 2; }
	# a new nonce per jump (not 0), and the arm block's check
	nonce=0
	while [ "$nonce" = 0 ]; do nonce=$(od -A n -t u4 -N 4 /dev/urandom | tr -d ' '); done
	nonce=$(printf '0x%08x' "$nonce")
	# shellcheck disable=SC2046  # the bytes are words
	chk=$(t6_fnv1a32 $(t6_le32 "$T6_MR_MAGIC") $(t6_le32 "$nonce"))
	# both header slots cleared first (a slot left by an earlier row can then
	# never pass for this one), the arm block's magic written last; read back
	# through the same uncached mapping
	want="0x00000000 0x00000000 0x00000000 0x00000000 0x00000000 0x00000000 0x00000000 0x00000000 0x00000000 0x00000000 0x00000000 0x00000000 0x00000000 0x00000000 0x00000000 0x00000000 $T6_MR_MAGIC $nonce $chk 0x00000000"
	got=$(t6_memres_ssh 60 "for o in \$(seq 0 4 60) 76; do \$m \$(printf 0x%x \$(($T6_MR_BASE + o))) = 0 >/dev/null; done; \$m $(printf 0x%x $((T6_MR_ARM + 4))) = $nonce >/dev/null; \$m $(printf 0x%x $((T6_MR_ARM + 8))) = $chk >/dev/null; \$m $T6_MR_ARM = $T6_MR_MAGIC >/dev/null; \$m $T6_MR_BASE 20")
	rc=$?
	if [ "$rc" != 0 ]; then
		[ "$rc" = 255 ] && mw "REFUSED: the board does not answer (ssh rc 255): the region was not armed, no jump" ||
			mw "REFUSED: the arm of the result region failed (rc $rc: /dev/mem refused the range, or no root; t6-memres-probe): no jump; ${got:0:300}"
		exit 3
	fi
	got=$(awk '{print $2}' <<<"$got" | tr '\n' ' ')
	[ "${got% }" = "$want" ] || { mw "REFUSED: the arm block does not read back as written (slots and arm: ${got% }): no jump"; exit 3; }
	mw "armed: nonce $nonce, the header slots cleared, read back over ssh"
	bash "$inner" "$@"
	rc=$?
	recs=("$rd"/*-t6)
	[ ${#recs[@]} = 1 ] && [ -d "${recs[0]}" ] || exit "$rc"
	rec=${recs[0]}
	note=("result_path=memres" "region=${T6_MR_SIZE}@${T6_MR_BASE}" "nonce=$nonce" "armed=yes (header slots cleared, arm block read back)")
	if ! grep -qE 'back in Armbian [0-9]+ s after the jump' "$rec/record.txt" 2>/dev/null; then
		note+=("read=no (the runner's record does not say the board is back in Armbian)")
		printf '%s\n' "${note[@]}" > "$rec/memres.txt"
		mw "not read: the board is not back in Armbian"
		exit "$rc"
	fi
	bin=$rec/memres-region.bin
	t6_memres_ssh 120 "\$m $T6_MR_BASE $(printf 0x%x $((T6_MR_SIZE / 4))) raw" > "$bin"
	drc=$?
	n=$(stat -c %s "$bin" 2>/dev/null || echo 0)
	if [ "$drc" != 0 ] || [ "$n" != $((T6_MR_SIZE)) ]; then
		note+=("read=failed (ssh rc $drc, $n of $((T6_MR_SIZE)) bytes): the row is judged from its console")
		printf '%s\n' "${note[@]}" > "$rec/memres.txt"
		mw "the region was not read (ssh rc $drc, $n bytes): the row is judged from its console"
		exit "$rc"
	fi
	note+=("read=yes ($n bytes, memres-region.bin)")
	python3 -I "$HERE/t6-memres-decode.py" "$bin" "$rec" 2> "$rec/memres-decode.log"
	drc=$?
	case "$drc" in
	0) note+=("decoded=yes (image-console.txt): $(tail -1 "$rec/memres-decode.log")") ;;
	1) note+=("decoded=no (no valid header: the image did not run armed; never an empty pass): the row is judged from its console") ;;
	*) note+=("decoded=error (rc $drc, memres-decode.log): the row is judged from its console") ;;
	esac
	printf '%s\n' "${note[@]}" > "$rec/memres.txt"
	mw "${note[-1]}"
	exit "$rc"
}

t6_run() {
	local unatt=${T6_UNATTENDED:-} dry=() a pos=() table img out repo src p h q log rc attended=0
	local rowsf= lostof= want=() prev=
	for a in "$@"; do
		case "$prev" in
		--rows) rowsf=$a; prev=; continue ;;
		--rerun-lost-of) lostof=$a; prev=; continue ;;
		esac
		case "$a" in
		--unattended) unatt=1 ;;
		--dry-run) dry=(--dry-run) ;;
		--rows | --rerun-lost-of) prev=$a ;;
		-*) echo "t6-deqp-images: --run: unknown option $a" >&2; return 2 ;;
		*) pos+=("$a") ;;
		esac
	done
	rdie() { echo "t6-deqp-images: --run: $*" >&2; exit 2; }
	[ -z "$prev" ] || rdie "$prev needs an argument"
	[ -z "$rowsf" ] || [ -z "$lostof" ] || rdie "--rows and --rerun-lost-of are two ways to name the rows: give one"
	repo=$(cd "$HERE/../.." && pwd)
	[ ${#pos[@]} = 2 ] && pos+=("${T6_RECORDS:-$repo/records/nanopc-t6}")
	[ ${#pos[@]} = 3 ] || rdie "usage: $0 --run [--dry-run] [--rows FILE | --rerun-lost-of DIR] <table> <img-dir> [<out-dir>]"
	table=${pos[0]} img=${pos[1]} out=${pos[2]}
	local orig_table=$table
	[ -f "$table" ] || rdie "no table $table"
	[ -d "$img" ] || rdie "no image directory $img (build it first: $0 $table $img)"
	# only some rows: the table is cut to them
	if [ -n "$rowsf" ]; then
		[ -f "$rowsf" ] || rdie "no row list $rowsf"
		mapfile -t want < <(sed -e 's/\r$//' "$rowsf" | awk 'NF && $1 !~ /^#/ && $1 != "label" {print $1}')
	elif [ -n "$lostof" ]; then
		[ -f "$lostof/console-rows.tsv" ] || rdie "no $lostof/console-rows.tsv (the earlier run's verdicts)"
		mapfile -t want < <(awk -F'\t' 'NR > 1 && ($2 == "console-lost" || $2 == "bridge-loss") {print $1}' "$lostof/console-rows.tsv")
		[ ${#want[@]} != 0 ] || rdie "$lostof/console-rows.tsv has no console-lost row and no bridge-loss row: nothing to rerun"
	fi
	if [ -n "$rowsf$lostof" ]; then
		[ ${#want[@]} != 0 ] || rdie "no row named in $rowsf"
		for a in "${want[@]}"; do
			grep -qxF "# image $a:" <(sed -e 's/^\(# image [^:]*:\).*/\1/' "$table") || rdie "row $a is not a row of $table"
		done
		T6_CUT=$(mktemp "${TMPDIR:-/tmp}/t6rows.XXXXXX") || rdie "cannot make a temporary table"
		awk -v rows="${want[*]}" 'BEGIN { n = split(rows, a, " "); for (i = 1; i <= n; i++) w[a[i]] = 1 }
			/^# image / { l = $3; sub(/:$/, "", l); on = (l in w) }
			on { print }' "$table" > "$T6_CUT"
		trap 'rm -f "$T6_CUT"' EXIT
		table=$T6_CUT
		echo "t6-deqp-images: --run: only ${#want[@]} row(s): ${want[*]}"
	fi
	case "$unatt" in '' | 1) ;; 0) ;; *) rdie "T6_UNATTENDED='$unatt': 1 (the default) or 0 (attended, with T6_HAND)" ;; esac
	local tmo=${T6_ROW_TIMEOUT:-1800} poll=${T6_POLL_S:-5}
	[[ $tmo =~ ^[1-9][0-9]*$ ]] || rdie "T6_ROW_TIMEOUT='$tmo': whole seconds above 0"
	[[ $poll =~ ^[1-9][0-9]*$ ]] || rdie "T6_POLL_S='$poll': whole seconds above 0"
	local rpath
	rpath=$(t6_memres_mode) || rdie "T6_RESULT_PATH='$T6_RESULT_PATH': console (the default: the serial console) or memres (the result region read over ssh)"
	# the record directory: outside any checkout, or ignored by it (records/)
	p=$out
	while [ ! -d "$p" ]; do p=$(dirname "$p"); done
	if [ "$(git -C "$p" rev-parse --is-inside-work-tree 2>/dev/null)" = true ] &&
		! git -C "$p" check-ignore -q -- "$(realpath -m "$out")" 2>/dev/null; then
		rdie "$out is inside a git checkout and not ignored by it: the record holds the board's dmesg and console bytes, which are never committed; use records/nanopc-t6 (the default) or a directory outside it"
	fi
	# the hand: nobody, unless T6_HAND names someone (legacy, attended)
	if [ -n "${T6_HAND:-}" ] && [ "$T6_HAND" != "$T6_NOBODY" ]; then
		attended=1
		echo "t6-deqp-images: --run: attended (legacy): T6_HAND is set (a hang waits for that person)"
		unset T6_UNATTENDED
	elif [ "$unatt" = 0 ]; then
		rdie "T6_UNATTENDED=0 asks for an attended run: set T6_HAND=<name> too, or unset T6_UNATTENDED (unattended, the default)"
	else
		# nanopc-t6.sh --go wants a name at the switch and writes it into each
		# row's record: in an unattended run that name says nobody is there
		export T6_UNATTENDED=1 T6_HAND=$T6_NOBODY
		echo "t6-deqp-images: --run: unattended: nobody at the power switch; a row that hangs, resets or runs past T6_ROW_TIMEOUT ($tmo s) is recorded incomplete and the tree stops there"
	fi
	# the board
	if [ -z "${BOARD_HOST:-}" ] && [ -n "${RESOURCE_NANOPC_T6_SSH:-}" ]; then
		export BOARD_HOST=$RESOURCE_NANOPC_T6_SSH
		echo "t6-deqp-images: --run: board: RESOURCE_NANOPC_T6_SSH (the lease; value not shown)"
	fi
	[ -n "${BOARD_HOST:-}" ] || rdie "no board: set BOARD_HOST, or lease target:nanopc-t6 (RESOURCE_NANOPC_T6_SSH)"
	# the console
	local bridge=()
	if [ -n "${T6_CONSOLE_CMD:-}" ]; then
		[ -z "${T6_UART:-}${BOARD_UART:-}" ] || rdie "T6_CONSOLE_CMD and T6_UART/BOARD_UART are both set: set one console"
		bridge=(python3 -I "$HERE/t6-console-pty.py" run --)
		src="T6_CONSOLE_CMD (one session for the tree, through t6-console-pty.py)"
	elif [ -n "${T6_UART:-}${BOARD_UART:-}" ]; then
		export BOARD_UART=${BOARD_UART:-$T6_UART}
		case "$BOARD_UART" in
		rfc2217://*) src="$([ -n "${T6_UART:-}" ] && echo T6_UART || echo BOARD_UART): an RFC 2217 adapter (opened per row by t6-uart-rfc2217.py)" ;;
		*) src="$([ -n "${T6_UART:-}" ] && echo T6_UART || echo BOARD_UART): a local tty" ;;
		esac
	else
		for p in ${T6_CONSOLE_LEASE:-} RESOURCE_NANOPC_T6_CONSOLE RESOURCE_SERIAL_NANOPC_T6; do
			h=${p}_HOST q=${p}_PORT
			if [ -n "${!h:-}" ] && [ -n "${!q:-}" ]; then
				# one session for the whole tree (#11686): the adapter is opened
				# once, by t6-uart-rfc2217.py (line set, a silent link detected
				# and reopened), its pty read by cat; t6-console-pty.py gives
				# the runner a pty of that stream, as for T6_CONSOLE_CMD. The
				# values stay in the environment: the shell expands them.
				export T6_CONSOLE_CMD='T6_UART=rfc2217://$'"${h}"':$'"${q}"' exec python3 -I "'"$repo"'/driver/tools/kexec-zephyr/t6-uart-rfc2217.py" run -- sh -c '"'"'exec cat "$T6_UART"'"'"
				bridge=(python3 -I "$HERE/t6-console-pty.py" run --)
				src="the lease, ${p}_HOST and ${p}_PORT: an RFC 2217 adapter (one session for the tree, t6-uart-rfc2217.py under t6-console-pty.py)"
				break
			fi
		done
	fi
	if [ -n "${src:-}" ]; then
		echo "t6-deqp-images: --run: console: $src; values not shown"
	elif [ -n "${BOARD_SCREEN:-}${T6_SCREEN:-}" ]; then
		echo "t6-deqp-images: --run: console: none; the screen only (BOARD_SCREEN/T6_SCREEN, needs T6_CRASH=1)"
	else
		rdie "no console: set T6_CONSOLE_CMD, T6_UART or BOARD_UART, or lease target:nanopc-t6-console (RESOURCE_NANOPC_T6_CONSOLE_HOST/_PORT); or BOARD_SCREEN for the screen only"
	fi
	local bsh=${T6_BOARD_SH:-$repo/tools/board.sh}
	local resume="$0 --run${rowsf:+ --rows $rowsf}${lostof:+ --rerun-lost-of $lostof} ${orig_table:-$table} $img $out"
	[ "$attended" = 1 ] && resume="T6_HAND=<name> $resume"
	if [ ${#dry[@]} = 1 ]; then
		t6_helpers 1 "$out"
		[ "$rpath" != memres ] || t6_memres_prepare 1 "$out"
		# the dry run starts no console command (it would take the adapter's
		# client slot): board.sh is given the pty's place by name
		echo "t6-deqp-images: --run: dry run: TREE_IMAGE_DIR=$img${bridge[*]:+ ${bridge[*]}} bash $bsh --dry-run nanopc-t6 tree $table $out"
		if [ ${#bridge[@]} != 0 ]; then
			echo "t6-deqp-images: --run: dry run: the console command is not started; BOARD_UART stands for the pty t6-console-pty.py would give"
			TREE_IMAGE_DIR=$img BOARD_UART="<t6-console-pty.py's pty>" T6_UART_VIA=T6_CONSOLE_CMD bash "$bsh" --dry-run nanopc-t6 tree "$table" "$out"
		else
			TREE_IMAGE_DIR=$img bash "$bsh" --dry-run nanopc-t6 tree "$table" "$out"
		fi
		return $?
	fi
	mkdir -p "$out" || rdie "cannot create $out"
	# which image ran (base/zephyr/.config of <img-dir>): the record the slice reads
	local nir
	nir=$(t6_nir_of "$img")
	if [ -f "$out/image-variant.txt" ] && [ "$(grep -v '^#' "$out/image-variant.txt")" != "$(t6_variant_lines "$nir")" ]; then
		rdie "$out/image-variant.txt records $(grep '^variant=' "$out/image-variant.txt"), the images of $img are $(t6_variant_lines "$nir" | head -1): runs of two kinds of image never share a record directory; use a fresh <out-dir>"
	fi
	{
		echo "# t6-deqp-images.sh --run: the image that ran, from $img/base/zephyr/.config"
		t6_variant_lines "$nir"
	} > "$out/image-variant.txt" || rdie "cannot write $out/image-variant.txt"
	echo "t6-deqp-images: --run: image: CONFIG_YAKOGL_MALI_SHADER_NIR=$nir ($out/image-variant.txt)"
	if [ -n "${T6_LIVE_S:-}" ] && [ "${T6_LIVE_S}" != 0 ]; then
		[ ${#bridge[@]} != 0 ] || rdie "T6_LIVE_S needs the one console session (T6_CONSOLE_CMD or the lease): the per-row T6_UART/BOARD_UART path has no liveness"
		export T6_LIVE_LOG=${T6_LIVE_LOG:-$out/liveness.log}
		echo "t6-deqp-images: --run: liveness: a T6LIVE marker every $T6_LIVE_S s, rows not seen end to end are bridge-loss ($T6_LIVE_LOG)"
	fi
	t6_helpers 0 "$out"
	[ "$rpath" != memres ] || t6_memres_prepare 0 "$out"
	log=$out/run-$(date +%Y%m%d-%H%M%S).log
	: > "$log" || rdie "cannot write $log"
	echo "t6-deqp-images: --run: tree of $table, images $img, record $out (board.sh's lines also in $log), row timeout $tmo s"
	# board.sh in its own session (setsid): a row timeout stops it and the
	# runner below it, and nothing else; its lines go to the log and, through
	# t6_follow, to stdout. The follower is told to stop only once board.sh
	# has ended, so its last copy holds every line board.sh wrote
	TREE_IMAGE_DIR=$img setsid "${bridge[@]}" bash "$bsh" nanopc-t6 tree "$table" "$out" < /dev/null >> "$log" 2>&1 &
	local bpid=$! fpid
	t6_follow "$log" "$log.end" &
	fpid=$!
	T6_TIMED_OUT=
	t6_watch "$bpid" "$out" "$log" "$tmo" "$poll"
	wait "$bpid"
	rc=$?
	: > "$log.end"
	wait "$fpid"
	rm -f "$log.end"
	if [ -n "$T6_TIMED_OUT" ]; then
		echo "=== ${T6_TIMED_OUT%% *} rc=5 $(date '+%F %T') (row timeout: stopped by t6-deqp-images.sh after ${T6_TIMED_OUT#* } s)" | tee -a "$log"
		rc=5
	fi
	t6_console_rows "$out"
	t6_stop_report "$rc" "$out" "$log" "$resume"
	return "$rc"
}

# t6_follow LOG END: copy LOG to stdout as it grows (every second) until the
# file END exists, then copy the rest and return. END is made after board.sh
# has ended, and is looked for before each copy, so the copy that follows its
# sight takes every byte board.sh wrote. `tail -f --pid` left that to tail's
# own exit: a tail that ends early (an error, a signal) drops the last lines
# with nothing said.
t6_follow() {
	local log=$1 end=$2 off=0 size last=
	while :; do
		[ -e "$end" ] && last=1
		size=$(stat -c %s "$log" 2>/dev/null) || size=$off
		if [ "$size" -gt "$off" ]; then
			dd if="$log" iflag=skip_bytes,count_bytes skip="$off" count=$((size - off)) status=none
			off=$size
		fi
		[ -z "$last" ] || return 0
		sleep 1
	done
}

# t6_row_dir OUT LABEL: the newest run directory of LABEL in OUT, if any
t6_row_dir() {
	local d
	while IFS= read -r d; do
		d=${d%/}
		[[ ${d##*/} =~ ^[0-9]{8}-[0-9]{4}-(.+)-[0-9a-f]{8}(\..*)?$ ]] && [ "${BASH_REMATCH[1]}" = "$2" ] && { echo "$d"; return 0; }
	done < <(ls -1dt "$1"/*/ 2>/dev/null)
	return 1
}

# t6_row_console RUNDIR: the row's console file (console.txt, uart.log, or
# the runner's live <date>-t6/uart.log while the row runs)
t6_row_console() {
	local f
	for f in "$1/console.txt" "$1/uart.log" "$1"/*-t6/uart.log; do
		[ -f "$f" ] && { echo "$f"; return 0; }
	done
	return 1
}

# t6_row_back RUNDIR: 0 when the board came back into Armbian after the row
# (meta.txt back=1 or record.txt's "back in Armbian" line) and the row was not
# stopped as a hang (rc_cycle=5)
t6_row_back() {
	[ "$(sed -n 's/^rc_cycle=//p' "$1/meta.txt" 2>/dev/null | tail -1)" = 5 ] && return 1
	grep -qx 'back=1' "$1/meta.txt" 2>/dev/null ||
		grep -qE 'back in Armbian [0-9]+ s after the jump' "$1/record.txt" 2>/dev/null
}

# t6_row_classify RUNDIR LABEL [ELAPSED TIMEOUT]: write RUNDIR/console-row.txt
t6_row_classify() {
	local rd=$1 lab=$2 c tmp back= line lv
	t6_row_back "$rd" && back=--back
	tmp=$(mktemp "$rd/.console-row.XXXXXX") || return 1
	python3 -I "$HERE/t6-console-row.py" --header > "$tmp"
	if [ "$(t6_memres_mode 2>/dev/null)" = memres ] && [ -f "$rd/image-console.txt" ]; then
		# the result region's text is the row's console (the UART's capture
		# stays uart.log); the bridge's liveness says nothing about it
		[ -f "$rd/uart.log" ] || [ ! -f "$rd/console.txt" ] || cmp -s "$rd/console.txt" "$rd/image-console.txt" ||
			mv "$rd/console.txt" "$rd/uart.log"
		cp "$rd/image-console.txt" "$rd/console.txt"
		python3 -I "$HERE/t6-console-row.py" --label "$lab" ${back:+$back} ${3:+--elapsed "$3" --timeout "$4"} "$rd/console.txt" >> "$tmp"
	elif c=$(t6_row_console "$rd"); then
		line=$(python3 -I "$HERE/t6-console-row.py" --label "$lab" ${back:+$back} ${3:+--elapsed "$3" --timeout "$4"} "$c")
		# liveness (t6-console-pty.py): a row the markers did not prove seen
		# end to end is bridge-loss, never hang, reset or a pass
		lv=$(python3 -I "$HERE/t6-console-pty.py" --row-liveness "$c" "$(cut -f2 <<<"$line")") || lv=
		if [ "${lv%%$'\t'*}" = bridge-loss ]; then
			line=$(awk -F'\t' -v OFS='\t' -v why="${lv#*$'\t'}" '{ $2 = "bridge-loss"; $5 = why; print }' <<<"$line")
		fi
		printf '%s\n' "$line" >> "$tmp"
	elif [ -n "$back" ]; then
		printf '%s\tconsole-lost\t-\t-\tno console captured\n' "$lab" >> "$tmp"
	else
		printf '%s\tnoboot\t-\t-\tno console captured\n' "$lab" >> "$tmp"
	fi
	mv "$tmp" "$rd/console-row.txt"
}

# t6_watch PID OUT LOG TIMEOUT POLL: while board.sh (PID) runs, classify each
# row that ends and stop a row that runs TIMEOUT s; sets T6_TIMED_OUT="<label> <s>"
t6_watch() {
	local pid=$1 out=$2 log=$3 tmo=$4 poll=$5 cur= t0=0 line lab el rd c n=0 seen=0
	while kill -0 "$pid" 2>/dev/null; do
		sleep "$poll"
		# the rows that ended since the last look: their console's verdict
		n=$(grep -acE '^=== [A-Za-z0-9_-]+ rc=[0-9]+ ' "$log")
		if [ "$n" -gt "$seen" ]; then
			grep -aoE '^=== [A-Za-z0-9_-]+ rc=[0-9]+ ' "$log" | sed -n "$((seen + 1)),\$p" | while read -r _ lab _; do
				rd=$(t6_row_dir "$out" "$lab") && t6_row_classify "$rd" "$lab"
			done
			seen=$n
		fi
		line=$(grep -aE '^=== [A-Za-z0-9_-]+ (\(|rc=)' "$log" | tail -1)
		if [[ $line =~ ^===\ ([A-Za-z0-9_-]+)\ \( ]]; then
			lab=${BASH_REMATCH[1]}
			[ "$lab" = "$cur" ] || { cur=$lab; t0=$(date +%s); }
			el=$(($(date +%s) - t0))
			[ "$el" -ge "$tmo" ] || continue
			# the row's time is up: stop board.sh and the runner (their session)
			T6_TIMED_OUT="$lab $el"
			kill -TERM -- "-$pid" 2>/dev/null
			for c in 1 2 3 4 5 6 7 8 9 10; do kill -0 "$pid" 2>/dev/null || break; sleep 1; done
			kill -KILL -- "-$pid" 2>/dev/null
			if rd=$(t6_row_dir "$out" "$lab"); then
				c=$(t6_row_console "$rd") && [ "$c" != "$rd/console.txt" ] && cp "$c" "$rd/console.txt"
				t6_row_classify "$rd" "$lab" "$el" "$tmo"
				printf 'rc_cycle=5\nrow_timeout=%s\n' "$el" >> "$rd/meta.txt"
				[ -f "$rd/INDEX.txt" ] || printf 'row timeout: %s ran %s s (T6_ROW_TIMEOUT %s s) without its "=== %s rc=" line; board.sh and the runner were stopped by t6-deqp-images.sh --run; console: console.txt, verdict: console-row.txt\n' \
					"$lab" "$el" "$tmo" "$lab" > "$rd/INDEX.txt"
			fi
			return 1
		else
			cur=
		fi
	done
	# the last rows' lines may have come after the last look
	grep -aoE '^=== [A-Za-z0-9_-]+ rc=[0-9]+ ' "$log" | sed -n "$((seen + 1)),\$p" | while read -r _ lab _; do
		rd=$(t6_row_dir "$out" "$lab") && t6_row_classify "$rd" "$lab"
	done
	return 0
}

# t6_console_rows OUT: OUT/console-rows.tsv (one line per row of tree.txt
# with a run directory) and the one-line count
t6_console_rows() {
	local out=$1 lab _i _s _f rd n=0 m=0 nd=0 nr=0 nh=0 nb=0 nl=0 nc=0 nk=0 st
	[ -f "$out/tree.txt" ] || return 0
	python3 -I "$HERE/t6-console-row.py" --header > "$out/console-rows.tsv"
	while IFS=$'\t' read -r lab _i _s _f; do
		m=$((m + 1))
		if ! rd=$(t6_row_dir "$out" "$lab"); then nl=$((nl + 1)); continue; fi
		[ -f "$rd/console-row.txt" ] || t6_row_classify "$rd" "$lab"
		sed -n 2p "$rd/console-row.txt" >> "$out/console-rows.tsv"
		st=$(sed -n 2p "$rd/console-row.txt" | cut -f2)
		n=$((n + 1))
		case "$st" in
		done) nd=$((nd + 1)) ;;
		reset) nr=$((nr + 1)) ;;
		noboot) nb=$((nb + 1)) ;;
		console-lost) nc=$((nc + 1)) ;;
		bridge-loss) nk=$((nk + 1)) ;;
		*) nh=$((nh + 1)) ;;
		esac
	done < "$out/tree.txt"
	echo "t6-deqp-images: --run: console: $n of $m rows: done $nd, reset $nr, hang $nh, console-lost $nc, noboot $nb, not run $nl, bridge-loss $nk ($out/console-rows.tsv)"
}

# t6_row_state OUT LABEL IMAGE: done | incomplete <dir> | left
t6_row_state() {
	local out=$1 lab=$2 im=$3 sha8='[0-9a-f]{8}' d st=left
	[ -f "$im" ] && sha8=$(sha256sum "$im" | cut -c1-8)
	for d in "$out"/*/; do
		d=${d%/}
		[[ ${d##*/} =~ ^[0-9]{8}-[0-9]{4}-(.+)-($sha8)$ ]] && [ "${BASH_REMATCH[1]}" = "$lab" ] || continue
		[ -f "$d/INDEX.txt" ] || continue
		if [ "$(sed -n 's/^rc_cycle=//p' "$d/meta.txt" 2>/dev/null | tail -1)" = 5 ]; then
			st="incomplete $d"
		else
			echo done
			return
		fi
	done
	echo "$st"
}

# t6_stop_report RC OUT LOG RESUME: INCOMPLETE.txt and the stop's lines
t6_stop_report() {
	local rc=$1 out=$2 log=$3 resume=$4 lab im _s _f st left=() inc=() last why d busy
	[ -f "$out/tree.txt" ] || { echo "t6-deqp-images: --run: board.sh stopped (rc $rc) before it wrote $out/tree.txt: nothing ran (its lines: $log)"; return; }
	while IFS=$'\t' read -r lab im _s _f; do
		st=$(t6_row_state "$out" "$lab" "$im")
		case "$st" in
		done) ;;
		incomplete*) inc+=("$lab ${st#incomplete }") ;;
		*) left+=("$lab") ;;
		esac
	done < "$out/tree.txt"
	if [ "$rc" = 0 ] && [ ${#inc[@]} = 0 ]; then
		rm -f "$out/INCOMPLETE.txt"
		echo "t6-deqp-images: --run: the tree is complete: every row of $out/tree.txt has its record"
		return
	fi
	last=$(grep -aoE '^=== [A-Za-z0-9_-]+ rc=[0-9]+ ' "$log" | tail -1 | awk '{print $2, $3}')
	case "$rc" in
	0) why="the tree ended (tally run), with rows recorded incomplete" ;;
	5)
		if [ -n "${T6_TIMED_OUT:-}" ]; then
			why="row timeout: ${T6_TIMED_OUT%% *} ran ${T6_TIMED_OUT#* } s without its end (T6_ROW_TIMEOUT); board.sh and the runner were stopped, the row's console so far is its console.txt; unattended: nobody at the power switch, so check the board answers (ssh) before resuming"
		else
			why="hang or reset: the board did not come back into Armbian after the jump; $([ "${T6_UNATTENDED:-}" = 1 ] && echo "unattended: nobody at the power switch, so the board may stay where the image left it until its power is cut; check it answers (ssh) before resuming" || echo "T6_HAND is to power-cycle it")"
		fi
		;;
	3)
		why="a row was refused before its jump (nothing copied or changed on the board for it)"
		d=$(ls -1dt "$out"/*/ 2>/dev/null | head -1)
		busy=$(grep -ahiE 'busy|another client' "${d%/}/kexec.log" "$log" 2>/dev/null | head -1)
		if [ -n "$busy" ]; then
			why+="; the console is busy: the adapter's one client slot is held (by the farm's serial console server of the lease, or another run); free it, or give the console another way (T6_CONSOLE_CMD), then resume"
		elif grep -aqiE 'does not answer|ssh:|Connection (timed out|refused)|No route to host' "${d%/}/kexec.log" "$log" 2>/dev/null; then
			why+="; the board does not answer (ssh): check it is up before resuming"
		else
			why+="; see ${d%/}/kexec.log and ${d%/}/meta.txt"
		fi
		;;
	*) why="board.sh ended with rc $rc (see $log)" ;;
	esac
	{
		echo "t6-deqp-images --run: INCOMPLETE $(date '+%F %T')"
		echo "stopped: rc $rc${last:+ at ${last% *} (${last#* })}: $why"
		echo "incomplete (run, the board not back: recorded, skipped by a resume; move the directory out of $out to run the row again): ${#inc[@]}"
		for st in ${inc[@]+"${inc[@]}"}; do echo "  ${st%% *} ${st#* }"; done
		echo "left (no finished run): ${#left[@]}${left[*]:+: ${left[*]}}"
		echo "resume: $resume"
		echo "  (the same environment by name: BOARD_HOST or the lease, the console$([ "${T6_UNATTENDED:-}" = 1 ] || echo ", T6_HAND"))"
	} > "$out/INCOMPLETE.txt"
	sed 's/^/t6-deqp-images: --run: /' "$out/INCOMPLETE.txt"
}

if [ "${1:-}" = --help ] || [ "${1:-}" = -h ]; then
	sed -n '/^# Stage 2 of dEQP/,/^HERE=/p' "$0" | sed '$d; s/^# \{0,1\}//'
	sed -n '/^# ---- --run:/,/^t6_run()/p' "$0" | sed '1d; $d; s/^# \{0,1\}//'
	exit 0
fi
if [ "${T6_MEMRES_WRAP:-}" = 1 ]; then
	# board.sh runs this script as its runner (T6_RESULT_PATH=memres)
	t6_memres_wrap "$@"
fi
if [ "${1:-}" = --run ]; then
	shift
	t6_run "$@"
	exit $?
fi
if [ "${1:-}" = --merge ]; then
	shift
	[ $# -ge 2 ] || { echo "usage: $0 --merge <out.tsv> <earlier-records-dir> [<rerun-dir>...]" >&2; exit 2; }
	exec python3 -I "$HERE/t6-console-row.py" --merge "$@"
fi
if [ "${1:-}" = --dry-run ] || { [ "${1:-}" = --keep-going ] && [ "${2:-}" = --dry-run ]; }; then
	exec "$BUILDER" nanopc_t6 "$@"
fi
# ---- the build: one image per commit, a slot payload per row -----------------
# t6_rows TABLE OUT [LABEL...]: "<LABEL> <filter>" per selected row, through the
# builder's own --dry-run (the one resolver of --plan and the build). A LABEL
# that is not a row, a row with cmake arguments of its own (a "(with ...)"
# marker: one image serves every row, so no row can have its own
# configuration), the label base (the image's own directory) or no row at all:
# exit 2.
t6_rows() {
	local table=$1 out=$2 rows l bad
	shift 2
	# without the image-wide switches: their cmake arguments are the image's,
	# not a row's own
	rows=$(env -u DEQP_MODULE -u MALI_SHADER_NIR "$BUILDER" nanopc_t6 --dry-run "$table" "$out" "$@") ||
		t6_die "the rows of $table did not resolve (the builder's message is above)"
	for l in "$@"; do
		grep -qxF -- "$l" <<<"$(cut -d' ' -f1 <<<"$rows")" || t6_die "unknown row $l in $table"
	done
	[ -n "$rows" ] || t6_die "no rows selected in $table"
	bad=$(grep -m1 ' \[.*\]$' <<<"$rows")
	[ -z "$bad" ] || t6_die "row ${bad%% *} has cmake arguments of its own (${bad##* [}: one image serves every row of the tree, its case list is the only thing a row changes"
	grep -q '^base ' <<<"$rows" && t6_die "a row of $table is labelled base, the name of the image every row is written from"
	printf '%s\n' "$rows"
}
t6_die() { echo "t6-deqp-images: $*" >&2; exit 2; }
# the slot's room, from the board's conf (Kconfig DEQP_CASE_SLOT_SIZE, the NUL
# included); a row's filter must be shorter
SLOTCONF=$HERE/../../driver/samples/zephyr/deqp/boards/nanopc_t6.conf
t6_slot_size() { sed -n 's/^CONFIG_DEQP_CASE_SLOT_SIZE=\([0-9][0-9]*\)$/\1/p' "$SLOTCONF" | tail -1; }
# t6_fits ROWS: exit 2 naming the first row whose filter does not fit the slot
t6_fits() {
	local size l f
	grep -qx 'CONFIG_DEQP_CASE_SLOT=y' "$SLOTCONF" || t6_die "$SLOTCONF does not set CONFIG_DEQP_CASE_SLOT=y: the image would carry no slot"
	size=$(t6_slot_size)
	[ -n "$size" ] || t6_die "$SLOTCONF does not set CONFIG_DEQP_CASE_SLOT_SIZE"
	while IFS= read -r l; do
		f=${l#* }
		[ "${#f}" -lt "$size" ] || t6_die "row ${l%% *}: its filter is ${#f} bytes, the slot holds $((size - 1)) (CONFIG_DEQP_CASE_SLOT_SIZE in $SLOTCONF)"
	done <<<"$1"
}
# the filter the image runs when its slot is not written
t6_base_filter() { [ "${DEQP_MODULE:-gles2}" = gles3 ] && echo 'dEQP-GLES3.info.*' || echo 'dEQP-GLES2.info.*'; }

if [ "${1:-}" != --plan ]; then
	# images of two commits never mix: an <img-dir> whose COMMIT names
	# another commit than this checkout's HEAD is refused before building.
	KEEP=0
	while [ "${1:-}" = --keep-going ]; do KEEP=1; shift; done
	[ $# -ge 2 ] || t6_die "usage: $0 [--dry-run] [--keep-going] <table> <img-dir> [LABEL...]"
	HEADSHA=$(git -C "$HERE/../.." rev-parse HEAD 2>/dev/null)
	if [ -n "$HEADSHA" ] && [ -s "$2/COMMIT" ] &&
		[ "$(head -n1 "$2/COMMIT")" != "$HEADSHA" ]; then
		echo "t6-deqp-images: $2/COMMIT is $(head -n1 "$2/COMMIT" | cut -c1-8), this checkout is ${HEADSHA:0:8}: use a fresh directory, images of two commits must not mix" >&2
		exit 2
	fi
	TABLE=$1 OUT=$2
	shift 2
	ROWS=$(t6_rows "$TABLE" "$OUT" "$@") || exit 2
	t6_fits "$ROWS"
	B=$OUT/base
	BASE=$B/zephyr/zephyr.bin
	# the image: built once per commit. One already built into this directory
	# (base.built rc=0, the image's sha256 as recorded; COMMIT is this
	# checkout's, checked above) is reused, so a later selective call only
	# writes its rows' slots.
	read -r _ brc bsha bbuild _ 2>/dev/null < "$OUT/base.built"
	NIRWANT=$(t6_nir_want)
	if [ "${brc:-}" = rc=0 ] && [ -s "$BASE" ] && [ "${bsha#sha256=}" = "$(sha256sum "$BASE" | cut -d' ' -f1)" ]; then
		# the image of this directory was built with or without the shader
		# NIR switch: only the same kind is reused
		NIRHAVE=$(t6_nir_of "$OUT")
		[ "$NIRHAVE" = "$NIRWANT" ] ||
			t6_die "$B was built with CONFIG_YAKOGL_MALI_SHADER_NIR=$NIRHAVE, this call asks for $NIRWANT (MALI_SHADER_NIR): use a fresh directory, the images of one directory are all of one kind"
		echo "t6-deqp-images: the image of this commit is built: $BASE (${bsha:7:8}), reused"
		brc=0
	else
		BT=$(mktemp "${TMPDIR:-/tmp}/t6base.XXXXXX") || t6_die "cannot make a temporary table"
		trap 'rm -f "$BT"' EXIT
		printf '# image base: the one image of the tree; each row writes its case list into a copy'"'"'s slot\n%s\n' "$(t6_base_filter)" > "$BT"
		"$BUILDER" nanopc_t6 "$BT" "$OUT"
		brc=$?
		rm -f "$BT"
		# 0: built; 1: not built (the builder named it and wrote base.built);
		# any other code: refused before building, the code stands and
		# nothing is written
		case $brc in 0 | 1) ;; *) exit $brc ;; esac
		read -r _ _ bsha bbuild _ 2>/dev/null < "$OUT/base.built"
		# the switch reached the image's Kconfig, or the image is not the one asked for
		NIRHAVE=$(t6_nir_of "$OUT")
		if [ "$brc" = 0 ] && [ "$NIRHAVE" != "$NIRWANT" ]; then
			echo "t6-deqp-images: $B/zephyr/.config has CONFIG_YAKOGL_MALI_SHADER_NIR=$NIRHAVE, MALI_SHADER_NIR asked for $NIRWANT: the image is not the one asked for, counted as not built" | tee -a "$OUT/base.log" >&2
			brc=1
		fi
		[ "$NIRWANT" = y ] || echo "t6-deqp-images: the image has CONFIG_YAKOGL_MALI_SHADER_NIR=n (MALI_SHADER_NIR=0, mali-old-walks.conf: the old walks alone)"
	fi
	# one slot payload per row: a copy of the image whose case slot holds the
	# row's filter (tools/cts/mp2-deqp-slot.py writes and reads it back), at
	# <LABEL>/zephyr/zephyr.bin where `board.sh nanopc-t6 tree` and
	# t6-uboot-rows.sh take a row's image, its <LABEL>.built line as the
	# builder's, and <LABEL>/build.ninja a link to the image's own (board.sh
	# reads the build ids from it).
	stop= failed=() n=0
	[ "$brc" = 0 ] || stop=base
	while read -r l f; do
		n=$((n + 1))
		sha=none
		if [ "$stop" = base ]; then
			rc=no_base
		elif [ -n "$stop" ]; then
			rc=stopped
		elif [ -e "$OUT/$l" ]; then
			echo "$l: $OUT/$l exists, not reused" >&2
			rc=exists
		else
			mkdir -p "$OUT/$l/zephyr" && ln -s ../base/build.ninja "$OUT/$l/build.ninja" &&
				python3 -I "$HERE/mp2-deqp-slot.py" write "$BASE" --filter "$f" -o "$OUT/$l/zephyr/zephyr.bin" > "$OUT/$l.log" 2>&1
			rc=$?
			[ "$rc" = 0 ] || rc=slot
			[ "$rc" != 0 ] || [ -s "$OUT/$l/zephyr/zephyr.bin" ] || rc=no_image
			[ "$rc" != 0 ] || sha=$(sha256sum "$OUT/$l/zephyr/zephyr.bin" | cut -d' ' -f1)
		fi
		line="$l rc=$rc sha256=$sha ${bbuild:-build=none}"
		printf '%s\n' "$line" > "$OUT/$l.built" || { rc=no_record; echo "t6-deqp-images: cannot write $OUT/$l.built" >&2; }
		echo "$line"
		case $rc in
		0) ;;
		no_base | stopped) failed+=("$l rc=$rc (not tried)") ;;
		slot) failed+=("$l rc=slot log $OUT/$l.log"); [ "$KEEP" = 1 ] || stop=${stop:-$l} ;;
		*) failed+=("$l rc=$rc"); [ "$KEEP" = 1 ] || stop=${stop:-$l} ;;
		esac
	done <<<"$ROWS"
	if [ ${#failed[@]} != 0 ]; then
		{
			echo "t6-deqp-images: ${#failed[@]} of $n row image(s) not written:"
			printf '  %s\n' "${failed[@]}"
			case $stop in
			base) echo "t6-deqp-images: the image was not built (base rc=${brc}, log $OUT/base.log): no row has a slot payload" ;;
			?*) echo "t6-deqp-images: stopped at $stop (--keep-going writes the rows after a failed one)" ;;
			esac
		} >&2
		brc=1
	fi
	if [ ! -d "$OUT" ]; then
		echo "t6-deqp-images: no directory $OUT: the builder wrote no image, no SHA256SUMS and no COMMIT" >&2
		exit $brc
	fi
	SEL="base $(cut -d' ' -f1 <<<"$ROWS" | tr '\n' ' ')"
	# keep the lines of the labels this call did not select; the lines of
	# the selected ones (and the image's own, base) are replaced by this
	# call's result.
	: > "$OUT/SHA256SUMS.new"
	if [ -f "$OUT/SHA256SUMS" ]; then
		while IFS= read -r line; do
			[ -n "$line" ] || continue
			k=${line#*  }
			k=${k%%/*}
			case " $SEL " in *" $k "*) continue ;; esac
			printf '%s\n' "$line" >> "$OUT/SHA256SUMS.new"
		done < "$OUT/SHA256SUMS"
	fi
	for l in $SEL; do
		img=$OUT/$l/zephyr/zephyr.bin
		if ! grep -q "^$l rc=0 " "$OUT/$l.built" 2>/dev/null || [ ! -s "$img" ]; then
			echo "t6-deqp-images: $l is not listed in SHA256SUMS (no rc=0 image of this call)" >&2
			continue
		fi
		(cd "$OUT" && sha256sum "$l/zephyr/zephyr.bin") >> "$OUT/SHA256SUMS.new"
	done
	mv "$OUT/SHA256SUMS.new" "$OUT/SHA256SUMS"
	if [ -n "$HEADSHA" ]; then
		echo "$HEADSHA" > "$OUT/COMMIT"
		echo "t6-deqp-images: wrote $OUT/SHA256SUMS ($(wc -l < "$OUT/SHA256SUMS") image(s), the image and its row copies) and $OUT/COMMIT (${HEADSHA:0:8})"
	else
		echo "t6-deqp-images: wrote $OUT/SHA256SUMS ($(wc -l < "$OUT/SHA256SUMS") image(s)); no COMMIT: $(cd "$HERE/../.." && pwd) has no git HEAD (preflight names the missing file)" >&2
	fi
	exit $brc
fi
shift
die() { echo "t6-deqp-images: --plan: $*" >&2; exit 2; }
[ $# -ge 2 ] || die "usage: $0 --plan <table> <img-dir> [LABEL...]"
TABLE=$1 OUT=$2
shift 2
for v in ZEPHYR_WS ZEPHYR_SDK_INSTALL_DIR DEQP_WORK; do
	if [ -z "${!v:-}" ]; then
		hint=
		if [ "$v" = DEQP_WORK ] && [ -n "${DEQP_STAGE1:-}" ]; then
			hint=" (DEQP_STAGE1 is set: the builder reads DEQP_WORK, not DEQP_STAGE1)"
		fi
		die "environment variable $v is not set$hint"
	fi
done
DEQP_MODULE=${DEQP_MODULE:-gles2}
case "$DEQP_MODULE" in
	gles2) ;;
	gles3) ;;
	*) die "DEQP_MODULE must be gles2 or gles3, not '$DEQP_MODULE'" ;;
esac
# the rows through the builder's own --dry-run: one resolver for the plan and
# the build; a row that does not fit the slot is refused here as there.
ROWS=$(t6_rows "$TABLE" "$OUT" "$@") || exit 2
t6_fits "$ROWS"
REPO=$(cd "$HERE/../.." && pwd)
MODARGS=
[ "$DEQP_MODULE" = gles3 ] && MODARGS=" -DDEQP_MODULE=gles3 -DCONFIG_DEQP_REPORT_ES2=n -DCONFIG_YAKOGL_REPORT_ES2=n"
NIRWANT=$(t6_nir_want)
NIRCONF=$(t6_nir_conf)
[ -z "$NIRCONF" ] || MODARGS="$MODARGS -DEXTRA_CONF_FILE=$NIRCONF"
SIZE=$(t6_slot_size)
LONG=$(while read -r _ f; do echo "${#f}"; done <<<"$ROWS" | sort -n | tail -1)
echo "t6-deqp-images: --plan: nothing is built. Rows of $TABLE, images under $OUT."
echo "t6-deqp-images: --plan: environment set: ZEPHYR_WS ZEPHYR_SDK_INSTALL_DIR DEQP_WORK${WEST_VENV:+ WEST_VENV} (values not shown), DEQP_MODULE=$DEQP_MODULE"
echo "t6-deqp-images: --plan: one image for every row, its case slot $((SIZE - 1)) bytes (CONFIG_DEQP_CASE_SLOT_SIZE, boards/nanopc_t6.conf); the longest selected filter is $LONG bytes"
read -r _ brc bsha _ 2>/dev/null < "$OUT/base.built"
if [ "${brc:-}" = rc=0 ] && [ -s "$OUT/base/zephyr/zephyr.bin" ] && [ "${bsha#sha256=}" = "$(sha256sum "$OUT/base/zephyr/zephyr.bin" | cut -d' ' -f1)" ]; then
	if [ "$(t6_nir_of "$OUT")" = "$NIRWANT" ]; then
		echo "base: the image of this directory is built and is reused (base.built rc=0, sha256 ${bsha:7:8})"
	else
		echo "base: a build would be refused (exit 2): the image of this directory has CONFIG_YAKOGL_MALI_SHADER_NIR=$(t6_nir_of "$OUT"), MALI_SHADER_NIR asks for $NIRWANT; use a fresh directory"
	fi
else
	echo "base: the image, filter $(t6_base_filter) when its slot is not written"
	[ "$NIRWANT" = y ] || echo "  the old walks' image (MALI_SHADER_NIR=0): mali-old-walks.conf, its .config must say CONFIG_YAKOGL_MALI_SHADER_NIR=n; --run records variant=oldwalks"
	echo "  cmake -GNinja -S $REPO/driver/samples/zephyr/deqp -B $OUT/base -DBOARD=nanopc_t6 -DYAKOGL_WERROR=ON -DWEST_PYTHON=<the python west runs with> -DZEPHYR_MODULES=\"\$($HERE/zephyr-modules.sh \"\$ZEPHYR_WS\")\" -DDEQP_SRC=\$DEQP_WORK/cts -DDEQP_BUILD=\$DEQP_WORK/build$MODARGS \"-DCONFIG_DEQP_CASE=\\\"$(t6_base_filter)\\\"\""
	echo "  ninja -C $OUT/base"
	echo "  image: $OUT/base/zephyr/zephyr.bin  .built: $OUT/base.built  log: $OUT/base.log"
fi
printf '%s\n' "$ROWS" | while IFS= read -r line; do
	l=${line%% *}
	rest=${line#"$l" }
	echo "$l: filter $rest"
	echo "  slot: python3 -I $HERE/mp2-deqp-slot.py write $OUT/base/zephyr/zephyr.bin --filter <the filter, ${#rest} bytes> -o $OUT/$l/zephyr/zephyr.bin"
	echo "  image: $OUT/$l/zephyr/zephyr.bin  .built: $OUT/$l.built  log: $OUT/$l.log"
done
HEADSHA=$(git -C "$HERE/../.." rev-parse HEAD 2>/dev/null)
if [ -s "$OUT/COMMIT" ] && [ -n "$HEADSHA" ] && [ "$(head -n1 "$OUT/COMMIT")" != "$HEADSHA" ]; then
	echo "t6-deqp-images: --plan: a build would be refused (exit 2): $OUT/COMMIT is $(head -n1 "$OUT/COMMIT" | cut -c1-8), HEAD is ${HEADSHA:0:8}; use a fresh directory"
else
	echo "t6-deqp-images: --plan: a build would write $OUT/SHA256SUMS: replace the lines of base $(printf '%s\n' "$ROWS" | cut -d' ' -f1 | tr '\n' ' ')and keep every other line; COMMIT ${HEADSHA:+${HEADSHA:0:8}}$([ -n "$HEADSHA" ] || echo "none (no git HEAD)")"
fi
echo "t6-deqp-images: --plan: the builder also exports ZEPHYR_BASE=\$ZEPHYR_WS/zephyr and unsets DEQP_GL_CONFIG_NAME; an existing $OUT/<LABEL>/ is refused (never reused), $OUT/base/ only when its base.built says rc=0 with the image's sha256."
[ "$DEQP_MODULE" = gles3 ] && echo "t6-deqp-images: --plan: after the image check-deqp-images.py runs with --gles3 (the context reports ES 3.0)."
exit 0
